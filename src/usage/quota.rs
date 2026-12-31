//! Per-account quota snapshots (G36 plan §2–3).
//!
//! Every statusline run that sees `rate_limits` writes
//! `<live_base>/codeforge/usage/quota/<alias>.json` (0600, dir 0700, tmp + rename),
//! at most every [`WRITE_EVERY_MS`] unless a percentage changed. The usage row
//! reads the other accounts' snapshots back with a bounded read.
//!
//! Staleness: a window whose `resets_at` has passed is unknown; a snapshot older
//! than [`MAX_AGE_MS`] is dropped. `written_at_ms` is when a reading was last taken: a write
//! whose windows all lose the merge leaves the windows and their age as they are (only a
//! due `seen_sessions` registration rewrites the file).
//!
//! Several sessions of one account write the same file, each with the `rate_limits` of
//! its own last API call, so an idle session holds an old value (measured 2026-11-06:
//! four values alternating every second, 5h 2–16 %, 7d 48–52 %, same reset times).
//! [`merge_snapshot_with_warn`] therefore keeps a window's value only ever growing: within one
//! window (same `resets_at`) the larger percentage wins; between two different windows
//! the newer reading wins, except that a window that is over never replaces a running one
//! (a session logged in to another account before a switch must not hold the value).
//! Each window records when and by which session its value was seen (`seen_at_ms`, `seen_by`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::alias::{valid_alias, valid_email, valid_org};

pub const SCHEMA: &str = "codeforge.quota/1";

/// The auth state of the account a snapshot was read from: a closed four-value set, written to
/// the summary's account row as one of these strings and nothing else (no token, email, org,
/// name, or error text).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthState {
    /// A request with the credential succeeded.
    Ok,
    /// The credential's expiry has passed.
    Expired,
    /// The service rejected the credential (HTTP 401/403), or its revoked tombstone.
    Revoked,
    /// The state could not be determined: transport error, unreadable credential, off switch.
    Unknown,
}

/// The four `auth_state` strings.
pub const AUTH_STATES: [&str; 4] = ["ok", "expired", "revoked", "unknown"];

impl AuthState {
    /// Parse one of [`AUTH_STATES`]; anything else is `None`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ok" => Some(AuthState::Ok),
            "expired" => Some(AuthState::Expired),
            "revoked" => Some(AuthState::Revoked),
            "unknown" => Some(AuthState::Unknown),
            _ => None,
        }
    }
}
/// Rewrite an unchanged snapshot at most this often.
pub const WRITE_EVERY_MS: i64 = 30_000;
/// A snapshot not rewritten for this long is no longer shown.
pub const MAX_AGE_MS: i64 = 6 * 3600 * 1000;
/// Bounded read of the snapshot dir.
pub const MAX_FILES: usize = 16;
pub const MAX_BYTES: u64 = 4096;
/// At most this many `seen_sessions` entries; the oldest go first.
pub const MAX_SEEN_SESSIONS: usize = 32;
/// The highest `pct` a snapshot carries: Claude Code reports `used_percentage` above 100 on an
/// overrun, so 1.0..=1.5 is real; a larger reading is stored as this cap (fleet 01M7PDG6).
pub const PCT_CAP: f64 = 1.5;
/// Two `resets_at` closer than this are the same window (sessions may round differently).
pub const SAME_WINDOW_S: i64 = 600;
/// How far apart two observations must be to settle which reading is newer.
pub const NEAR_MS: i64 = 10 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Merge,
    Keep,
    Conflict,
}

/// Judge whether a reading (`resets_at`, in seconds) may replace `file`'s window.
/// `file_written_at_ms`, `read_at_ms`, `first_seen_ms` and `now_ms` are milliseconds;
/// `file`'s `seen.at_ms` (falling back to `file_written_at_ms`) is the observation time.
pub fn judge_window(
    file: Option<&Window>,
    file_written_at_ms: i64,
    resets_at: i64,
    read_at_ms: Option<i64>,
    first_seen_ms: i64,
    session: &str,
    now_ms: i64,
) -> Verdict {
    let Some(file) = file else {
        return Verdict::Merge;
    };
    if file.resets_at.saturating_mul(1000) <= now_ms
        || (resets_at - file.resets_at).abs() < SAME_WINDOW_S
    {
        return Verdict::Merge;
    }
    if resets_at.saturating_mul(1000) <= now_ms {
        return Verdict::Keep;
    }
    let obs = file.seen.as_ref().map_or(file_written_at_ms, |s| s.at_ms);
    let later = resets_at > file.resets_at;
    match read_at_ms {
        Some(t) => {
            if t - obs >= NEAR_MS {
                Verdict::Merge
            } else if obs - t >= NEAR_MS {
                Verdict::Keep
            } else if t > obs && later && file.seen.as_ref().is_some_and(|s| s.session == session) {
                Verdict::Merge
            } else {
                Verdict::Conflict
            }
        }
        None => {
            if later && first_seen_ms - obs >= NEAR_MS {
                Verdict::Merge
            } else {
                Verdict::Conflict
            }
        }
    }
}

/// Upstream's "no real reset time" marker: some account rows carry 2100-01-01 when the
/// provider never resets. A window stamped with it would read live forever (B88).
pub const RESET_SENTINEL_S: i64 = 4_102_444_800;

/// When and by which session a window's value was observed. The same value seen again
/// within WRITE_EVERY_MS is not rewritten, so `at_ms` can lag the latest sighting by that much.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub at_ms: i64,
    /// The writer's sanitized session id.
    pub session: String,
}

/// How a network fetcher's 10-minute cache is treated in one collect round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    /// A plain collect: a cache younger than the fetcher's cache window is reused as is,
    /// the fetch closure is not called.
    Normal,
    /// A forced re-probe (`usage collect --harness` names this fetcher): the cache window is
    /// ignored and the fetch closure is called exactly once; a failure falls back to a cache
    /// not older than [`MAX_AGE_MS`], exactly like the plain failure path.
    Force,
    /// Cache only (the fetcher is not the re-probe target): the fetch closure is never called
    /// — no spawn, no network; the cache is used while it is not older than [`MAX_AGE_MS`],
    /// else the fetcher contributes no snapshots.
    CacheOnly,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// 0.0–1.0
    pub pct: f64,
    /// unix seconds
    pub resets_at: i64,
    /// Provenance of `pct`; `None` from an older writer.
    pub seen: Option<Seen>,
}

impl Window {
    /// The real reset time, when this is not the upstream "never resets" sentinel.
    /// 移除這層防線前必跑 scripts/sentinel-removal-check.sh（退場條件：doc/specs/codeforge-usage.md）
    pub fn real_resets_at(&self) -> Option<i64> {
        (self.resets_at < RESET_SENTINEL_S).then_some(self.resets_at)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub alias: String,
    /// The org display (`personal` or a sanitized name); `None` = unknown (an old writer).
    pub org: Option<String>,
    /// `oauthAccount.organizationUuid` verbatim (the full org id; fleet couriers match it to a seat
    /// pool key). `None` = unknown (an old writer, no uuid); omitted from the JSON then.
    pub org_id: Option<String>,
    /// The login email (local 0600 file only); `None` = unknown (an old writer or a bad value).
    pub email: Option<String>,
    /// sha8 of the canonical config dir this account's sessions run in (`None` from a
    /// pre-phase-2 writer). Lets the collector map a transcript root to an alias.
    pub root: Option<String>,
    /// The auth state at the reading; `None` = the writer does not know (a Claude session,
    /// Codex, the trinity self-report) — omitted from the JSON and from the summary row.
    pub auth_state: Option<AuthState>,
    /// What the login file backed this alias with (`present`/`empty`/`none`,
    /// `alias::IdentityTier`); `None` = a pre-field writer — omitted from the JSON then.
    pub identity_tier: Option<crate::usage::alias::IdentityTier>,
    /// When this file's window values were LAST OBSERVED (a `rate_limits` reading was parsed).
    /// `None` = a pre-field writer, or a writer that never observes (a mirror self-report).
    /// Never set from a write: the 11-30 incident is exactly a stale value's rewrite masquerading
    /// as a fresh reading (fleet 01M8P0E1, PM ruling 01M8P0C7). `written_at_ms` below stays the
    /// file's write time; the two age differently and consumers must read both.
    pub observed_at_ms: Option<i64>,
    pub written_at_ms: i64,
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    /// Sessions that carried a `rate_limits` reading into this file (B125), newest first.
    /// Empty omits the JSON field. Each id keeps only its latest `at_ms`.
    pub seen_sessions: Vec<Seen>,
}

/// `<live_base>/codeforge/usage/quota`.
pub fn quota_dir(live_base: &Path) -> PathBuf {
    live_base
        .join(crate::pet::view::DIR)
        .join("usage")
        .join("quota")
}

/// Eight lowercase hex digits.
pub fn is_hash8(s: &str) -> bool {
    s.len() == 8
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn window_json(w: &Option<Window>) -> Value {
    match w {
        Some(Window {
            pct,
            resets_at,
            seen: Some(seen),
        }) => {
            json!({ "pct": pct, "resets_at": resets_at, "window_open": true, "seen_at_ms": seen.at_ms, "seen_by": seen.session })
        }
        Some(w) => json!({ "pct": w.pct, "resets_at": w.resets_at, "window_open": true }),
        // 視窗未開(無觀測)也要寫出欄位:fleet 的 seat_quota.rs 與 autopilot 的
        // quota-reporter.js 讀 None 時只能當「未知」(PM 單 01M8TAJK3F, A 表 A8)。
        // pct 0 + window_open:false + resets_at 留空 = 明確的「未開窗」,不是缺資料。
        None => json!({ "pct": 0, "window_open": false }),
    }
}

/// A session id as `sanitize_session_id` leaves it: 1–64 of `[A-Za-z0-9_-]`.
fn valid_session(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn window_from(v: &Value) -> Option<Window> {
    // 新格式(本寫入端)的「未開窗」:pct 0 + window_open:false。讀回 None 保持
    // Rust 側 Option 語義(merge/live/same_value 全照舊);Null/缺欄(舊檔)照舊
    // 走到底下解析後回 None。
    if v["window_open"].as_bool() == Some(false) {
        return None;
    }
    let pct = v["pct"].as_f64()?;
    let resets_at = v["resets_at"].as_i64()?;
    let seen = match (v["seen_at_ms"].as_i64(), v["seen_by"].as_str()) {
        (Some(at_ms), Some(session)) if valid_session(session) => Some(Seen {
            at_ms,
            session: session.to_string(),
        }),
        _ => None,
    };
    // an over-cap value from an older writer is read as the cap: dropping it would make the next
    // write lose this window and file `null` (fleet 01M7PDG6)
    (pct.is_finite() && pct >= 0.0).then_some(Window {
        pct: pct.min(PCT_CAP),
        resets_at,
        seen,
    })
}

/// One window after `new` was observed on top of `old`. Within one window (reset times less
/// than [`SAME_WINDOW_S`] apart) the larger percentage wins (a tie takes `new`, so its `seen` is
/// the latest confirmation): an idle session reports the lower value of its last API call.
/// When both sides carry `seen`, the reading taken later wins whatever its percentage: `seen.at_ms`
/// is when that reading was first taken (the statusline's session gate, `logins::session_gate_at`),
/// so a post-reset reading beats the idle sessions' pre-reset ones, and an idle session re-sending
/// its old response (old time) never lifts a lower value back. Equal times (or no `seen`) fall back
/// to the larger percentage; the same non-empty `session` on both sides also takes `new`.
/// Two different windows: one whose reset has passed never replaces one still running;
/// otherwise the newer reading wins (`seen`, falling back to the later reset when neither has
/// one). A missing side keeps the other.
pub fn merge_window(old: Option<&Window>, new: Option<&Window>) -> Option<Window> {
    match (old, new) {
        (None, n) => n.cloned(),
        (o, None) => o.cloned(),
        (Some(o), Some(n)) => {
            let take_new = if (n.resets_at - o.resets_at).abs() < SAME_WINDOW_S {
                let same_session = match (&o.seen, &n.seen) {
                    (Some(a), Some(b)) => !a.session.is_empty() && a.session == b.session,
                    _ => false,
                };
                match (&o.seen, &n.seen) {
                    // the later reading is the truth, even a lower one (a quota reset keeps the
                    // window's reset time or moves it by less than SAME_WINDOW_S); an idle
                    // session's old reading carries its old time and loses
                    (Some(a), Some(b)) if a.at_ms != b.at_ms => b.at_ms > a.at_ms,
                    _ => n.pct >= o.pct || same_session,
                }
            } else {
                let at = |w: &Window| w.seen.as_ref().map(|s| s.at_ms);
                match at(o).max(at(n)) {
                    None => n.resets_at > o.resets_at,
                    Some(now_ms) => {
                        let live = |w: &Window| w.resets_at * 1000 > now_ms;
                        match (live(o), live(n)) {
                            (true, false) => false,
                            (false, true) => true,
                            (true, true) => at(n) >= at(o),
                            // both over: the later one, so a session left in an old window renews nothing
                            (false, false) => n.resets_at > o.resets_at,
                        }
                    }
                }
            };
            Some(if take_new { n.clone() } else { o.clone() })
        }
    }
}

/// The same percentage and reset time (provenance aside).
fn same_value(a: &Option<Window>, b: &Option<Window>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.pct == b.pct && a.resets_at == b.resets_at,
        _ => false,
    }
}

impl Snapshot {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "schema": SCHEMA,
            "alias": self.alias,
            "org": self.org,
            "email": self.email,
            "root": self.root,
            "written_at_ms": self.written_at_ms,
            "five_hour": window_json(&self.five_hour),
            "seven_day": window_json(&self.seven_day),
        });
        // Always present: the id when known, else an explicit null (unknown). Never another
        // account's id; a reader treats null like a missing key.
        v["org_id"] = match self.org_id.as_ref().filter(|i| !i.is_empty()) {
            Some(id) => json!(id),
            None => Value::Null,
        };
        if let Some(state) = self.auth_state {
            v["auth_state"] = json!(state);
        }
        if let Some(tier) = self.identity_tier {
            v["identity_tier"] = json!(tier.as_str());
        }
        if let Some(ms) = self.observed_at_ms {
            v["observed_at_ms"] = json!(ms);
        }
        if !self.seen_sessions.is_empty() {
            v["seen_sessions"] = Value::Array(
                self.seen_sessions
                    .iter()
                    .map(|s| {
                        json!({
                            "id": s.session,
                            "at_ms": s.at_ms,
                        })
                    })
                    .collect(),
            );
        }
        v
    }

    /// The right schema and a valid alias, or nothing.
    pub fn from_json(v: &Value) -> Option<Self> {
        if v["schema"] != SCHEMA {
            return None;
        }
        let alias = v["alias"].as_str()?;
        if !valid_alias(alias) {
            return None;
        }
        let root = match &v["root"] {
            Value::Null => None,
            Value::String(r) if is_hash8(r) => Some(r.clone()),
            _ => return None,
        };
        // an org off the grammar is dropped, not a reason to lose the quota numbers
        let org = v["org"]
            .as_str()
            .filter(|o| valid_org(o))
            .map(str::to_string);
        let org_id = v["org_id"]
            .as_str()
            .filter(|i| !i.is_empty())
            .map(str::to_string);
        let email = v["email"]
            .as_str()
            .filter(|e| valid_email(e))
            .map(str::to_string);
        // a value off the set is dropped, not a reason to lose the quota numbers
        let auth_state = v["auth_state"].as_str().and_then(AuthState::parse);
        // same rule: a tier off the set, or a file from before the field, drops the field only
        let identity_tier = v["identity_tier"]
            .as_str()
            .and_then(crate::usage::alias::IdentityTier::parse);
        let observed_at_ms = v["observed_at_ms"].as_i64().filter(|ms| *ms > 0);
        let seen_sessions = match &v["seen_sessions"] {
            Value::Array(entries) => entries
                .iter()
                .filter_map(|e| {
                    let id = e["id"].as_str()?;
                    if !valid_session(id) {
                        return None;
                    }
                    Some(Seen {
                        at_ms: e["at_ms"].as_i64()?,
                        session: id.to_string(),
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        Some(Snapshot {
            alias: alias.to_string(),
            org,
            org_id,
            email,
            root,
            auth_state,
            identity_tier,
            observed_at_ms,
            written_at_ms: v["written_at_ms"].as_i64()?,
            five_hour: window_from(&v["five_hour"]),
            seven_day: window_from(&v["seven_day"]),
            seen_sessions,
        })
    }

    /// The more constrained window that is still running at `now_s`
    /// (`resets_at` in the future): `("5h" | "7d", window)`.
    pub fn constrained(&self, now_s: i64) -> Option<(&'static str, &Window)> {
        fn live(w: &Option<Window>, now_s: i64) -> Option<&Window> {
            w.as_ref().filter(|w| w.resets_at > now_s)
        }
        match (live(&self.five_hour, now_s), live(&self.seven_day, now_s)) {
            (Some(a), Some(b)) => Some(if b.pct >= a.pct { ("7d", b) } else { ("5h", a) }),
            (Some(a), None) => Some(("5h", a)),
            (None, Some(b)) => Some(("7d", b)),
            (None, None) => None,
        }
    }
}

/// Union of two `seen_sessions` lists: latest `at_ms` per id, unexpired, newest first, capped.
fn merge_seen(old: &[Seen], new: &[Seen], now_ms: i64) -> Vec<Seen> {
    let mut best: Vec<Seen> = Vec::new();
    for s in old.iter().chain(new.iter()) {
        if !valid_session(&s.session) {
            continue;
        }
        if let Some(prev) = best.iter_mut().find(|e| e.session == s.session) {
            if s.at_ms > prev.at_ms {
                prev.at_ms = s.at_ms;
            }
        } else {
            best.push(s.clone());
        }
    }
    best.retain(|s| match now_ms.checked_sub(s.at_ms) {
        Some(age) => age < MAX_AGE_MS,
        None => true,
    });
    best.sort_by(|a, b| {
        b.at_ms
            .cmp(&a.at_ms)
            .then_with(|| a.session.cmp(&b.session))
    });
    best.truncate(MAX_SEEN_SESSIONS);
    best
}

/// Whether a session is new to the file or its entry is due for a refresh.
fn registration_due(old: &[Seen], incoming: &[Seen], now_ms: i64) -> bool {
    incoming.iter().any(|s| {
        valid_session(&s.session)
            && match old.iter().find(|prev| prev.session == s.session) {
                None => true,
                Some(prev) => now_ms
                    .checked_sub(prev.at_ms)
                    .is_some_and(|age| age > WRITE_EVERY_MS),
            }
    })
}

/// Drop the oldest entries until the file stays readable (at most MAX_BYTES).
fn fit_seen_bytes(snap: &mut Snapshot) {
    while !snap.seen_sessions.is_empty()
        && serde_json::to_vec(&snap.to_json())
            .map(|bytes| bytes.len() as u64)
            .unwrap_or(u64::MAX)
            > MAX_BYTES
    {
        snap.seen_sessions.pop();
    }
}

/// Open for reading without following a symlink at the last component and without
/// blocking on a FIFO: the checks then run on the opened handle, so a path swapped
/// between a check and the open cannot redirect or stall the read.
#[cfg(unix)]
pub(crate) fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
pub(crate) fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(path)
}

/// One account's snapshot file, or nothing when it is missing, unreadable, or not that alias.
pub fn read_own(dir: &Path, alias: &str) -> Option<Snapshot> {
    if !valid_alias(alias) {
        return None;
    }
    let snap = read_bounded(&dir.join(format!("{alias}.json")))?;
    (snap.alias == alias).then_some(snap)
}

/// Whether the account's snapshot file is on disk at all: a corrupt, oversized, unreadable,
/// alias-mismatched or dangling-symlink file counts as present. [`read_own`] answers `None`
/// for both a missing and an unreadable file, and only a confirmed absence may count as
/// "no file yet" in the session gate's first-file evidence — anything else holds the reading
/// instead of overwriting it.
pub fn file_exists(dir: &Path, alias: &str) -> bool {
    if !valid_alias(alias) {
        return false;
    }
    // symlink_metadata does not follow the final link: a dangling one is still a directory
    // entry that read_own (O_NOFOLLOW) refuses to read — present, not a first file. Any error
    // but a confirmed NotFound reads as present too: hold the reading, do not overwrite.
    !matches!(
        dir.join(format!("{alias}.json")).symlink_metadata(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound
    )
}

/// Read one snapshot file: opened with O_NOFOLLOW | O_NONBLOCK, then the handle must
/// be a regular file of at most MAX_BYTES, and at most MAX_BYTES are read; JSON with
/// the right schema. Anything else → None.
fn read_bounded(path: &Path) -> Option<Snapshot> {
    let file = open_no_follow(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut buf = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > MAX_BYTES {
        return None;
    }
    Snapshot::from_json(&serde_json::from_slice(&buf).ok()?)
}

/// True when the file exists with any group/other permission bit set.
#[cfg(unix)]
fn wider_than_0600(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::symlink_metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0)
}

#[cfg(not(unix))]
fn wider_than_0600(_path: &Path) -> bool {
    false
}

/// Merge `snap` into the file on disk ([`merge_window`] per window) and write the
/// result, unless it holds the same values as the file, which was written less than
/// WRITE_EVERY_MS ago and is not wider than 0600 (a wider one is merged and rewritten at once: the
/// shared writer creates it 0600). Returns the merged snapshot (what this account's
/// row should show) and whether it wrote. An invalid alias writes nothing and returns
/// `snap` as it came.
///
/// Read and write are not one atomic step: two sessions writing within the same moment
/// can still let the lower value land, and the next write of the higher one restores it.
///
/// One line goes to `warn` (when given) when the merge is REFUSED by the P1 rule: a
/// reading with no `org_id` may not merge into a book whose org is known, and silently
/// dropping the pin host's readings is how an operator loses a quota row with no clue why
/// (B96). The line names the alias and the reason only — never the identity values. The
/// statusline passes stderr (a hand-run shows the refusal; a background hook's stderr is
/// captured, not shown); `usage collect --quiet` never merges, so it stays silent.
pub fn merge_snapshot_with_warn(
    dir: &Path,
    snap: &Snapshot,
    mut warn: Option<&mut dyn FnMut(&str)>,
) -> std::io::Result<(Snapshot, bool)> {
    if !valid_alias(&snap.alias) {
        return Ok((snap.clone(), false));
    }
    let file = format!("{}.json", snap.alias);
    let path = dir.join(&file);
    let old = read_bounded(&path);
    // Another identity's book is never written, whatever the reading says (newer, early reset,
    // ended window). A machine token, not display text: the caller owns the wording.
    let other_org =
        |old: &&Snapshot| matches!((&old.org_id, &snap.org_id), (Some(a), Some(b)) if a != b);
    if let Some(old) = old.as_ref().filter(other_org) {
        if let Some(w) = warn.as_mut() {
            w("org_mismatch");
        }
        return Ok((old.clone(), false));
    }
    let merged = match &old {
        None => {
            let mut fresh = snap.clone();
            fresh.seen_sessions = merge_seen(&[], &snap.seen_sessions, snap.written_at_ms);
            fresh
        }
        Some(old) => {
            // A reading that does not carry an org_id (an alias pin, or an unknown writer) must not
            // have its windows merged into a book whose org IS known: that is how a pinned host's
            // numbers leaked into a different org's file and read high (PM 01M8H0K7F, two books under
            // one acct-61468014). Derived aliases already split known orgs, so only a no-org writer
            // can reach a known-org file. Refuse the merge; the pin must resolve its own org_id.
            if snap.org_id.is_none() && old.org_id.is_some() {
                if let Some(w) = warn.as_mut() {
                    // a machine token, not display text: the caller owns the wording (B97)
                    w("no_org_id");
                }
                return Ok((old.clone(), false));
            }
            let five_hour = merge_window(old.five_hour.as_ref(), snap.five_hour.as_ref());
            let seven_day = merge_window(old.seven_day.as_ref(), snap.seven_day.as_ref());
            // `written_at_ms` is when a reading was last taken: a snapshot whose windows all lost
            // the merge (older or lower readings) keeps the old time, so a stale value still ages out
            let took = |m: &Option<Window>, n: &Option<Window>| n.is_some() && m == n;
            let taken = took(&five_hour, &snap.five_hour) || took(&seven_day, &snap.seven_day);
            Snapshot {
                alias: snap.alias.clone(),
                org: snap.org.clone().or_else(|| old.org.clone()),
                org_id: snap.org_id.clone().or_else(|| old.org_id.clone()),
                email: snap.email.clone().or_else(|| old.email.clone()),
                root: snap.root.clone().or_else(|| old.root.clone()),
                auth_state: snap.auth_state.or(old.auth_state),
                identity_tier: snap.identity_tier.or(old.identity_tier),
                // an observation taken this turn wins; a writer that does not observe keeps the
                // file's older observation rather than inventing one
                observed_at_ms: snap.observed_at_ms.or(old.observed_at_ms),
                written_at_ms: if taken {
                    snap.written_at_ms
                } else {
                    old.written_at_ms
                },
                five_hour,
                seven_day,
                seen_sessions: merge_seen(
                    &old.seen_sessions,
                    &snap.seen_sessions,
                    snap.written_at_ms,
                ),
            }
        }
    };
    if let Some(old) = old.as_ref().filter(|_| !wider_than_0600(&path)) {
        let age = snap.written_at_ms - old.written_at_ms;
        let nothing_taken =
            merged.written_at_ms == old.written_at_ms && old.written_at_ms != snap.written_at_ms;
        let same_within = same_value(&old.five_hour, &merged.five_hour)
            && same_value(&old.seven_day, &merged.seven_day)
            && (0..WRITE_EVERY_MS).contains(&age);
        if nothing_taken || same_within {
            // registration alone: the old snapshot with the new list, so neither the write
            // time nor any window moves and a stale reading still ages out
            if registration_due(&old.seen_sessions, &snap.seen_sessions, snap.written_at_ms) {
                let mut kept = old.clone();
                kept.seen_sessions = merged.seen_sessions.clone();
                fit_seen_bytes(&mut kept);
                crate::live::write_live_json(dir, &file, &kept.to_json())?;
                return Ok((kept, true));
            }
            return Ok((merged, false));
        }
    }
    let mut merged = merged;
    fit_seen_bytes(&mut merged);
    crate::live::write_live_json(dir, &file, &merged.to_json())?;
    Ok((merged, true))
}

/// The other accounts' snapshots worth showing at `now_ms`: not `own_alias`,
/// written within MAX_AGE_MS, with a running window; most constrained first.
/// Reads at most MAX_FILES `*.json` entries (by name order); bad ones are skipped.
pub fn read_others(dir: &Path, own_alias: &str, now_ms: i64) -> Vec<Snapshot> {
    read_others_excluding(dir, &[own_alias], now_ms)
}

/// [`read_others`] excluding every alias in `own_aliases` (a confirmed pool may
/// map to several aliases, all of which are this lane's own).
pub fn read_others_excluding(dir: &Path, own_aliases: &[&str], now_ms: i64) -> Vec<Snapshot> {
    let now_s = now_ms.div_euclid(1000);
    let mut out: Vec<Snapshot> = collapse_duplicates(read_all(dir))
        .0
        .into_iter()
        .filter(|s| !own_aliases.contains(&s.alias.as_str()))
        .filter(|s| {
            now_ms
                .checked_sub(s.written_at_ms)
                .is_some_and(|age| (0..MAX_AGE_MS).contains(&age))
        })
        .filter(|s| s.constrained(now_s).is_some())
        .collect();
    out.sort_by(|a, b| {
        let pa = a.constrained(now_s).map_or(0.0, |(_, w)| w.pct);
        let pb = b.constrained(now_s).map_or(0.0, |(_, w)| w.pct);
        pb.total_cmp(&pa).then_with(|| a.alias.cmp(&b.alias))
    });
    out
}

/// One account filed under two aliases: `dropped` lost to `kept` (the newer `written_at_ms`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Duplicate {
    pub dropped: String,
    pub kept: String,
}

/// PM 01M9CP30: an account that has a file with an `org_id` and another without one (a derived
/// alias plus a `CODEFORGE_ACCOUNT_ALIAS` override, whose reading drops the org) is one account
/// when the two files name a common session (`seen_sessions`). Reading both would show two
/// numbers for it, and which one a join picks is luck. The newer `written_at_ms` wins (a tie
/// takes the one with the org); the loser is dropped from the result and reported, never
/// silently. Two files that both carry an org, or neither, are never merged here.
pub fn collapse_duplicates(snaps: Vec<Snapshot>) -> (Vec<Snapshot>, Vec<Duplicate>) {
    let shares = |a: &Snapshot, b: &Snapshot| {
        a.seen_sessions
            .iter()
            .any(|x| b.seen_sessions.iter().any(|y| x.session == y.session))
    };
    let mut dropped: Vec<bool> = vec![false; snaps.len()];
    let mut dups = Vec::new();
    for i in 0..snaps.len() {
        for j in (i + 1)..snaps.len() {
            let (a, b) = (&snaps[i], &snaps[j]);
            if dropped[i] || dropped[j] || a.org_id.is_some() == b.org_id.is_some() || !shares(a, b)
            {
                continue;
            }
            let (with_org, without) = if a.org_id.is_some() { (i, j) } else { (j, i) };
            let loser = if snaps[without].written_at_ms > snaps[with_org].written_at_ms {
                with_org
            } else {
                without
            };
            let winner = if loser == with_org { without } else { with_org };
            dropped[loser] = true;
            dups.push(Duplicate {
                dropped: snaps[loser].alias.clone(),
                kept: snaps[winner].alias.clone(),
            });
        }
    }
    let kept = snaps
        .into_iter()
        .zip(dropped)
        .filter_map(|(s, d)| (!d).then_some(s))
        .collect();
    (kept, dups)
}

/// PM 01M9DHV1PE (rule A): which account's pool a session's own `rate_limits` belong to,
/// judged by the reset times alone. The login file on disk can name another account than the
/// token the process holds (a `/login` after the session started), so the alias the statusline
/// derives from it is not proof of the pool. Both stdin reset times must be present (a seat whose
/// stdin has only `seven_day` is matched on that window alone; neither time gives `None`) and lie
/// within [`SAME_WINDOW_S`] of BOTH windows of exactly one snapshot (duplicates of one account
/// collapsed first) and that snapshot must name its org; one window matching, two accounts
/// matching, or an unnamed org all give `None`, which the caller shows as "not confirmed".
/// It never guesses. When several files still tie after the twin rule below, `session` (the
/// caller's sanitized id) breaks it: exactly one named candidate that has seen that session wins.
pub fn matched_account(
    snaps: Vec<Snapshot>,
    five_at: Option<i64>,
    seven_at: Option<i64>,
    session: Option<&str>,
) -> Option<Snapshot> {
    // A seat whose stdin carries only `seven_day` matches on that window alone; both reset
    // times missing is never confirmed.
    let seven_at = seven_at?;
    let near = |a: i64, w: &Option<Window>| matches!(w, Some(w) if (a - w.resets_at).abs() < SAME_WINDOW_S);
    let (snaps, _) = collapse_duplicates(snaps);
    let mut hits: Vec<Snapshot> = snaps
        .into_iter()
        .filter(|s| five_at.is_none_or(|f| near(f, &s.five_hour)) && near(seven_at, &s.seven_day))
        .collect();
    if hits.len() <= 1 {
        return hits.pop();
    }
    // An alias-pinned lane (`CODEFORGE_ACCOUNT_ALIAS`) writes a file that names no org, so it
    // can never carry the label, yet it reads the same pool's windows as the named file. When
    // exactly one named file matches and every unnamed match agrees with it on both
    // percentages (within `TWIN_PCT_GAP`), the unnamed files are that account's twins; two
    // named matches, or an unnamed one that disagrees, stay not confirmed.
    let named: Vec<usize> = (0..hits.len()).filter(|&i| hits[i].org.is_some()).collect();
    let by_session = |hits: &mut Vec<Snapshot>| {
        let sid = session?;
        let seen: Vec<usize> = (0..hits.len())
            .filter(|&i| {
                hits[i].org.is_some() && hits[i].seen_sessions.iter().any(|x| x.session == sid)
            })
            .collect();
        let [one] = seen[..] else {
            return None;
        };
        Some(hits.swap_remove(one))
    };
    let [only] = named[..] else {
        return by_session(&mut hits);
    };
    let close = |a: &Option<Window>, b: &Option<Window>| match (a, b) {
        (Some(a), Some(b)) => (a.pct - b.pct).abs() <= TWIN_PCT_GAP,
        _ => false,
    };
    let twin = |o: &Snapshot| {
        (five_at.is_none() || close(&o.five_hour, &hits[only].five_hour))
            && close(&o.seven_day, &hits[only].seven_day)
    };
    let all_twins = hits
        .iter()
        .enumerate()
        .all(|(i, o)| i == only || (o.org.is_none() && twin(o)));
    if all_twins {
        return Some(hits.swap_remove(only));
    }
    by_session(&mut hits)
}

/// Largest percentage gap (0.0–1.0) at which an unnamed file still counts as the twin of the
/// one named file with the same reset times.
const TWIN_PCT_GAP: f64 = 0.05;

/// The own percentage, raised to the file's for the same window: `file` counts only when its
/// reset time is under [`SAME_WINDOW_S`] from `own_at`; another window never lifts it.
pub fn floor_in_window(own_pct: f64, own_at: i64, file: Option<&Window>) -> f64 {
    match file {
        Some(w) if (own_at - w.resets_at).abs() < SAME_WINDOW_S => own_pct.max(w.pct),
        _ => own_pct,
    }
}

/// Every valid snapshot in `dir`, any age: name-sorted, the first MAX_FILES `*.json`, read
/// bounded; a file whose stem is not the alias in its body is skipped (a stray or
/// hand-edited file cannot inject another identifier), and so is one an old writer keyed by its
/// own root's hash (no login: it names no account, PM 01M7052H79).
pub fn read_all(dir: &Path) -> Vec<Snapshot> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|x| x == "json")
                && !p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'))
        })
        .collect();
    names.sort();
    names
        .iter()
        .take(MAX_FILES)
        .filter_map(|p| {
            let s = read_bounded(p)?;
            let stem = p.file_stem().and_then(|n| n.to_str())?;
            let ghost = s
                .root
                .as_deref()
                .is_some_and(|r| super::alias::is_dir_hash_alias(&s.alias, r));
            (stem == s.alias && !ghost).then_some(s)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW_MS: i64 = 1_793_600_000_000;
    const NOW_S: i64 = NOW_MS / 1000;

    /// Tests merge without a warn channel; the refusal path itself is asserted with one.
    fn merge_snapshot(dir: &Path, snap: &Snapshot) -> std::io::Result<(Snapshot, bool)> {
        merge_snapshot_with_warn(dir, snap, None)
    }

    // PM 單 01M8TAJK3F(A 表 A8):視窗未開也要寫出 five_hour/seven_day 物件
    // (pct 0 + window_open:false + resets_at 留空),讀方(fleet seat_quota.rs、
    // autopilot quota-reporter.js)才拿得到明確的「未開」而不是「未知」。
    #[test]
    fn closed_windows_are_written_not_omitted_and_round_trip() {
        let s = snap("acct-a", NOW_MS, None, None);
        let v = s.to_json();
        for key in ["five_hour", "seven_day"] {
            let w = &v[key];
            assert!(w.is_object(), "{key} 未開窗也必須是物件(修前是 null)");
            assert_eq!(w["pct"].as_f64(), Some(0.0));
            assert_eq!(w["window_open"].as_bool(), Some(false));
            assert!(
                w.get("resets_at").is_none(),
                "{key} 未開窗 resets_at 留空(key 不存在)"
            );
        }
        // round-trip:window_open:false 讀回 None,Option 語義不變
        let back = Snapshot::from_json(&v).unwrap();
        assert_eq!(back.five_hour, None);
        assert_eq!(back.seven_day, None);
        // 開著的窗:window_open:true,round-trip 數值不變
        let open = snap(
            "acct-a",
            NOW_MS,
            Some((0.32, NOW_S + 60)),
            Some((0.8, NOW_S + 3600)),
        );
        let ov = open.to_json();
        assert_eq!(ov["five_hour"]["window_open"].as_bool(), Some(true));
        assert_eq!(ov["seven_day"]["window_open"].as_bool(), Some(true));
        let ob = Snapshot::from_json(&ov).unwrap();
        assert_eq!(ob.five_hour.as_ref().map(|w| w.pct), Some(0.32));
        assert_eq!(ob.seven_day.as_ref().map(|w| w.pct), Some(0.8));
        // 舊檔兼容:null/缺欄照舊讀成 None
        let mut old = open.to_json();
        old["five_hour"] = Value::Null;
        let oldback = Snapshot::from_json(&old).unwrap();
        assert_eq!(oldback.five_hour, None);
        assert_eq!(oldback.seven_day.as_ref().map(|w| w.pct), Some(0.8));
    }

    fn snap(
        alias: &str,
        at_ms: i64,
        five: Option<(f64, i64)>,
        seven: Option<(f64, i64)>,
    ) -> Snapshot {
        let w = |x: Option<(f64, i64)>| {
            x.map(|(pct, resets_at)| Window {
                pct,
                resets_at,
                seen: None,
            })
        };
        Snapshot {
            alias: alias.into(),
            org: None,
            org_id: None,
            email: None,
            root: None,
            auth_state: None,
            identity_tier: None,
            observed_at_ms: Some(at_ms),
            written_at_ms: at_ms,
            five_hour: w(five),
            seven_day: w(seven),
            seen_sessions: Vec::new(),
        }
    }

    #[test]
    fn judge_window_covers_every_branch() {
        let w = |resets_at: i64, seen: Option<(i64, &str)>| Window {
            pct: 0.5,
            resets_at,
            seen: seen.map(|(at_ms, session)| Seen {
                at_ms,
                session: session.to_string(),
            }),
        };
        let now = NOW_MS;
        let now_s = NOW_S;
        // no file
        assert_eq!(
            judge_window(None, 0, now_s + 3600, None, 0, "s1", now),
            Verdict::Merge
        );
        // file window already expired
        assert_eq!(
            judge_window(
                Some(&w(now_s, Some((now - 1000, "s1")))),
                now - 1000,
                now_s + 7200,
                Some(now),
                0,
                "s1",
                now
            ),
            Verdict::Merge
        );
        // same window
        assert_eq!(
            judge_window(
                Some(&w(now_s + 3600, None)),
                now,
                now_s + 3600 + SAME_WINDOW_S - 1,
                None,
                0,
                "s1",
                now
            ),
            Verdict::Merge
        );
        // reading window expired
        assert_eq!(
            judge_window(
                Some(&w(now_s + 7200, Some((now, "s1")))),
                now,
                now_s,
                Some(now),
                0,
                "s1",
                now
            ),
            Verdict::Keep
        );
        let file = w(now_s + 3600, Some((now - 1000, "s1")));
        // read clearly newer than observation
        assert_eq!(
            judge_window(
                Some(&file),
                now - 1000,
                now_s + 7200,
                Some(now - 1000 + NEAR_MS),
                0,
                "s1",
                now
            ),
            Verdict::Merge
        );
        // read clearly older than observation
        assert_eq!(
            judge_window(
                Some(&file),
                now - 1000,
                now_s + 7200,
                Some(now - 1000 - NEAR_MS),
                0,
                "s1",
                now
            ),
            Verdict::Keep
        );
        // close, later, same session
        assert_eq!(
            judge_window(
                Some(&file),
                now - 1000,
                now_s + 7200,
                Some(now),
                0,
                "s1",
                now
            ),
            Verdict::Merge
        );
        // close, later, different session
        assert_eq!(
            judge_window(
                Some(&file),
                now - 1000,
                now_s + 7200,
                Some(now),
                0,
                "other",
                now
            ),
            Verdict::Conflict
        );
        // close, earlier reset
        assert_eq!(
            judge_window(
                Some(&file),
                now - 1000,
                now_s + 1800,
                Some(now),
                0,
                "s1",
                now
            ),
            Verdict::Conflict
        );
        // close, same time as observation
        assert_eq!(
            judge_window(
                Some(&file),
                now - 1000,
                now_s + 7200,
                Some(now - 1000),
                0,
                "s1",
                now
            ),
            Verdict::Conflict
        );
        // no seen: observation falls back to file_written_at_ms
        let bare = w(now_s + 3600, None);
        assert_eq!(
            judge_window(
                Some(&bare),
                now - 1000,
                now_s + 7200,
                Some(now - 1000 + NEAR_MS),
                0,
                "s1",
                now
            ),
            Verdict::Merge
        );
        // unknown read age: first seen clearly after observation, later window
        assert_eq!(
            judge_window(
                Some(&file),
                now - 1000,
                now_s + 7200,
                None,
                now - 1000 + NEAR_MS,
                "s1",
                now
            ),
            Verdict::Merge
        );
        // unknown read age, not later
        assert_eq!(
            judge_window(
                Some(&file),
                now - 1000,
                now_s + 1800,
                None,
                now - 1000 + NEAR_MS,
                "s1",
                now
            ),
            Verdict::Conflict
        );
        // unknown read age, first seen too close
        assert_eq!(
            judge_window(Some(&file), now - 1000, now_s + 7200, None, now, "s1", now),
            Verdict::Conflict
        );
    }

    #[test]
    fn a_login_merge_needs_the_books_org_id() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = snap("acct-a", NOW_MS - 1000, Some((0.4, NOW_S + 3600)), None);
        old.org = Some("Org".into());
        old.org_id = Some("org-1".into());
        old.email = Some("a@example.com".into());
        old.root = Some("1a2b3c4d".into());
        old.identity_tier = Some(crate::usage::alias::IdentityTier::Present);
        merge_snapshot(dir.path(), &old).unwrap();
        let mut new = snap("acct-a", NOW_MS, Some((0.6, NOW_S + 3600)), None);
        new.org = Some("Other".into());
        new.org_id = Some("org-1".into());
        new.email = Some("b@example.com".into());
        new.root = Some("deadbeef".into());
        new.identity_tier = Some(crate::usage::alias::IdentityTier::None);
        let (merged, wrote) = merge_snapshot(dir.path(), &new).unwrap();
        assert!(wrote);
        assert_eq!(merged.org_id.as_deref(), Some("org-1"));
        assert_eq!(merged.org.as_deref(), Some("Other"));
        assert_eq!(merged.email.as_deref(), Some("b@example.com"));
        assert_eq!(merged.root.as_deref(), Some("deadbeef"));
        assert_eq!(
            merged.identity_tier,
            Some(crate::usage::alias::IdentityTier::None)
        );
        assert_eq!(merged.five_hour.as_ref().unwrap().pct, 0.6);
        // another org is refused, however new the reading and however far the reset moved
        let mut other = snap("acct-a", NOW_MS + 1, Some((0.9, NOW_S + 7200)), None);
        other.org_id = Some("org-2".into());
        let mut said = String::new();
        let (kept, wrote) =
            merge_snapshot_with_warn(dir.path(), &other, Some(&mut |t| said.push_str(t))).unwrap();
        assert!(!wrote);
        assert_eq!(said, "org_mismatch");
        assert_eq!(kept.five_hour.as_ref().unwrap().pct, 0.6);
        // a writer without an org_id is still refused against a known-org book
        let mut no_org = snap("acct-a", NOW_MS, Some((0.7, NOW_S + 3600)), None);
        no_org.org_id = None;
        let (kept, wrote) = merge_snapshot(dir.path(), &no_org).unwrap();
        assert!(!wrote);
        assert_eq!(kept.five_hour.as_ref().unwrap().pct, 0.6);
    }

    #[test]
    fn the_sentinel_reset_folds_to_none_and_a_real_reset_survives() {
        // the upstream "never resets" sentinel (B88/B89): every Rust display read must
        // see unknown, never a year-2100 date (removal gate: doc/specs/codeforge-usage.md)
        let w = |resets_at: i64| Window {
            pct: 0.5,
            resets_at,
            seen: None,
        };
        assert_eq!(w(RESET_SENTINEL_S).real_resets_at(), None);
        assert_eq!(w(RESET_SENTINEL_S + 1).real_resets_at(), None);
        assert_eq!(w(NOW_S).real_resets_at(), Some(NOW_S));
    }

    #[test]
    fn a_file_named_otherwise_than_its_alias_is_skipped_and_root_round_trips() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        let mut s = snap("acct-b", NOW_MS, Some((0.4, NOW_S + 60)), None);
        s.root = Some("1a2b3c4d".into());
        crate::live::write_live_json(&dir, "acct-b.json", &s.to_json()).unwrap();
        // a stray file named after an email-shaped string, carrying a valid body
        crate::live::write_live_json(
            &dir,
            "me@example.com.json",
            &snap("acct-c", NOW_MS, Some((0.4, NOW_S + 60)), None).to_json(),
        )
        .unwrap();
        let all = read_all(&dir);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].root.as_deref(), Some("1a2b3c4d"));
        // an old writer's no-login snapshot, keyed by its own root's hash: no account, skipped
        let mut ghost = snap("acct-ae88ee5d", NOW_MS, Some((0.4, NOW_S + 60)), None);
        ghost.root = Some("ae88ee5d".into());
        crate::live::write_live_json(&dir, "acct-ae88ee5d.json", &ghost.to_json()).unwrap();
        let all = read_all(&dir);
        assert_eq!(
            all.iter().map(|s| s.alias.as_str()).collect::<Vec<_>>(),
            ["acct-b"]
        );
        // a malformed root refuses the snapshot
        let mut v = s.to_json();
        v["root"] = json!("/home/x/.claude");
        assert_eq!(Snapshot::from_json(&v), None);
    }

    #[test]
    fn email_round_trips_and_a_bad_one_is_dropped_not_the_snapshot() {
        let mut s = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        s.email = Some("me@example.com".into());
        assert_eq!(Snapshot::from_json(&s.to_json()), Some(s.clone()));
        // a snapshot from an older writer has no key at all
        let mut v = s.to_json();
        v.as_object_mut().unwrap().remove("email");
        assert_eq!(Snapshot::from_json(&v).unwrap().email, None);
        for bad in [
            json!("no-at"),
            json!("a b@example.com"),
            json!(5),
            json!("a@@b"),
        ] {
            let mut v = s.to_json();
            v["email"] = bad;
            let got = Snapshot::from_json(&v).expect("the quota numbers survive");
            assert_eq!((got.email, got.five_hour.is_some()), (None, true));
        }
        // the merge keeps the newest writer's email
        let dir = tempfile::tempdir().unwrap();
        merge_snapshot(dir.path(), &s).unwrap();
        let mut t = snap("acct-a", NOW_MS + 60_000, Some((0.5, NOW_S + 60)), None);
        t.email = Some("new@example.com".into());
        let (m, _) = merge_snapshot(dir.path(), &t).unwrap();
        assert_eq!(m.email.as_deref(), Some("new@example.com"));
    }

    #[test]
    fn merge_keeps_old_identity_when_the_new_writer_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        old.org = Some("Acme".into());
        old.org_id = Some("org-1".into());
        old.email = Some("me@example.com".into());
        merge_snapshot(dir.path(), &old).unwrap();
        // an env_override writer: the alias is the whole identity
        let bare = snap("acct-a", NOW_MS + 60_000, Some((0.5, NOW_S + 60)), None);
        let (m, _) = merge_snapshot(dir.path(), &bare).unwrap();
        assert_eq!(m.org.as_deref(), Some("Acme"));
        assert_eq!(m.org_id.as_deref(), Some("org-1"));
        assert_eq!(m.email.as_deref(), Some("me@example.com"));
        assert_eq!(read_all(dir.path())[0].org_id.as_deref(), Some("org-1"));
        // a new value of the same org overrides the old one
        let mut newer = snap("acct-a", NOW_MS + 120_000, Some((0.6, NOW_S + 60)), None);
        newer.org = Some("Beta".into());
        newer.org_id = Some("org-1".into());
        newer.email = Some("new@example.com".into());
        let (m, _) = merge_snapshot(dir.path(), &newer).unwrap();
        assert_eq!(m.org.as_deref(), Some("Beta"));
        assert_eq!(m.org_id.as_deref(), Some("org-1"));
        assert_eq!(m.email.as_deref(), Some("new@example.com"));
    }

    #[test]
    fn identity_tier_and_observed_at_survive_a_writer_that_saw_neither() {
        use crate::usage::alias::IdentityTier;
        // an old writer's file has no keys at all: they are optional, the file loads (01M8P0E1)
        let mut v = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None).to_json();
        for key in ["identity_tier", "observed_at_ms"] {
            v.as_object_mut().unwrap().remove(key);
        }
        let old = Snapshot::from_json(&v).expect("an older writer's file still loads");
        assert_eq!((old.identity_tier, old.observed_at_ms), (None, None));
        // a bad value drops the field, never the snapshot (each field takes its own junk)
        for (tier_bad, obs_bad) in [
            (json!("logged-in"), json!("yesterday")),
            (json!(5), json!(-7)),
            (json!(""), json!(true)),
        ] {
            let mut v = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None).to_json();
            v["identity_tier"] = tier_bad;
            v["observed_at_ms"] = obs_bad;
            let got = Snapshot::from_json(&v).expect("the quota numbers survive");
            assert_eq!((got.identity_tier, got.observed_at_ms), (None, None));
        }
        // the merge: a writer that observed nothing keeps the old observation and tier
        let dir = tempfile::tempdir().unwrap();
        let mut with = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        with.identity_tier = Some(IdentityTier::Present);
        with.observed_at_ms = Some(NOW_MS);
        merge_snapshot(dir.path(), &with).unwrap();
        let mut quiet = snap("acct-a", NOW_MS + 60_000, Some((0.5, NOW_S + 60)), None);
        quiet.identity_tier = None;
        quiet.observed_at_ms = None;
        let (m, _) = merge_snapshot(dir.path(), &quiet).unwrap();
        assert_eq!(m.identity_tier, Some(IdentityTier::Present));
        assert_eq!(
            m.observed_at_ms,
            Some(NOW_MS),
            "a rewrite without a reading never moves the observation"
        );
        // a writer that did observe replaces both, even with a different tier
        let mut fresh = snap("acct-a", NOW_MS + 120_000, Some((0.6, NOW_S + 60)), None);
        fresh.identity_tier = Some(IdentityTier::Empty);
        fresh.observed_at_ms = Some(NOW_MS + 120_000);
        let (m, _) = merge_snapshot(dir.path(), &fresh).unwrap();
        assert_eq!(m.identity_tier, Some(IdentityTier::Empty));
        assert_eq!(m.observed_at_ms, Some(NOW_MS + 120_000));
    }

    #[test]
    fn a_pinned_no_org_reading_does_not_merge_into_a_known_org_book() {
        let dir = tempfile::tempdir().unwrap();
        let mut real = snap(
            "acct-a",
            NOW_MS,
            Some((0.30, NOW_S + 60)),
            Some((0.62, NOW_S + 3600)),
        );
        real.org = Some("personal".into());
        real.org_id = Some("org-real".into());
        real.email = Some("me@example.com".into());
        merge_snapshot(dir.path(), &real).unwrap();
        // an alias-pin writer (no org_id) carrying a DIFFERENT org's higher readings.
        let pinned = snap(
            "acct-a",
            NOW_MS + 60_000,
            Some((0.40, NOW_S + 60)),
            Some((0.80, NOW_S + 3600)),
        );
        let (m, wrote) = merge_snapshot(dir.path(), &pinned).unwrap();
        assert!(
            !wrote,
            "the pinned unknown-org reading must not write into the known-org file"
        );
        assert_eq!(m.org_id.as_deref(), Some("org-real"));
        let rows = read_all(dir.path());
        assert_eq!(
            rows[0].seven_day.as_ref().unwrap().pct,
            0.62,
            "known org 7d stays 0.62, not max->0.80"
        );
    }

    #[test]
    fn a_refused_merge_says_so_once_on_the_warn_channel() {
        // B96: the P1 refusal was silent — the pin host's numbers vanished with no clue.
        let dir = tempfile::tempdir().unwrap();
        let mut real = snap("acct-a", NOW_MS, Some((0.30, NOW_S + 60)), None);
        real.org = Some("personal".into());
        real.org_id = Some("org-real".into());
        real.email = Some("me@example.com".into());
        merge_snapshot(dir.path(), &real).unwrap();
        let pinned = snap("acct-a", NOW_MS + 60_000, Some((0.40, NOW_S + 60)), None);

        let mut lines: Vec<String> = Vec::new();
        let (m, wrote) = merge_snapshot_with_warn(
            dir.path(),
            &pinned,
            Some(&mut |l: &str| lines.push(l.to_string())),
        )
        .unwrap();
        assert!(!wrote);
        assert_eq!(m.org_id.as_deref(), Some("org-real"), "the old book stands");
        assert_eq!(lines.len(), 1, "one event on the refusal: {lines:?}");
        // B97: the channel carries the machine token only — the caller formats the wording,
        // so no identity value (or any display text at all) can leak from here.
        assert_eq!(lines[0], "no_org_id", "the refusal event: {}", lines[0]);
        // the plain entry point keeps refusing, silently
        let (m2, wrote2) = merge_snapshot(dir.path(), &pinned).unwrap();
        assert!(!wrote2);
        assert_eq!(m2.org_id, m.org_id);
        // a merge that is NOT refused says nothing
        lines.clear();
        let mut fresh = snap("acct-b", NOW_MS, Some((0.2, NOW_S + 60)), None);
        fresh.org_id = Some("org-b".into());
        merge_snapshot_with_warn(
            dir.path(),
            &fresh,
            Some(&mut |l: &str| lines.push(l.to_string())),
        )
        .unwrap();
        assert!(
            lines.is_empty(),
            "a successful merge must not warn: {lines:?}"
        );
    }

    #[test]
    fn json_round_trip_and_refusals() {
        let s = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        assert_eq!(Snapshot::from_json(&s.to_json()), Some(s.clone()));
        let mut v = s.to_json();
        v["schema"] = json!("codeforge.quota/2");
        assert_eq!(Snapshot::from_json(&v), None);
        let mut v = s.to_json();
        v["alias"] = json!("me@example.com");
        assert_eq!(Snapshot::from_json(&v), None);
        let mut v = s.to_json();
        v["five_hour"]["pct"] = json!(f64::NAN.to_string());
        assert_eq!(Snapshot::from_json(&v).unwrap().five_hour, None);
    }

    #[test]
    fn an_over_cap_pct_reads_as_the_cap_and_a_negative_one_is_refused() {
        let s = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        let mut v = s.to_json();
        v["five_hour"]["pct"] = json!(1.8);
        assert_eq!(
            Snapshot::from_json(&v).unwrap().five_hour.map(|w| w.pct),
            Some(PCT_CAP)
        );
        v["five_hour"]["pct"] = json!(-0.1);
        assert_eq!(Snapshot::from_json(&v).unwrap().five_hour, None);
    }

    #[test]
    fn an_old_file_over_the_cap_keeps_its_window_when_the_new_reading_has_none() {
        // fleet 01M7PDG6: the old reader dropped a 1.8 window, so the next write filed five_hour null
        let dir = tempfile::tempdir().unwrap();
        let old = snap(
            "acct-a",
            NOW_MS,
            Some((0.5, NOW_S + 3600)),
            Some((0.4, NOW_S + 86400)),
        );
        let mut v = old.to_json();
        v["five_hour"]["pct"] = json!(1.8);
        crate::live::write_live_json(dir.path(), "acct-a.json", &v).unwrap();
        let new = snap("acct-a", NOW_MS + 60_000, None, Some((0.45, NOW_S + 86400)));
        let (m, wrote) = merge_snapshot(dir.path(), &new).unwrap();
        assert!(wrote);
        assert_eq!(
            m.five_hour.map(|w| (w.pct, w.resets_at)),
            Some((PCT_CAP, NOW_S + 3600))
        );
        let back = read_own(dir.path(), "acct-a").unwrap();
        assert_eq!(back.five_hour.map(|w| w.pct), Some(PCT_CAP));
    }

    #[test]
    fn org_id_is_written_verbatim_and_null_when_absent_or_empty() {
        let mut s = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        assert!(s.to_json().get("org_id").is_some_and(|v| v.is_null()));
        s.org_id = Some(String::new());
        assert!(s.to_json().get("org_id").is_some_and(|v| v.is_null()));
        s.org_id = Some("0f3c2a1e-aaaa-bbbb-cccc-1234567890ab".into());
        let dir = tempfile::tempdir().unwrap();
        merge_snapshot(dir.path(), &s).unwrap();
        let raw = std::fs::read_to_string(dir.path().join("acct-a.json")).unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["org_id"], "0f3c2a1e-aaaa-bbbb-cccc-1234567890ab");
        assert_eq!(v["schema"], SCHEMA);
        assert_eq!(Snapshot::from_json(&v), Some(s));
    }

    #[test]
    fn a_snapshot_file_without_org_id_still_reads_back() {
        let s = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        let mut v = s.to_json();
        v.as_object_mut().unwrap().remove("org_id");
        let back = Snapshot::from_json(&v).unwrap();
        assert_eq!(back.org_id, None);
        assert_eq!(back, s);
    }

    #[test]
    fn auth_state_round_trips_and_an_old_file_reads_without_it() {
        let mut s = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        s.auth_state = Some(AuthState::Revoked);
        let v = s.to_json();
        assert_eq!(v["auth_state"], "revoked");
        assert_eq!(Snapshot::from_json(&v), Some(s.clone()));
        // a file from before the key has no key at all
        let mut v = s.to_json();
        v.as_object_mut().unwrap().remove("auth_state");
        assert_eq!(Snapshot::from_json(&v).unwrap().auth_state, None);
        // a value off the set is dropped, not a reason to lose the quota numbers
        for bad in [json!("bogus"), json!("OK"), json!(5), json!(null)] {
            let mut v = s.to_json();
            v["auth_state"] = bad;
            let got = Snapshot::from_json(&v).expect("the quota numbers survive");
            assert_eq!(got.auth_state, None);
        }
        // an absent state is omitted from the JSON
        let s = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        assert!(s.to_json().get("auth_state").is_none());
        // the merge keeps the newest writer's state
        let dir = tempfile::tempdir().unwrap();
        let with_state = |at: i64, state: AuthState| {
            let mut s = snap("acct-a", at, Some((0.32, NOW_S + 60)), None);
            s.auth_state = Some(state);
            s
        };
        merge_snapshot(dir.path(), &with_state(NOW_MS, AuthState::Revoked)).unwrap();
        let (m, wrote) = merge_snapshot(
            dir.path(),
            &snap("acct-a", NOW_MS + 60_000, Some((0.5, NOW_S + 60)), None),
        )
        .unwrap();
        assert!(wrote);
        assert_eq!(m.auth_state, Some(AuthState::Revoked));
        let (m, _) =
            merge_snapshot(dir.path(), &with_state(NOW_MS + 120_000, AuthState::Ok)).unwrap();
        assert_eq!(m.auth_state, Some(AuthState::Ok));
    }

    #[test]
    fn constrained_skips_expired_windows_and_picks_the_higher() {
        let s = snap(
            "acct-a",
            NOW_MS,
            Some((0.9, NOW_S + 60)),
            Some((0.5, NOW_S + 9000)),
        );
        assert_eq!(
            s.constrained(NOW_S).map(|(l, w)| (l, w.pct)),
            Some(("5h", 0.9))
        );
        // the 5h window reset: unknown, the 7d one stands
        let s = snap(
            "acct-a",
            NOW_MS,
            Some((0.9, NOW_S - 1)),
            Some((0.5, NOW_S + 9000)),
        );
        assert_eq!(
            s.constrained(NOW_S).map(|(l, w)| (l, w.pct)),
            Some(("7d", 0.5))
        );
        // both reset: nothing to show
        let s = snap("acct-a", NOW_MS, Some((0.9, NOW_S)), Some((0.5, NOW_S - 5)));
        assert_eq!(s.constrained(NOW_S), None);
    }

    #[cfg(unix)]
    #[test]
    fn write_is_0600_in_a_0700_dir_and_throttled() {
        use std::os::unix::fs::PermissionsExt;
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let s = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        assert!(merge_snapshot(&dir, &s).unwrap().1);
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir.join("acct-a.json")), 0o600);
        assert_eq!(mode(&dir), 0o700);
        // same numbers 10 s later: not rewritten
        let later = Snapshot {
            written_at_ms: NOW_MS + 10_000,
            ..s.clone()
        };
        assert!(!merge_snapshot(&dir, &later).unwrap().1);
        // a changed percentage: rewritten at once
        let changed = snap("acct-a", NOW_MS + 11_000, Some((0.33, NOW_S + 60)), None);
        assert!(merge_snapshot(&dir, &changed).unwrap().1);
        // the same numbers 30 s on: rewritten (keeps the age fresh)
        let aged = Snapshot {
            written_at_ms: NOW_MS + 41_000,
            ..changed
        };
        assert!(merge_snapshot(&dir, &aged).unwrap().1);
        // a snapshot found wider than 0600 is rewritten at once, back to 0600
        std::fs::set_permissions(
            dir.join("acct-a.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        let soon = Snapshot {
            written_at_ms: NOW_MS + 42_000,
            ..aged.clone()
        };
        assert!(merge_snapshot(&dir, &soon).unwrap().1);
        assert_eq!(mode(&dir.join("acct-a.json")), 0o600);
        // the rewrite still merges: a lower value of the same window does not land
        std::fs::set_permissions(
            dir.join("acct-a.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        let lower = snap("acct-a", NOW_MS + 43_000, Some((0.02, NOW_S + 60)), None);
        let (merged, wrote) = merge_snapshot(&dir, &lower).unwrap();
        assert!(wrote);
        assert_eq!(mode(&dir.join("acct-a.json")), 0o600);
        assert_eq!(merged.five_hour.map(|w| w.pct), Some(0.33));
        assert_eq!(
            read_bounded(&dir.join("acct-a.json"))
                .unwrap()
                .five_hour
                .map(|w| w.pct),
            Some(0.33)
        );
        // an invalid alias is never written
        let bad = snap("Me@x", NOW_MS, Some((0.1, NOW_S + 60)), None);
        assert!(!merge_snapshot(&dir, &bad).unwrap().1);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn readings_that_all_lose_the_merge_do_not_renew_the_age() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        // 11% seen at NOW, in the window resetting at NOW_S + 3 days
        let s = snap(
            "acct-a",
            NOW_MS,
            Some((0.99, NOW_S + 60)),
            Some((0.11, NOW_S + 3 * 86_400)),
        );
        assert!(merge_snapshot(&dir, &s).unwrap().1);
        // an hour on, a session reports an older 5h window and a lower 7d value
        let stale = snap(
            "acct-a",
            NOW_MS + 3_600_000,
            Some((0.40, NOW_S - 4 * 3600)),
            Some((0.05, NOW_S + 3 * 86_400)),
        );
        let (merged, wrote) = merge_snapshot(&dir, &stale).unwrap();
        assert!(!wrote);
        assert_eq!(merged.seven_day.as_ref().map(|w| w.pct), Some(0.11));
        let file = read_bounded(&dir.join("acct-a.json")).unwrap();
        assert_eq!(file.written_at_ms, NOW_MS);
        // so seven hours after the last taken reading it is no longer shown as current
        assert!(read_others(&dir, "acct-b", NOW_MS + 7 * 3_600_000).is_empty());
        // a reading that is taken renews it
        let higher = snap(
            "acct-a",
            NOW_MS + 7_200_000,
            None,
            Some((0.57, NOW_S + 3 * 86_400)),
        );
        let (merged, wrote) = merge_snapshot(&dir, &higher).unwrap();
        assert!(wrote);
        assert_eq!(merged.written_at_ms, NOW_MS + 7_200_000);
        assert_eq!(merged.five_hour.as_ref().map(|w| w.pct), Some(0.99));
        assert_eq!(
            read_bounded(&dir.join("acct-a.json"))
                .unwrap()
                .written_at_ms,
            NOW_MS + 7_200_000
        );
    }

    #[test]
    fn a_newer_reading_of_another_running_window_replaces_an_older_one() {
        // a team host, 2026-11-09: at 06:13 TW a session wrote 7d 11% (week resetting Mon 11-16
        // 04:00, the account it was logged in to before) under acct-337c98de; from 20:07 the real
        // readings say 63% in the week resetting Thu 11-12 12:00. The newer reading must win.
        const T0: i64 = 1_794_176_000_231;
        const T1: i64 = 1_794_226_020_000;
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let mut team = snap(
            "acct-a",
            T0,
            Some((0.99, 1_794_181_200)),
            Some((0.11, 1_794_772_800)),
        );
        team.five_hour = seen(team.five_hour, T0, "s-team");
        team.seven_day = seen(team.seven_day, T0, "s-team");
        assert!(merge_snapshot(&dir, &team).unwrap().1);
        let mut now = snap(
            "acct-a",
            T1,
            Some((0.20, T1 / 1000 + 3 * 3600)),
            Some((0.63, 1_794_456_000)),
        );
        now.five_hour = seen(now.five_hour, T1, "s-now");
        now.seven_day = seen(now.seven_day, T1, "s-now");
        let (merged, wrote) = merge_snapshot(&dir, &now).unwrap();
        assert!(wrote);
        assert_eq!(merged.seven_day.as_ref().map(|w| w.pct), Some(0.63));
        assert_eq!(merged.five_hour.as_ref().map(|w| w.pct), Some(0.20));
        assert_eq!(merged.written_at_ms, T1);
        assert_eq!(on_disk(&dir), (Some(0.20), Some(0.63)));
        // later, an idle session still in the 5h window that is over and lower in this week:
        // neither replaces anything and the age is not renewed
        let mut idle = snap(
            "acct-a",
            T1 + 60_000,
            Some((0.99, 1_794_181_200)),
            Some((0.40, 1_794_456_000)),
        );
        idle.five_hour = seen(idle.five_hour, T1 + 60_000, "s-idle");
        // the idle session re-sends a response taken before the file's reading
        idle.seven_day = seen(idle.seven_day, T1 - 60_000, "s-idle");
        let (merged, wrote) = merge_snapshot(&dir, &idle).unwrap();
        assert!(!wrote);
        assert_eq!(merged.written_at_ms, T1);
        assert_eq!(on_disk(&dir), (Some(0.20), Some(0.63)));
    }

    #[test]
    fn of_two_windows_that_are_over_the_later_one_stays() {
        let at = 1_000_000_000;
        let w = |pct: f64, resets_at: i64, seen_ms: i64| Window {
            pct,
            resets_at,
            seen: Some(Seen {
                at_ms: seen_ms,
                session: "s".into(),
            }),
        };
        let newer_window = w(0.5, at / 1000 - 100, at);
        let older_window = w(0.9, at / 1000 - 9000, at + 1000);
        assert_eq!(
            merge_window(Some(&newer_window), Some(&older_window)),
            Some(newer_window)
        );
    }

    fn seen(w: Option<Window>, at_ms: i64, session: &str) -> Option<Window> {
        w.map(|w| Window {
            seen: Some(Seen {
                at_ms,
                session: session.to_string(),
            }),
            ..w
        })
    }

    fn on_disk(dir: &Path) -> (Option<f64>, Option<f64>) {
        let s = read_bounded(&dir.join("acct-a.json")).unwrap();
        (s.five_hour.map(|w| w.pct), s.seven_day.map(|w| w.pct))
    }

    /// Measured 2026-11-06: an active and an idle session of one account alternate
    /// every second, the idle one carrying its last (lower) value of the same window.
    #[test]
    fn interleaved_sessions_never_lower_a_window() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        let fresh = |at| {
            let mut s = snap(
                "acct-a",
                at,
                Some((0.15, NOW_S + 60)),
                Some((0.52, NOW_S + 9000)),
            );
            s.five_hour = seen(s.five_hour, at, "sess-active");
            s.seven_day = seen(s.seven_day, at, "sess-active");
            s
        };
        let stale = |at| {
            snap(
                "acct-a",
                at,
                Some((0.02, NOW_S + 60)),
                Some((0.48, NOW_S + 9000)),
            )
        };
        for i in 0..6 {
            let at = NOW_MS + i * 1000;
            let (merged, _) = if i % 2 == 0 {
                merge_snapshot(&dir, &fresh(at)).unwrap()
            } else {
                merge_snapshot(&dir, &stale(at)).unwrap()
            };
            assert_eq!(on_disk(&dir), (Some(0.15), Some(0.52)), "write {i}");
            assert_eq!(merged.five_hour.as_ref().map(|w| w.pct), Some(0.15));
            assert_eq!(merged.seven_day.as_ref().map(|w| w.pct), Some(0.52));
        }
        // provenance names the session that saw the kept value, and when; the same value
        // again inside WRITE_EVERY_MS is not rewritten, so it is the first sighting
        let kept = read_bounded(&dir.join("acct-a.json")).unwrap();
        assert_eq!(
            kept.five_hour.unwrap().seen,
            Some(Seen {
                at_ms: NOW_MS,
                session: "sess-active".into()
            })
        );
    }

    #[test]
    fn the_same_session_lowering_its_own_window_is_taken_and_renews_the_age() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        let at_pct = |at: i64, pct: f64| {
            let mut s = snap("acct-a", at, None, Some((pct, NOW_S + 3 * 86_400)));
            s.seven_day = seen(s.seven_day, at, "sess-a");
            s
        };
        assert!(merge_snapshot(&dir, &at_pct(NOW_MS, 0.96)).unwrap().1);
        let later = NOW_MS + 3_600_000;
        let (merged, wrote) = merge_snapshot(&dir, &at_pct(later, 0.82)).unwrap();
        assert!(wrote);
        assert_eq!(merged.seven_day.as_ref().map(|w| w.pct), Some(0.82));
        assert_eq!(merged.written_at_ms, later);
        let file = read_bounded(&dir.join("acct-a.json")).unwrap();
        assert_eq!(file.written_at_ms, later);
        assert_eq!(on_disk(&dir), (None, Some(0.82)));
    }

    #[test]
    fn an_older_reading_from_another_session_with_a_lower_value_is_dropped() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        let from = |at: i64, pct: f64, session: &str| {
            let mut s = snap("acct-a", NOW_MS, None, Some((pct, NOW_S + 3 * 86_400)));
            s.seven_day = seen(s.seven_day, at, session);
            s
        };
        assert!(
            merge_snapshot(&dir, &from(NOW_MS, 0.96, "sess-a"))
                .unwrap()
                .1
        );
        // an idle session re-sends its last response: its reading is hours old
        let idle = from(NOW_MS - 3_600_000, 0.82, "sess-b");
        let (merged, _) = merge_snapshot(&dir, &idle).unwrap();
        assert_eq!(merged.seven_day.as_ref().map(|w| w.pct), Some(0.96));
        assert_eq!(on_disk(&dir), (None, Some(0.96)));
    }

    #[test]
    fn a_later_lower_reading_after_a_reset_beats_the_idle_sessions_and_stays() {
        // reset keeps the window's reset time: 96 % before, a fresh call after reports 2 %
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        let from = |at: i64, pct: f64, session: &str| {
            let mut s = snap("acct-a", NOW_MS, None, Some((pct, NOW_S + 3 * 86_400)));
            s.seven_day = seen(s.seven_day, at, session);
            s
        };
        assert!(
            merge_snapshot(&dir, &from(NOW_MS, 0.96, "sess-a"))
                .unwrap()
                .1
        );
        let (merged, wrote) =
            merge_snapshot(&dir, &from(NOW_MS + 600_000, 0.02, "sess-b")).unwrap();
        assert!(wrote);
        assert_eq!(merged.seven_day.as_ref().map(|w| w.pct), Some(0.02));
        // sess-a is idle with its pre-reset reading (old time): it must not lift the value back
        let (merged, _) = merge_snapshot(&dir, &from(NOW_MS, 0.96, "sess-a")).unwrap();
        assert_eq!(merged.seven_day.as_ref().map(|w| w.pct), Some(0.02));
        assert_eq!(on_disk(&dir), (None, Some(0.02)));
        // and the reset time moving by less than SAME_WINDOW_S does not change that
        let mut moved = from(NOW_MS + 700_000, 0.03, "sess-c");
        moved.seven_day.as_mut().unwrap().resets_at += 120;
        let (merged, _) = merge_snapshot(&dir, &moved).unwrap();
        assert_eq!(merged.seven_day.as_ref().map(|w| w.pct), Some(0.03));
    }

    #[test]
    fn a_later_window_replaces_an_earlier_one_is_dropped() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        merge_snapshot(&dir, &snap("acct-a", NOW_MS, Some((0.9, NOW_S + 60)), None)).unwrap();
        // the 5h window reset: a later resets_at with a lower value replaces it
        let next = snap("acct-a", NOW_MS + 1000, Some((0.03, NOW_S + 18_060)), None);
        merge_snapshot(&dir, &next).unwrap();
        assert_eq!(on_disk(&dir), (Some(0.03), None));
        // an idle session still holding the old window does not bring it back
        let old = snap("acct-a", NOW_MS + 2000, Some((0.9, NOW_S + 60)), None);
        let (merged, _) = merge_snapshot(&dir, &old).unwrap();
        assert_eq!(on_disk(&dir), (Some(0.03), None));
        assert_eq!(merged.five_hour.unwrap().resets_at, NOW_S + 18_060);
        // resets_at a few seconds apart is the same window: the larger value stands
        let jitter = snap("acct-a", NOW_MS + 3000, Some((0.01, NOW_S + 18_063)), None);
        merge_snapshot(&dir, &jitter).unwrap();
        assert_eq!(on_disk(&dir), (Some(0.03), None));
        // a writer that saw no 7d window keeps the stored one
        merge_snapshot(
            &dir,
            &snap("acct-a", NOW_MS + 4000, None, Some((0.4, NOW_S + 9000))),
        )
        .unwrap();
        merge_snapshot(
            &dir,
            &snap("acct-a", NOW_MS + 5000, Some((0.05, NOW_S + 18_060)), None),
        )
        .unwrap();
        assert_eq!(on_disk(&dir), (Some(0.05), Some(0.4)));
    }

    #[test]
    fn seen_round_trips_and_a_bad_writer_id_is_dropped() {
        let mut s = snap("acct-a", NOW_MS, Some((0.32, NOW_S + 60)), None);
        s.five_hour = seen(s.five_hour, NOW_MS - 5, "0f3c-session_1");
        assert_eq!(Snapshot::from_json(&s.to_json()), Some(s.clone()));
        let mut v = s.to_json();
        v["five_hour"]["seen_by"] = json!("../etc");
        let w = Snapshot::from_json(&v).unwrap().five_hour.unwrap();
        assert_eq!((w.pct, w.seen), (0.32, None));
    }

    /// PM 01M9CP30: the derived alias (org) and the override alias (no org) of one account share
    /// a session; the newer reading stands and the duplicate is named, not silently dropped.
    fn pool(alias: &str, org: Option<&str>, five_at: i64, seven_at: i64) -> Snapshot {
        let mut s = snap(alias, 1, Some((0.5, five_at)), Some((0.4, seven_at)));
        s.org = org.map(str::to_string);
        s
    }

    #[test]
    fn the_pool_is_the_one_account_whose_two_windows_match_the_stdin_reset_times() {
        // PM 01M9DHV1PE rule A: the session's token reports personal's reset times while the
        // login file says Stranity; the name follows the reset times
        let snaps = vec![
            pool(
                "acct-65d2bffc",
                Some("Stranity"),
                1_796_836_800,
                1_797_192_000,
            ),
            pool(
                "acct-61468014",
                Some("personal"),
                1_796_828_400,
                1_797_379_200,
            ),
        ];
        let got = matched_account(snaps, Some(1_796_828_400), Some(1_797_379_200), None)
            .and_then(|s| s.org);
        assert_eq!(got.as_deref(), Some("personal"));
    }

    #[test]
    fn one_matching_window_is_not_a_match() {
        let snaps = vec![pool("acct-a", Some("personal"), 1_000_000, 9_000_000)];
        // five matches, seven is a different week
        assert_eq!(
            matched_account(snaps.clone(), Some(1_000_000), Some(9_500_000), None)
                .and_then(|s| s.org),
            None
        );
        // seven matches, five is a different window
        assert_eq!(
            matched_account(snaps, Some(1_500_000), Some(9_000_000), None).and_then(|s| s.org),
            None
        );
    }

    #[test]
    fn an_unnamed_alias_file_with_the_same_windows_is_the_named_pools_twin() {
        // control host 2026-12-09: the alias-pinned lane's file names no org and shares both
        // reset times and (within a point) both percentages with personal's file
        let mut twin = pool("acct-913e8550", None, 1_000_000, 9_000_000);
        twin.five_hour.as_mut().unwrap().pct = 0.52;
        twin.seven_day.as_mut().unwrap().pct = 0.41;
        let named = pool("acct-61468014", Some("personal"), 1_000_000, 9_000_000);
        let snaps = vec![named.clone(), twin.clone()];
        let hit = |s: Vec<Snapshot>| {
            matched_account(s, Some(1_000_000), Some(9_000_000), None).and_then(|s| s.org)
        };
        assert_eq!(hit(snaps).as_deref(), Some("personal"));
        // an unnamed file that disagrees on a percentage is another account: not confirmed
        twin.five_hour.as_mut().unwrap().pct = 0.90;
        assert_eq!(hit(vec![named.clone(), twin]), None);
        // two named matches stay ambiguous even with an unnamed twin around
        let other = pool("acct-b", Some("Stranity"), 1_000_000, 9_000_000);
        let free = pool("acct-913e8550", None, 1_000_000, 9_000_000);
        assert_eq!(hit(vec![named, other, free]), None);
    }

    #[test]
    fn two_pools_with_the_same_reset_times_are_never_guessed() {
        // negative control: both accounts reset at the same instants
        let snaps = vec![
            pool("acct-a", Some("personal"), 1_000_000, 9_000_000),
            pool("acct-b", Some("Stranity"), 1_000_000, 9_000_000),
        ];
        assert_eq!(
            matched_account(snaps, Some(1_000_000), Some(9_000_000), None).and_then(|s| s.org),
            None
        );
    }

    #[test]
    fn cookys_and_singularaion_same_reset_times_no_session_are_unmatched() {
        // live PM seat: login org cookys, table pool singularaion, identical windows, no session tie-break
        let snaps = vec![
            pool("acct-cookys", Some("cookys"), 1_000_000, 9_000_000),
            pool(
                "acct-singularaion",
                Some("singularaion"),
                1_000_000,
                9_000_000,
            ),
        ];
        let matched = matched_account(snaps, Some(1_000_000), Some(9_000_000), None);
        assert_eq!(matched, None);
        let label = crate::cli::statusline::pool_label_for(
            matched.as_ref().and_then(|s| s.org.as_deref()),
            Some("cookys"),
        );
        assert_eq!(label, "cookys⚠");
        assert_ne!(label, "池名待確認");
    }

    #[test]
    fn a_tie_between_named_pools_is_broken_by_the_session_that_one_of_them_has_seen() {
        let seen = |mut s: Snapshot, ids: &[&str]| {
            s.seen_sessions = ids
                .iter()
                .map(|id| Seen {
                    at_ms: 1,
                    session: id.to_string(),
                })
                .collect();
            s
        };
        let a = |ids: &[&str]| seen(pool("acct-a", Some("personal"), 1_000_000, 9_000_000), ids);
        let b = |ids: &[&str]| seen(pool("acct-b", Some("Stranity"), 1_000_000, 9_000_000), ids);
        let hit = |v: Vec<Snapshot>, sid: Option<&str>| {
            matched_account(v, Some(1_000_000), Some(9_000_000), sid).and_then(|s| s.org)
        };
        // (a) only one has seen the session
        assert_eq!(
            hit(vec![a(&["s1"]), b(&["s2"])], Some("s1")).as_deref(),
            Some("personal")
        );
        // (b) both have: not guessed
        assert_eq!(hit(vec![a(&["s1"]), b(&["s1"])], Some("s1")), None);
        // (c) neither has
        assert_eq!(hit(vec![a(&["s2"]), b(&["s3"])], Some("s1")), None);
        // (d) no session: as before
        assert_eq!(hit(vec![a(&["s1"]), b(&["s2"])], None), None);
        // (e) the session is seen only by a file that names no org
        let unnamed = seen(pool("acct-c", None, 1_000_000, 9_000_000), &["s1"]);
        assert_eq!(hit(vec![a(&["s2"]), b(&["s3"]), unnamed], Some("s1")), None);
    }

    #[test]
    fn the_tolerance_is_same_window_s_exclusive() {
        let snaps = vec![pool("acct-a", Some("personal"), 1_000_000, 9_000_000)];
        let at = |d: i64| {
            matched_account(
                snaps.clone(),
                Some(1_000_000 + d),
                Some(9_000_000 + d),
                None,
            )
            .and_then(|s| s.org)
        };
        assert_eq!(at(SAME_WINDOW_S - 1).as_deref(), Some("personal"));
        assert_eq!(at(-(SAME_WINDOW_S - 1)).as_deref(), Some("personal"));
        assert_eq!(at(SAME_WINDOW_S), None);
    }

    #[test]
    fn a_missing_stdin_window_or_an_unnamed_org_is_not_confirmed() {
        let snaps = vec![pool("acct-a", Some("personal"), 1_000_000, 9_000_000)];
        assert_eq!(
            matched_account(snaps.clone(), Some(1_000_000), None, None).and_then(|s| s.org),
            None
        );
        assert_eq!(matched_account(snaps, None, None, None), None);
        let unnamed = vec![pool("acct-a", None, 1_000_000, 9_000_000)];
        assert_eq!(
            matched_account(unnamed, Some(1_000_000), Some(9_000_000), None).and_then(|s| s.org),
            None
        );
    }

    #[test]
    fn seven_day_only_stdin_matches_one_named_account() {
        let snaps = vec![
            pool("acct-a", Some("personal"), 1_000_000, 9_000_000),
            pool("acct-b", Some("work"), 1_000_000, 8_000_000),
        ];
        let got = matched_account(snaps, None, Some(9_000_000), None);
        assert_eq!(got.and_then(|s| s.org).as_deref(), Some("personal"));
    }

    #[test]
    fn seven_day_only_stdin_matching_two_named_accounts_is_not_confirmed() {
        let snaps = vec![
            pool("acct-a", Some("personal"), 1_000_000, 9_000_000),
            pool("acct-b", Some("work"), 2_000_000, 9_000_000),
        ];
        assert_eq!(matched_account(snaps, None, Some(9_000_000), None), None);
    }

    #[test]
    fn seven_day_only_stdin_matching_nothing_or_an_unnamed_org_is_not_confirmed() {
        let snaps = vec![pool("acct-a", Some("personal"), 1_000_000, 9_000_000)];
        assert_eq!(matched_account(snaps, None, Some(5_000_000), None), None);
        let unnamed = vec![pool("acct-a", None, 1_000_000, 9_000_000)];
        assert_eq!(
            matched_account(unnamed, None, Some(9_000_000), None).and_then(|s| s.org),
            None
        );
    }

    #[test]
    fn same_session_in_an_org_file_and_a_no_org_file_collapses_to_the_newer_and_is_reported() {
        let seen = |at_ms: i64, session: &str| Seen {
            at_ms,
            session: session.into(),
        };
        let mut with_org = snap("acct-aaaaaaaa", NOW_MS, None, Some((0.99, NOW_S + 86_400)));
        with_org.org_id = Some("org-1".into());
        with_org.seen_sessions = vec![seen(NOW_MS, "sess-1")];
        let mut no_org = snap(
            "acct-bbbbbbbb",
            NOW_MS + 5_000,
            None,
            Some((0.07, NOW_S + 86_400)),
        );
        no_org.seen_sessions = vec![seen(NOW_MS, "sess-1"), seen(NOW_MS, "sess-2")];
        let (kept, dups) = collapse_duplicates(vec![with_org.clone(), no_org.clone()]);
        assert_eq!(
            kept.iter().map(|s| s.alias.as_str()).collect::<Vec<_>>(),
            ["acct-bbbbbbbb"]
        );
        assert_eq!(
            dups,
            vec![Duplicate {
                dropped: "acct-aaaaaaaa".into(),
                kept: "acct-bbbbbbbb".into()
            }]
        );
        // the org file newer: it stands
        with_org.written_at_ms = NOW_MS + 9_000;
        let (kept, _) = collapse_duplicates(vec![with_org.clone(), no_org.clone()]);
        assert_eq!(kept[0].alias, "acct-aaaaaaaa");
        // no common session, or both with an org: two accounts, nothing collapses
        let mut other = no_org.clone();
        other.seen_sessions = vec![seen(NOW_MS, "sess-9")];
        assert!(collapse_duplicates(vec![with_org.clone(), other])
            .1
            .is_empty());
        let mut org2 = no_org;
        org2.org_id = Some("org-2".into());
        assert!(collapse_duplicates(vec![with_org, org2]).1.is_empty());
    }

    #[test]
    fn read_others_filters_and_orders() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        for s in [
            snap("acct-own", NOW_MS, Some((0.99, NOW_S + 60)), None),
            snap(
                "acct-b",
                NOW_MS - 1000,
                Some((0.2, NOW_S + 60)),
                Some((0.81, NOW_S + 9000)),
            ),
            snap("acct-c", NOW_MS - 2000, Some((0.12, NOW_S + 60)), None),
            snap(
                "acct-old",
                NOW_MS - MAX_AGE_MS,
                Some((0.5, NOW_S + 60)),
                None,
            ),
            snap("acct-reset", NOW_MS, Some((0.7, NOW_S - 1)), None),
        ] {
            crate::live::write_live_json(&dir, &format!("{}.json", s.alias), &s.to_json()).unwrap();
        }
        let got: Vec<String> = read_others(&dir, "acct-own", NOW_MS)
            .into_iter()
            .map(|s| s.alias)
            .collect();
        assert_eq!(got, ["acct-b", "acct-c"]);
        assert!(read_others(&base.path().join("missing"), "x", NOW_MS).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn read_is_bounded_and_skips_links_big_and_bad_files() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        let good = snap("acct-b", NOW_MS, Some((0.4, NOW_S + 60)), None);
        crate::live::write_live_json(&dir, "acct-b.json", &good.to_json()).unwrap();
        // a symlink to a good snapshot elsewhere is not read
        let elsewhere = base.path().join("acct-l.json");
        std::fs::write(
            &elsewhere,
            snap("acct-l", NOW_MS, Some((0.4, NOW_S + 60)), None)
                .to_json()
                .to_string(),
        )
        .unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.join("acct-l.json")).unwrap();
        // over 4 KiB (a valid snapshot padded with spaces)
        let mut big = snap("acct-big", NOW_MS, Some((0.4, NOW_S + 60)), None)
            .to_json()
            .to_string();
        big.push_str(&" ".repeat(5000));
        std::fs::write(dir.join("acct-big.json"), big).unwrap();
        std::fs::write(dir.join("acct-bad.json"), "{not json").unwrap();
        std::fs::create_dir(dir.join("acct-dir.json")).unwrap();
        let got: Vec<String> = read_others(&dir, "acct-own", NOW_MS)
            .into_iter()
            .map(|s| s.alias)
            .collect();
        assert_eq!(got, ["acct-b"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_is_skipped_without_blocking() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        let good = snap("acct-b", NOW_MS, Some((0.4, NOW_S + 60)), None);
        crate::live::write_live_json(&dir, "acct-b.json", &good.to_json()).unwrap();
        let fifo =
            std::ffi::CString::new(dir.join("acct-f.json").as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a valid NUL-terminated path; mkfifo has no other preconditions.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        // no writer ever opens it: a blocking open would hang this test
        let (tx, rx) = std::sync::mpsc::channel();
        let d = dir.clone();
        std::thread::spawn(move || {
            let got: Vec<String> = read_others(&d, "acct-own", NOW_MS)
                .into_iter()
                .map(|s| s.alias)
                .collect();
            let _ = tx.send(got);
        });
        let got = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("read_others blocked on a FIFO");
        assert_eq!(got, ["acct-b"]);
    }

    #[test]
    fn read_takes_at_most_max_files() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("q");
        for i in 0..(MAX_FILES + 4) {
            let s = snap(
                &format!("acct-{i:02}"),
                NOW_MS,
                Some((0.1, NOW_S + 60)),
                None,
            );
            crate::live::write_live_json(&dir, &format!("{}.json", s.alias), &s.to_json()).unwrap();
        }
        assert_eq!(read_others(&dir, "x", NOW_MS).len(), MAX_FILES);
    }

    fn entry(id: &str, at_ms: i64) -> Seen {
        Seen {
            at_ms,
            session: id.to_string(),
        }
    }

    fn ids_of(dir: &std::path::Path, alias: &str) -> Vec<String> {
        read_own(dir, alias)
            .unwrap()
            .seen_sessions
            .iter()
            .map(|s| s.session.clone())
            .collect()
    }

    #[test]
    fn two_sessions_keep_both_ids() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = snap("acct", NOW_MS, Some((0.40, NOW_S)), None);
        a.seen_sessions = vec![entry("session-a", NOW_MS)];
        let (stored, wrote) = merge_snapshot(dir.path(), &a).unwrap();
        assert!(wrote);
        assert_eq!(stored.seen_sessions.len(), 1);

        let mut b = snap("acct", NOW_MS + 1_000, Some((0.50, NOW_S)), None);
        b.seen_sessions = vec![entry("session-b", NOW_MS + 1_000)];
        let (stored, wrote) = merge_snapshot(dir.path(), &b).unwrap();
        assert!(wrote);
        let mut ids = ids_of(dir.path(), "acct");
        ids.sort();
        assert_eq!(ids, vec!["session-a".to_string(), "session-b".to_string()]);
        assert!(stored
            .seen_sessions
            .iter()
            .any(|s| s.session == "session-a"));
        assert!(stored
            .seen_sessions
            .iter()
            .any(|s| s.session == "session-b"));
    }

    #[test]
    fn losing_reading_registers_without_touching_windows_or_write_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = snap("acct", NOW_MS, Some((0.80, NOW_S)), Some((0.30, NOW_S)));
        first.observed_at_ms = Some(NOW_MS);
        first.seen_sessions = vec![entry("winner", NOW_MS)];
        let (stored, wrote) = merge_snapshot(dir.path(), &first).unwrap();
        assert!(wrote);
        assert_eq!(stored.written_at_ms, NOW_MS);

        let mut lower = snap(
            "acct",
            NOW_MS + 2_000,
            Some((0.10, NOW_S)),
            Some((0.05, NOW_S)),
        );
        lower.observed_at_ms = Some(NOW_MS + 2_000);
        lower.seen_sessions = vec![entry("loser", NOW_MS + 2_000)];
        let (stored, wrote) = merge_snapshot(dir.path(), &lower).unwrap();
        assert!(wrote);
        assert_eq!(stored.written_at_ms, NOW_MS);
        assert_eq!(stored.observed_at_ms, Some(NOW_MS));
        assert_eq!(stored.five_hour.as_ref().map(|w| w.pct), Some(0.80));
        assert_eq!(stored.seven_day.as_ref().map(|w| w.pct), Some(0.30));
        let on_disk = read_own(dir.path(), "acct").unwrap();
        assert_eq!(on_disk.written_at_ms, NOW_MS);
        assert_eq!(on_disk.observed_at_ms, Some(NOW_MS));
        assert_eq!(on_disk.five_hour.as_ref().map(|w| w.pct), Some(0.80));
        assert_eq!(on_disk.seven_day.as_ref().map(|w| w.pct), Some(0.30));
        assert!(on_disk
            .seen_sessions
            .iter()
            .any(|s| s.session == "winner" && s.at_ms == NOW_MS));
        assert!(on_disk
            .seen_sessions
            .iter()
            .any(|s| s.session == "loser" && s.at_ms == NOW_MS + 2_000));
    }

    #[test]
    fn registration_throttle_is_per_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = snap("acct", NOW_MS, Some((0.40, NOW_S)), None);
        a.seen_sessions = vec![entry("session-a", NOW_MS)];
        assert!(merge_snapshot(dir.path(), &a).unwrap().1);

        let mut again = snap("acct", NOW_MS + 1_000, Some((0.40, NOW_S)), None);
        again.seen_sessions = vec![entry("session-a", NOW_MS + 1_000)];
        let (stored, wrote) = merge_snapshot(dir.path(), &again).unwrap();
        assert!(!wrote);
        let on_disk = read_own(dir.path(), "acct").unwrap();
        assert_eq!(on_disk.seen_sessions, vec![entry("session-a", NOW_MS)]);
        assert_eq!(on_disk.written_at_ms, NOW_MS);
        let _ = stored;

        let mut higher = snap("acct", NOW_MS + 5_000, Some((0.70, NOW_S)), None);
        higher.seen_sessions = vec![entry("session-b", NOW_MS + 5_000)];
        let (stored, wrote) = merge_snapshot(dir.path(), &higher).unwrap();
        assert!(wrote);
        assert_eq!(stored.written_at_ms, NOW_MS + 5_000);
        assert!(stored
            .seen_sessions
            .iter()
            .any(|s| s.session == "session-a" && s.at_ms == NOW_MS));

        let mut stale = snap("acct", NOW_MS + 5_000 + 1_000, Some((0.10, NOW_S)), None);
        stale.seen_sessions = vec![entry("session-a", NOW_MS + 6_000)];
        assert!(!merge_snapshot(dir.path(), &stale).unwrap().1);

        let refresh_at = NOW_MS + 5_000 + WRITE_EVERY_MS;
        let mut refresh = snap("acct", refresh_at, Some((0.10, NOW_S)), None);
        refresh.seen_sessions = vec![entry("session-a", refresh_at)];
        let (stored, wrote) = merge_snapshot(dir.path(), &refresh).unwrap();
        assert!(wrote);
        assert_eq!(stored.written_at_ms, NOW_MS + 5_000);
        assert!(stored
            .seen_sessions
            .iter()
            .any(|s| s.session == "session-a" && s.at_ms == refresh_at));
        assert_eq!(stored.five_hour.as_ref().map(|w| w.pct), Some(0.70));
    }

    #[test]
    fn seen_sessions_expire_at_max_age() {
        let dir = tempfile::tempdir().unwrap();
        let old_at = NOW_MS - MAX_AGE_MS;
        let mut old = snap("acct", old_at, Some((0.40, NOW_S)), None);
        old.seen_sessions = vec![entry("expired", old_at), entry("fresh-then", old_at)];
        assert!(merge_snapshot(dir.path(), &old).unwrap().1);
        assert_eq!(ids_of(dir.path(), "acct").len(), 2);

        let mut now = snap("acct", NOW_MS, Some((0.40, NOW_S)), None);
        now.seen_sessions = vec![entry("fresh-then", NOW_MS - 1)];
        let (stored, wrote) = merge_snapshot(dir.path(), &now).unwrap();
        assert!(wrote);
        assert!(stored.seen_sessions.iter().all(|s| s.session != "expired"));
        assert!(stored
            .seen_sessions
            .iter()
            .any(|s| s.session == "fresh-then" && s.at_ms == NOW_MS - 1));
    }

    #[test]
    fn seen_sessions_cap_at_32_dropping_oldest() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..33 {
            let mut s = snap("acct", NOW_MS + i, Some((0.20, NOW_S)), None);
            s.seen_sessions = vec![entry(&format!("s{i:02}"), NOW_MS + i)];
            assert!(merge_snapshot(dir.path(), &s).unwrap().1);
        }
        let on_disk = read_own(dir.path(), "acct").unwrap();
        assert_eq!(on_disk.seen_sessions.len(), 32);
        assert!(on_disk.seen_sessions.iter().all(|s| s.session != "s00"));
        assert!(on_disk.seen_sessions.iter().any(|s| s.session == "s01"));
        assert!(on_disk.seen_sessions.iter().any(|s| s.session == "s32"));
        assert_eq!(on_disk.written_at_ms, NOW_MS);
    }

    #[test]
    fn parse_skips_bad_seen_sessions() {
        let mut s = snap("acct", NOW_MS, Some((0.20, NOW_S)), None);
        s.seen_sessions = vec![entry("good_id", NOW_MS)];
        let mut v = s.to_json();
        v["seen_sessions"] = json!([
            {"id": "good_id", "at_ms": NOW_MS},
            {"id": "", "at_ms": NOW_MS},
            {"id": "has space", "at_ms": NOW_MS},
            {"id": "x".repeat(65), "at_ms": NOW_MS},
            {"id": "no-stamp"},
            {"id": "bad-stamp", "at_ms": "soon"},
            {"at_ms": NOW_MS},
            {"id": "also-good", "at_ms": NOW_MS - 5}
        ]);
        let parsed = Snapshot::from_json(&v).unwrap();
        assert_eq!(
            parsed.seen_sessions,
            vec![entry("good_id", NOW_MS), entry("also-good", NOW_MS - 5)]
        );

        v.as_object_mut().unwrap().remove("seen_sessions");
        assert!(Snapshot::from_json(&v).unwrap().seen_sessions.is_empty());
        v["seen_sessions"] = json!({});
        assert!(Snapshot::from_json(&v).unwrap().seen_sessions.is_empty());
        v["seen_sessions"] = json!(null);
        assert!(Snapshot::from_json(&v).unwrap().seen_sessions.is_empty());
    }

    #[test]
    fn seen_file_stays_within_max_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = snap("acct", NOW_MS, Some((0.20, NOW_S)), Some((0.10, NOW_S)));
        s.email = Some(format!("{}@example.com", "e".repeat(60)));
        s.seen_sessions = (0..32)
            .map(|i| entry(&format!("{i:064}"), NOW_MS - i))
            .collect();
        let (stored, wrote) = merge_snapshot(dir.path(), &s).unwrap();
        assert!(wrote);
        let path = dir.path().join("acct.json");
        let len = std::fs::metadata(&path).unwrap().len();
        assert!(len <= MAX_BYTES);
        assert!(serde_json::to_vec(&stored.to_json()).unwrap().len() as u64 <= MAX_BYTES);
        assert!(read_own(dir.path(), "acct").unwrap().seen_sessions.len() <= 32);
        assert!(!stored.seen_sessions.is_empty());
    }

    #[test]
    fn floor_in_window_lifts_only_inside_the_same_window() {
        let w = |pct, resets_at| Window {
            pct,
            resets_at,
            seen: None,
        };
        assert_eq!(floor_in_window(0.27, 1000, Some(&w(0.28, 1000))), 0.28);
        assert_eq!(floor_in_window(0.30, 1000, Some(&w(0.28, 1000))), 0.30);
        // 599 s apart is the same window, 600 s is not
        assert_eq!(floor_in_window(0.27, 1000, Some(&w(0.28, 1599))), 0.28);
        assert_eq!(floor_in_window(0.03, 1000, Some(&w(1.0, 1600))), 0.03);
        assert_eq!(floor_in_window(0.03, 1000, None), 0.03);
    }

    #[test]
    fn org_id_refusal_registers_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut known = snap("acct", NOW_MS, Some((0.40, NOW_S)), None);
        known.org_id = Some("org-uuid".to_string());
        known.seen_sessions = vec![entry("resident", NOW_MS)];
        assert!(merge_snapshot(dir.path(), &known).unwrap().1);

        let mut bare = snap("acct", NOW_MS + 1_000, Some((0.90, NOW_S)), None);
        bare.org_id = None;
        bare.seen_sessions = vec![entry("intruder", NOW_MS + 1_000)];
        let (stored, wrote) = merge_snapshot(dir.path(), &bare).unwrap();
        assert!(!wrote);
        assert_eq!(stored.written_at_ms, NOW_MS);
        assert_eq!(stored.five_hour.as_ref().map(|w| w.pct), Some(0.40));
        assert_eq!(stored.seen_sessions, vec![entry("resident", NOW_MS)]);
        assert_eq!(
            read_own(dir.path(), "acct").unwrap().seen_sessions,
            vec![entry("resident", NOW_MS)]
        );
    }
}
