//! `summary.json` and `codeforge usage push` (G36 plan, phase 3).
//!
//! The summary is the only thing that leaves the machine. Its schema is exact — every key at
//! every depth is listed below — and every string value is constrained (aliases, host hash,
//! model id grammar, dates, enums), so a path, an email or a prompt cannot ride along. Push
//! validates, then uploads exactly the validated bytes under a fixed name.

use super::{
    alias::{valid_alias, valid_email, valid_org},
    collect::Row,
    price,
    quota::Snapshot,
};
use anyhow::{bail, Context as _, Result};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// (day, source, account, model, speed)
type DayKey = (String, String, String, String, String);

pub const SCHEMA: &str = "codeforge.usage-summary/1";
pub const FILE: &str = "summary.json";
pub const UPLOAD_NAME: &str = "usage-summary.json";

// ---- the contract (`codeforge.usage-summary/1`): every rule `validate` applies, as data. The
// forge-stats pane parses the same file; its copy (`USAGE_CONTRACT` in
// plugins/forge-stats/hooks/model.ts) must equal `contract()` — a test compares the two. ----
const MAX_ACCOUNTS: usize = 64;
const MAX_DAYS_ROWS: usize = 10_000;
const TOP_KEYS: [&str; 6] = [
    "schema",
    "generated_at_ms",
    "host",
    "prices_as_of",
    "accounts",
    "days",
];
/// Present only when a local quota snapshot was dropped: reason -> count. The key is optional so
/// an unchanged summary keeps the old exact shape; reasons are a closed set, never an alias.
const DROPPED_KEY: &str = "dropped_accounts";
/// Present only when a Codex rollout has token totals in the window: one entry per rollout,
/// sorted by `rollout_id`. Absent (not empty) when there is none, so an unchanged summary keeps
/// the old exact shape.
const CODEX_KEY: &str = "codex_sessions";
const CODEX_SESSION_KEYS: [&str; 7] = [
    "rollout_id",
    "account",
    "input",
    "output",
    "cache_read",
    "cache_write",
    "reasoning",
];
const DROP_REASONS: [&str; 3] = [
    "written_at_ms_out_of_range",
    "resets_at_out_of_range",
    "pct_out_of_range",
];
const ACCOUNT_KEYS: [&str; 4] = ["alias", "written_at_ms", "five_hour", "seven_day"];
/// Optional account keys: absent = unknown, so a summary from before `org`/`email` still validates.
/// `name` = the display name ([`super::names`]), present when the account has one.
/// `auth_state` = the login state at the reading ([`super::quota::AuthState`]), present only when
/// the writer knows it (grok/kimi/agy rows); claude/codex/trinity rows omit it — never guessed.
const ACCOUNT_OPTIONAL: [&str; 5] = ["org", "email", "name", "auth_state", "org_id"];
/// The closed set of `auth_state` values, as written.
const AUTH_STATES: [&str; 4] = super::quota::AUTH_STATES;
const WINDOW_KEYS: [&str; 1] = ["pct"];
/// Optional window keys: `resets_at` = the real reset time (omitted when unknown — the upstream
/// "never resets" sentinel is not emitted, B88); `seen_at_ms` = when the rate-limit data was captured.
const WINDOW_OPTIONAL: [&str; 2] = ["resets_at", "seen_at_ms"];
/// A capture time may be this far ahead of the summary's own `generated_at_ms` (clock skew).
pub const SEEN_SKEW_MS: u64 = 10 * 60 * 1000;
const COUNT_KEYS: [&str; 6] = [
    "input",
    "output",
    "cache_write_5m",
    "cache_write_1h",
    "cache_read",
    "requests",
];
const DAY_KEYS: [&str; 12] = [
    "day",
    "source",
    "account",
    "model",
    "speed",
    "input",
    "output",
    "cache_write_5m",
    "cache_write_1h",
    "cache_read",
    "requests",
    "cost_usd",
];
const SOURCES: [&str; 2] = ["claude", "codex"];
const SPEEDS: [&str; 2] = ["standard", "fast"];
pub const PCT_MAX: f64 = 1.5;
/// Every integer (counts, times, `resets_at`) is within 0..=2^53-1, exact in a JS number.
pub const UINT_MAX: u64 = (1 << 53) - 1;
/// The grammars `valid_alias`, `model_id` and `is_host` implement, as regexes for the pane.
#[cfg(test)]
const ALIAS_RE: &str = "^[a-z0-9-]{1,24}$";
#[cfg(test)]
const ROLLOUT_RE: &str = "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$";
#[cfg(test)]
const MODEL_RE: &str = "^[A-Za-z0-9._-]{1,64}$";
#[cfg(test)]
const ORG_RE: &str = "^[^@\\p{Cc}]{1,40}$";
/// `valid_email`: 3..=254 chars, one `@` with text on both sides, no whitespace or control char.
#[cfg(test)]
const EMAIL_RE: &str = "^(?=.{3,254}$)[^@\\s\\p{Cc}\\uFEFF]+@[^@\\s\\p{Cc}\\uFEFF]+$";
#[cfg(test)]
const HOST_RE: &str = "^host-[0-9a-f]{8}$";
/// `valid_org_prefix`: the summary's `org_id` column (B94) — the first group of an org uuid.
#[cfg(test)]
const ORG_ID_RE: &str = "^[0-9a-f]{8}$";

/// The summary's `org_id` column: the first 8 chars of an org uuid, kept only when they are
/// lowercase hex (a uuid's first group) — an org uuid is external OAuth data, and a pin lane
/// writes no org_id at all (PM 01M76F3F), so unknown stays absent, never "" or a literal.
fn org_prefix(id: Option<&String>) -> Option<String> {
    let head = id
        .map(|i| i.chars().take(8).collect::<String>())
        .unwrap_or_default();
    valid_org_prefix(&head).then_some(head)
}

fn valid_org_prefix(s: &str) -> bool {
    s.len() == 8
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The contract as data, compared against the pane's copy.
#[cfg(test)]
pub fn contract() -> Value {
    json!({
        "schema": SCHEMA,
        "top": TOP_KEYS, "top_optional": [DROPPED_KEY, CODEX_KEY], "codex_session": CODEX_SESSION_KEYS, "rollout": ROLLOUT_RE, "max_codex_sessions": super::collect::MAX_CODEX_SESSIONS, "drop_reasons": DROP_REASONS, "account": ACCOUNT_KEYS, "account_optional": ACCOUNT_OPTIONAL, "auth_state": AUTH_STATES, "org": ORG_RE, "email": EMAIL_RE, "org_id": ORG_ID_RE, "name_max_cells": super::names::NAME_MAX, "window": WINDOW_KEYS, "window_optional": WINDOW_OPTIONAL, "day": DAY_KEYS,
        "counts": COUNT_KEYS, "sources": SOURCES, "speeds": SPEEDS, "pct_max": PCT_MAX,
        "alias": ALIAS_RE, "model": MODEL_RE, "host": HOST_RE, "uint_max": UINT_MAX,
        "max_accounts": MAX_ACCOUNTS, "max_days": MAX_DAYS_ROWS,
        "reset_sentinel_s": super::quota::RESET_SENTINEL_S,
    })
}

/// `<live_base>/codeforge/usage`.
pub fn summary_dir(live_base: &Path) -> PathBuf {
    live_base.join(crate::pet::view::DIR).join("usage")
}

/// Summary reader inputs. Unlike the writer, readers probe existence, not mount type.
#[derive(Default)]
pub struct SummaryEnv {
    pub override_dir: Option<PathBuf>,
    pub xdg_runtime_dir: Option<PathBuf>,
    pub uid: Option<u32>,
    pub home: Option<PathBuf>,
}

impl SummaryEnv {
    pub fn from_process_env() -> Self {
        Self {
            override_dir: std::env::var_os("AUTOPILOT_LIVE_DIR").map(PathBuf::from),
            xdg_runtime_dir: std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
            uid: summary_uid(),
            home: std::env::var_os("HOME").map(PathBuf::from),
        }
    }
}

#[cfg(unix)]
fn summary_uid() -> Option<u32> {
    // SAFETY: getuid has no preconditions and never fails.
    Some(unsafe { libc::getuid() })
}

#[cfg(not(unix))]
fn summary_uid() -> Option<u32> {
    None
}

/// Fixed B100 order; the injected existence probe keeps tests off host paths and env.
/// Returns the first existing summary and every existing copy, including the chosen one.
pub fn resolve_summary_with(
    env: &SummaryEnv,
    exists: impl Fn(&Path) -> bool,
) -> (Option<PathBuf>, Vec<PathBuf>) {
    let mut bases = Vec::new();
    if let Some(p) = env
        .override_dir
        .as_ref()
        .filter(|p| !p.as_os_str().is_empty())
    {
        bases.push(p.clone());
    }
    if let Some(p) = env
        .xdg_runtime_dir
        .as_ref()
        .filter(|p| !p.as_os_str().is_empty())
    {
        bases.push(p.join("autopilot"));
    }
    if let Some(uid) = env.uid {
        bases.push(PathBuf::from(format!("/run/user/{uid}/autopilot")));
        bases.push(PathBuf::from(format!("/dev/shm/autopilot-{uid}")));
        bases.push(PathBuf::from(format!("/tmp/autopilot-{uid}")));
    }
    if let Some(home) = &env.home {
        bases.push(home.join(".autopilot"));
    }
    let mut candidates = Vec::new();
    for base in bases {
        let base: PathBuf = base.components().collect();
        let path = summary_dir(&base).join(FILE);
        if !candidates.contains(&path) {
            candidates.push(path);
        }
    }
    let existing: Vec<_> = candidates.into_iter().filter(|p| exists(p)).collect();
    (existing.first().cloned(), existing)
}

const SUMMARY_DIVERGENCE_WARNING: &str = "codeforge usage: warning: multiple summary.json copies";
static SUMMARY_WARNED: AtomicBool = AtomicBool::new(false);

fn summary_path(env: &SummaryEnv) -> Result<PathBuf> {
    let (chosen, copies) = resolve_summary_with(env, Path::exists);
    warn_summary_copies(&copies, &SUMMARY_WARNED, &mut std::io::stderr());
    chosen.context("讀不到 summary.json（NotFound）")
}

fn warn_summary_copies(copies: &[PathBuf], warned: &AtomicBool, out: &mut impl std::io::Write) {
    if copies.len() >= 2 && !warned.swap(true, Ordering::SeqCst) {
        let paths: Vec<_> = copies.iter().map(|p| p.display().to_string()).collect();
        // JSON quoting keeps even a path containing a newline on one diagnostic line.
        let paths = serde_json::to_string(&paths).unwrap_or_default();
        let _ = writeln!(out, "{SUMMARY_DIVERGENCE_WARNING}: {paths}");
    }
}

/// `host-` + sha8(hostname): never the hostname itself.
pub fn host_alias(hostname: &str) -> String {
    let d = Sha256::digest(hostname.as_bytes());
    format!(
        "host-{}",
        d.iter()
            .take(4)
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}

#[cfg(unix)]
pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is valid for its length; gethostname NUL-terminates within it or
    // truncates, and we read up to the first NUL.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if rc != 0 {
        return String::new();
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

#[cfg(not(unix))]
pub fn hostname() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

fn window(w: &Option<super::quota::Window>, now_ms: i64) -> Value {
    match w {
        Some(w) => {
            let mut v = json!({ "pct": w.pct });
            // the real reset time only; the upstream "never resets" sentinel is not emitted (B88)
            if let Some(r) = w.real_resets_at() {
                v["resets_at"] = json!(r);
            }
            // the capture time, when the snapshot carries one the contract accepts
            if let Some(seen) = &w.seen {
                if (0..=now_ms.saturating_add(SEEN_SKEW_MS as i64)).contains(&seen.at_ms) {
                    v["seen_at_ms"] = json!(seen.at_ms);
                }
            }
            v
        }
        None => Value::Null,
    }
}

/// Build the summary from bucket rows (any days; the caller passes the last 7) and the
/// fresh quota snapshots. Projects are summed away.
pub fn build(
    rows: &[Row],
    accounts: &[Snapshot],
    host: &str,
    now_ms: i64,
    names: &super::names::Names,
) -> Value {
    let mut days: BTreeMap<DayKey, (price::Tokens, u64)> = BTreeMap::new();
    for r in rows {
        let e = days
            .entry((
                r.day.clone(),
                r.source.clone(),
                r.account.clone(),
                r.model.clone(),
                r.speed.clone(),
            ))
            .or_default();
        e.0.add(&r.tokens);
        e.1 = e.1.saturating_add(r.requests);
    }
    let days: Vec<Value> = days
        .into_iter()
        .map(|((day, source, account, model, speed), (t, req))| {
            let cost = price::cost(&model, speed == "fast", &t);
            // saturated sums are capped at the contract's integer bound, so the summary validates
            let c = |n: u64| n.min(UINT_MAX);
            // a root with no login is unattributed: null, one line apart from every account
            let account = Some(account).filter(|a| a != super::collect::UNATTRIBUTED);
            json!({
                "day": day, "source": source, "account": account, "model": model, "speed": speed,
                "input": c(t.input), "output": c(t.output), "cache_write_5m": c(t.cache_write_5m),
                "cache_write_1h": c(t.cache_write_1h), "cache_read": c(t.cache_read), "requests": c(req),
                "cost_usd": cost,
            })
        })
        .collect();
    // One snapshot off the contract is dropped and counted, never fatal to the whole summary.
    let mut dropped: BTreeMap<&str, u64> = BTreeMap::new();
    let mut kept: Vec<Value> = Vec::new();
    for s in accounts {
        if let Some(reason) = bad_snapshot(s) {
            *dropped.entry(reason).or_default() += 1;
        } else if kept.len() < MAX_ACCOUNTS {
            let mut a = json!({
                "alias": s.alias, "written_at_ms": s.written_at_ms,
                "five_hour": window(&s.five_hour, now_ms), "seven_day": window(&s.seven_day, now_ms),
            });
            if let Some(org) = &s.org {
                a["org"] = json!(org);
            }
            if let Some(email) = &s.email {
                a["email"] = json!(email);
            }
            // the writer's verdict as one closed-set string; a writer that does not know omits it
            if let Some(state) = s.auth_state {
                a["auth_state"] = json!(state);
            }
            // B94: 8-char org attribution prefix for hangar; a pin/unknown writer omits the key
            if let Some(p) = org_prefix(s.org_id.as_ref()) {
                a["org_id"] = json!(p);
            }
            kept.push(a);
        }
    }
    let who: Vec<super::names::Who> = kept
        .iter()
        .map(|a| super::names::Who {
            key: a["alias"].as_str().unwrap_or_default(),
            org: a["org"].as_str(),
            email: a["email"].as_str(),
        })
        .collect();
    let shown = super::names::assign(&who, names);
    for (a, n) in kept.iter_mut().zip(shown) {
        if let Some(n) = n {
            a["name"] = json!(n);
        }
    }
    let mut out = json!({
        "schema": SCHEMA, "generated_at_ms": now_ms, "host": host,
        "prices_as_of": price::PRICES_AS_OF, "accounts": kept, "days": days,
    });
    if !dropped.is_empty() {
        out[DROPPED_KEY] = json!(dropped);
    }
    out
}

/// Add the optional `codex_sessions` array (nothing when `sessions` is empty). `cache_write` is
/// always null: Codex reports no cache-write count, and a zero would be invented.
pub fn with_codex_sessions(mut v: Value, sessions: &[super::collect::CodexSession]) -> Value {
    if sessions.is_empty() {
        return v;
    }
    let c = |n: u64| n.min(UINT_MAX);
    v[CODEX_KEY] = sessions
        .iter()
        .map(|s| {
            json!({
                "rollout_id": s.rollout_id, "account": s.account, "input": c(s.input),
                "output": c(s.output), "cache_read": c(s.cache_read), "cache_write": null,
                "reasoning": c(s.reasoning),
            })
        })
        .collect();
    v
}

/// Why a snapshot cannot enter the summary (a `DROP_REASONS` entry), or `None`.
fn bad_snapshot(s: &Snapshot) -> Option<&'static str> {
    if !(0..=UINT_MAX as i64).contains(&s.written_at_ms) {
        return Some(DROP_REASONS[0]);
    }
    for w in [&s.five_hour, &s.seven_day].into_iter().flatten() {
        if !(0..=UINT_MAX as i64).contains(&w.resets_at) {
            return Some(DROP_REASONS[1]);
        }
        if !(w.pct.is_finite() && (0.0..=PCT_MAX).contains(&w.pct)) {
            return Some(DROP_REASONS[2]);
        }
    }
    None
}

/// How many snapshots a built summary dropped.
pub fn dropped_count(v: &Value) -> u64 {
    v[DROPPED_KEY]
        .as_object()
        .map_or(0, |m| m.values().filter_map(Value::as_u64).sum())
}

fn obj<'a>(v: &'a Value, keys: &[&str], at: &str) -> Result<&'a Map<String, Value>> {
    obj_with(v, keys, &[], at)
}

/// `obj` plus keys that may be absent.
fn obj_with<'a>(
    v: &'a Value,
    keys: &[&str],
    optional: &[&str],
    at: &str,
) -> Result<&'a Map<String, Value>> {
    let Some(m) = v.as_object() else {
        bail!("{at}: 不是物件");
    };
    // the unexpected key itself is never echoed: it is exactly what must not leave the machine
    let extra = m
        .keys()
        .filter(|k| !keys.contains(&k.as_str()) && !optional.contains(&k.as_str()))
        .count();
    if extra > 0 {
        bail!("{at}: 有 {extra} 個不允許的欄位");
    }
    for k in keys {
        if !m.contains_key(*k) {
            bail!("{at}: 缺少欄位 `{k}`");
        }
    }
    Ok(m)
}

fn uint(v: &Value, at: &str) -> Result<()> {
    if v.as_u64().is_none_or(|n| n > UINT_MAX) {
        bail!("{at}: 不是 0..=2^53-1 的整數");
    }
    Ok(())
}

fn is_day(s: &str) -> bool {
    s.len() == 10 && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

/// A lowercase hyphenated uuid (`ROLLOUT_RE`).
fn is_rollout(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                matches!(b, b'0'..=b'9' | b'a'..=b'f')
            }
        })
}

fn is_host(s: &str) -> bool {
    s.strip_prefix("host-").is_some_and(super::quota::is_hash8)
}

fn win(v: &Value, at: &str, generated_at_ms: u64) -> Result<()> {
    if v.is_null() {
        return Ok(());
    }
    let m = obj_with(v, &WINDOW_KEYS, &WINDOW_OPTIONAL, at)?;
    if let Some(seen) = m.get("seen_at_ms") {
        uint(seen, &format!("{at}.seen_at_ms"))?;
        if seen
            .as_u64()
            .is_some_and(|n| n > generated_at_ms.saturating_add(SEEN_SKEW_MS))
        {
            bail!("{at}.seen_at_ms: 在 generated_at_ms 之後太久");
        }
    }
    let pct = m["pct"]
        .as_f64()
        .filter(|p| p.is_finite() && (0.0..=PCT_MAX).contains(p));
    if let Some(r) = m.get("resets_at") {
        uint(r, &format!("{at}.resets_at"))?;
        if r.as_u64().is_some_and(|n| n > UINT_MAX) {
            bail!("{at}.resets_at: 值不合法");
        }
    }
    if pct.is_none() {
        bail!("{at}: 值不合法");
    }
    Ok(())
}

/// Keys, types and values, recursively. Anything else is refused.
pub fn validate(v: &Value) -> Result<()> {
    // the optional drop record is checked on its own, then the rest must be the exact old shape
    let mut rest = v.clone();
    if let Some(d) = rest.as_object_mut().and_then(|m| m.remove(DROPPED_KEY)) {
        let m = d
            .as_object()
            .context("summary.dropped_accounts: 不是物件")?;
        for (k, n) in m {
            if !DROP_REASONS.contains(&k.as_str()) {
                bail!("summary.dropped_accounts: 有不允許的原因");
            }
            uint(n, "summary.dropped_accounts 的計數")?;
        }
    }
    if let Some(c) = rest.as_object_mut().and_then(|m| m.remove(CODEX_KEY)) {
        let list = c.as_array().context("summary.codex_sessions: 不是陣列")?;
        if list.is_empty() || list.len() > super::collect::MAX_CODEX_SESSIONS {
            bail!("summary.codex_sessions: 筆數不合規格");
        }
        let mut prev: Option<&str> = None;
        for (i, e) in list.iter().enumerate() {
            let at = format!("summary.codex_sessions[{i}]");
            let m = obj(e, &CODEX_SESSION_KEYS, &at)?;
            let id = m["rollout_id"].as_str().filter(|s| is_rollout(s));
            let Some(id) = id else {
                bail!("{at}.rollout_id: 不是 rollout uuid");
            };
            if prev.is_some_and(|p| p >= id) {
                bail!("{at}.rollout_id: 沒有依 id 遞增排序");
            }
            prev = Some(id);
            if !m["account"].as_str().is_some_and(valid_alias) {
                bail!("{at}.account: 不是合法別名");
            }
            for k in ["input", "output", "cache_read", "reasoning"] {
                uint(&m[k], &format!("{at}.{k}"))?;
            }
            if !m["cache_write"].is_null() {
                bail!("{at}.cache_write: 必須是 null（Codex 沒有這個計數）");
            }
        }
    }
    let top = obj(&rest, &TOP_KEYS, "summary")?;
    if top["schema"] != SCHEMA {
        bail!("summary.schema: 不是 {SCHEMA}");
    }
    uint(&top["generated_at_ms"], "summary.generated_at_ms")?;
    if !top["host"].as_str().is_some_and(is_host) {
        bail!("summary.host: 不是 host-<8 hex>");
    }
    if !top["prices_as_of"].as_str().is_some_and(is_day) {
        bail!("summary.prices_as_of: 不是日期");
    }
    let accounts = top["accounts"]
        .as_array()
        .context("summary.accounts: 不是陣列")?;
    if accounts.len() > MAX_ACCOUNTS {
        bail!("summary.accounts: 超過 {MAX_ACCOUNTS} 筆");
    }
    for (i, a) in accounts.iter().enumerate() {
        let at = format!("summary.accounts[{i}]");
        let m = obj_with(a, &ACCOUNT_KEYS, &ACCOUNT_OPTIONAL, &at)?;
        if !m["alias"].as_str().is_some_and(valid_alias) {
            bail!("{at}.alias: 不是合法別名");
        }
        if m.get("org")
            .is_some_and(|o| !o.as_str().is_some_and(valid_org))
        {
            bail!("{at}.org: 不是合法的組織顯示名");
        }
        if m.get("name")
            .is_some_and(|n| !n.as_str().is_some_and(super::names::valid_name))
        {
            bail!("{at}.name: 不是合法的顯示名");
        }
        // the value is never put in the message
        if m.get("email")
            .is_some_and(|e| !e.as_str().is_some_and(valid_email))
        {
            bail!("{at}.email: 不是合法的登入信箱");
        }
        // absent = the writer does not know (legal); present = one of the four strings
        if m.get("auth_state")
            .is_some_and(|s| !s.as_str().is_some_and(|v| AUTH_STATES.contains(&v)))
        {
            bail!("{at}.auth_state: 不是 ok/expired/revoked/unknown 之一");
        }
        // B94: the org attribution prefix; absent when the writer does not know the org
        if m.get("org_id")
            .is_some_and(|o| !o.as_str().is_some_and(valid_org_prefix))
        {
            bail!("{at}.org_id: 不是 8 碼小寫十六進位前綴");
        }
        uint(&m["written_at_ms"], &format!("{at}.written_at_ms"))?;
        let gen = top["generated_at_ms"].as_u64().unwrap_or(0);
        win(&m["five_hour"], &format!("{at}.five_hour"), gen)?;
        win(&m["seven_day"], &format!("{at}.seven_day"), gen)?;
    }
    let days = top["days"].as_array().context("summary.days: 不是陣列")?;
    if days.len() > MAX_DAYS_ROWS {
        bail!("summary.days: 超過 {MAX_DAYS_ROWS} 筆");
    }
    for (i, d) in days.iter().enumerate() {
        let at = format!("summary.days[{i}]");
        let m = obj(d, &DAY_KEYS, &at)?;
        if !m["day"].as_str().is_some_and(is_day) {
            bail!("{at}.day: 不是日期");
        }
        if !m["source"].as_str().is_some_and(|s| SOURCES.contains(&s)) {
            bail!("{at}.source: 不是 claude/codex");
        }
        // null: a Claude root with no login (unattributed, PM 01M7052H79)
        let unattributed = m["account"].is_null() && m["source"] == "claude";
        if !unattributed && !m["account"].as_str().is_some_and(valid_alias) {
            bail!("{at}.account: 不是合法別名，也不是 null（未歸屬）");
        }
        let model_ok = match m["model"].as_str() {
            Some(s) => super::collect::model_id(Some(s)) == s,
            None => false,
        };
        if !model_ok {
            bail!("{at}.model: 不符合 model id 格式");
        }
        if !m["speed"].as_str().is_some_and(|s| SPEEDS.contains(&s)) {
            bail!("{at}.speed: 不是 standard/fast");
        }
        for k in COUNT_KEYS {
            uint(&m[k], &format!("{at}.{k}"))?;
        }
        let c = &m["cost_usd"];
        if !(c.is_null() || c.as_f64().is_some_and(|x| x.is_finite() && x >= 0.0)) {
            bail!("{at}.cost_usd: 不是非負數或 null");
        }
    }
    Ok(())
}

/// Write `summary.json` (0600, dir 0700, tmp + rename). Errors name the file, never its path,
/// and carry no source (a source's text may hold the path).
pub fn write(dir: &Path, v: &Value) -> Result<PathBuf> {
    crate::live::write_live_json(dir, FILE, v)
        .map_err(|_| anyhow::anyhow!("無法寫入 summary.json"))?;
    Ok(dir.join(FILE))
}

/// The summary with every account's `email` and `name` removed (a default name can be the
/// email's local part), or `None` when no account has either. A blob leaves the host, and
/// these stay on it (the local file and screen only).
fn without_email(mut v: Value) -> Option<Vec<u8>> {
    let mut hit = false;
    for a in v["accounts"].as_array_mut()? {
        if let Some(o) = a.as_object_mut() {
            hit |= o.remove("email").is_some();
            hit |= o.remove("name").is_some();
        }
    }
    hit.then(|| serde_json::to_vec(&v).ok()).flatten()
}

/// Read the local `summary.json` back, validate it, and return the bytes `usage push` would
/// upload: every account's `email` and `name` removed, or the original bytes when no account
/// has either. Nothing is written and no process is spawned; the local file keeps the identity.
pub fn export_bytes(env: &SummaryEnv) -> Result<Vec<u8>> {
    validated_bytes(&summary_path(env)?)
}

fn validated_bytes(path: &Path) -> Result<Vec<u8>> {
    let bytes = std::fs::read(path)
        .map_err(|e| anyhow::anyhow!("讀不到 summary.json（{:?}）", e.kind()))?;
    let v: Value = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow::anyhow!("summary.json 不是合法 JSON"))?;
    validate(&v).context("summary.json 未通過檢查，拒絕上傳")?;
    Ok(without_email(v).unwrap_or(bytes))
}

/// Read the summary back (validated, email-free), and upload exactly those bytes (copied to a
/// private 0600 file) as `usage-summary.json`: the local path is never the uploaded name.
/// Returns the blob sha the fleet printed.
pub fn push(env: &SummaryEnv, fleet_bin: &str) -> Result<String> {
    let path = summary_path(env)?;
    let bytes = validated_bytes(&path)?;
    let dir = path.parent().context("讀不到 summary.json（NotFound）")?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".push.")
        .suffix(".json")
        .tempfile_in(dir)
        .map_err(|e| anyhow::anyhow!("無法建立上傳用的暫存檔（{:?}）", e.kind()))?;
    std::io::Write::write_all(&mut tmp, &bytes)
        .map_err(|e| anyhow::anyhow!("無法寫入上傳用的暫存檔（{:?}）", e.kind()))?;
    let out = std::process::Command::new(fleet_bin)
        .arg("upload")
        .arg(tmp.path())
        .args([
            "--name",
            UPLOAD_NAME,
            "--mime",
            "application/json",
            "--summary",
            "codeforge usage summary",
        ])
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => anyhow::anyhow!("找不到 fleet 指令；無法上傳"),
            k => anyhow::anyhow!("無法執行 fleet upload（{k:?}）"),
        })?;
    // fleet's stderr is not echoed (it may name local paths): the exit code says enough
    if !out.status.success() {
        let code = out
            .status
            .code()
            .map_or_else(|| "signal".to_string(), |c| c.to_string());
        bail!("fleet upload 失敗（exit {code}）");
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.split(|c: char| !c.is_ascii_hexdigit())
        .rev()
        .find(|w| w.len() == 64)
        .map(str::to_string)
        .context("fleet upload 沒有印出 sha256")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::quota::{AuthState, Window, RESET_SENTINEL_S};

    fn reader_env(dir: &Path) -> SummaryEnv {
        SummaryEnv {
            override_dir: Some(dir.parent().unwrap().parent().unwrap().to_path_buf()),
            ..Default::default()
        }
    }

    #[test]
    fn summary_warning_lists_all_paths_once_and_is_silent_for_single_or_missing() {
        let warned = AtomicBool::new(false);
        let mut out = Vec::new();
        let copies = [
            PathBuf::from("/fixture/first/summary.json"),
            PathBuf::from("/fixture/second\nline/summary.json"),
        ];
        warn_summary_copies(&[], &warned, &mut out);
        warn_summary_copies(&copies[..1], &warned, &mut out); // cjk-ok: &[PathBuf] 切片，非字串位元組索引
        assert!(out.is_empty());
        warn_summary_copies(&copies, &warned, &mut out);
        warn_summary_copies(&copies, &warned, &mut out);
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.lines().count(), 1);
        assert!(text.contains("warning: multiple summary.json copies"));
        for path in copies {
            assert!(text.contains(&serde_json::to_string(&path.display().to_string()).unwrap()));
        }
    }

    // Map candidate names into a tempdir: no env mutation and no host-path probes.
    fn fixture_path(root: &Path, path: &Path) -> PathBuf {
        root.join(path.strip_prefix("/").unwrap())
    }

    #[test]
    fn summary_resolution_divergence_picks_inferred_before_shm() {
        let tmp = tempfile::tempdir().unwrap();
        let inferred = PathBuf::from("/run/user/1234/autopilot/codeforge/usage/summary.json");
        let shm = PathBuf::from("/dev/shm/autopilot-1234/codeforge/usage/summary.json");
        for path in [&inferred, &shm] {
            let path = fixture_path(tmp.path(), path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "{}").unwrap();
        }
        let env = SummaryEnv {
            uid: Some(1234),
            ..Default::default()
        };
        let (chosen, copies) = resolve_summary_with(&env, |p| fixture_path(tmp.path(), p).exists());
        assert_eq!(chosen, Some(inferred.clone()));
        assert_eq!(copies, vec![inferred, shm]);
    }

    #[test]
    fn summary_resolution_late_single_and_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let home = PathBuf::from("/home/fixture");
        let env = SummaryEnv {
            uid: Some(1234),
            home: Some(home.clone()),
            ..Default::default()
        };
        assert_eq!(
            resolve_summary_with(&env, |p| fixture_path(tmp.path(), p).exists()),
            (None, vec![])
        );
        let late = summary_dir(&home.join(".autopilot")).join(FILE);
        let path = fixture_path(tmp.path(), &late);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "{}").unwrap();
        assert_eq!(
            resolve_summary_with(&env, |p| fixture_path(tmp.path(), p).exists()),
            (Some(late.clone()), vec![late])
        );
    }

    #[test]
    fn summary_resolution_full_order_normalizes_and_deduplicates() {
        let env = SummaryEnv {
            override_dir: Some(PathBuf::from("/run/user/1234/autopilot///")),
            xdg_runtime_dir: Some(PathBuf::from("/run/user/1234/")),
            uid: Some(1234),
            home: Some(PathBuf::from("/home/fixture/")),
        };
        let (chosen, copies) = resolve_summary_with(&env, |_| true);
        let bases = [
            "/run/user/1234/autopilot",
            "/dev/shm/autopilot-1234",
            "/tmp/autopilot-1234",
            "/home/fixture/.autopilot",
        ];
        let expected: Vec<_> = bases
            .iter()
            .map(|b| summary_dir(Path::new(b)).join(FILE))
            .collect();
        assert_eq!(chosen, expected.first().cloned());
        assert_eq!(copies, expected);
        assert_eq!(
            copies.iter().map(|p| p.as_os_str()).collect::<Vec<_>>(),
            expected.iter().map(|p| p.as_os_str()).collect::<Vec<_>>()
        );
        let env = SummaryEnv {
            override_dir: Some("/override".into()),
            xdg_runtime_dir: Some("/custom-xdg".into()),
            uid: Some(1234),
            ..Default::default()
        };
        let (_, copies) = resolve_summary_with(&env, |_| true);
        assert_eq!(
            copies,
            [
                "/override",
                "/custom-xdg/autopilot",
                "/run/user/1234/autopilot",
                "/dev/shm/autopilot-1234",
                "/tmp/autopilot-1234"
            ]
            .map(|b| summary_dir(Path::new(b)).join(FILE))
        );
    }

    fn row(model: &str, speed: &str, project: &str) -> Row {
        Row {
            day: "2026-11-03".into(),
            source: "claude".into(),
            account: "acct-a".into(),
            model: model.into(),
            project: project.into(),
            speed: speed.into(),
            tokens: price::Tokens {
                input: 1_000_000,
                ..Default::default()
            },
            requests: 2,
        }
    }

    fn good() -> Value {
        let snap = Snapshot {
            alias: "acct-a".into(),
            org: None,
            org_id: None,
            email: None,
            root: Some("1a2b3c4d".into()),
            auth_state: None,
            identity_tier: None,
            observed_at_ms: Some(5),
            written_at_ms: 5,
            five_hour: Some(Window {
                pct: 0.3,
                resets_at: 9,
                seen: None,
            }),
            seven_day: None,
            seen_sessions: Vec::new(),
        };
        build(
            &[
                row("claude-opus-5-5", "standard", "MARKERPROJ"),
                row("claude-opus-5-5", "fast", "x"),
                row("gpt-6.1-sol", "standard", "y"),
            ],
            &[snap],
            &host_alias("MARKERHOST.example"),
            7,
            &Default::default(),
        )
    }

    #[test]
    fn seen_at_ms_is_optional_validated_and_carried_from_the_snapshot() {
        use super::super::quota::Seen;
        let seen = |at_ms: i64| {
            Some(Window {
                pct: 0.3,
                resets_at: 9,
                seen: Some(Seen {
                    at_ms,
                    session: "s1".into(),
                }),
            })
        };
        let mk = |at_ms: i64| {
            let snap = Snapshot {
                alias: "acct-a".into(),
                org: None,
                org_id: None,
                email: None,
                root: None,
                auth_state: None,
                identity_tier: None,
                observed_at_ms: Some(5),
                written_at_ms: 5,
                five_hour: seen(at_ms),
                seven_day: None,
                seen_sessions: Vec::new(),
            };
            build(
                &[],
                &[snap],
                &host_alias("h"),
                1_000_000,
                &Default::default(),
            )
        };
        // carried, and valid
        let v = mk(900_000);
        assert_eq!(v["accounts"][0]["five_hour"]["seen_at_ms"], json!(900_000));
        validate(&v).unwrap();
        // a capture time in the future past the skew is not carried (the window stays valid)
        let v = mk(1_000_000 + SEEN_SKEW_MS as i64 + 1);
        assert!(v["accounts"][0]["five_hour"].get("seen_at_ms").is_none());
        validate(&v).unwrap();
        // within the skew is kept
        let v = mk(1_000_000 + SEEN_SKEW_MS as i64);
        validate(&v).unwrap();
        // an older summary without the key stays valid
        validate(&good()).unwrap();
        assert!(good()["accounts"][0]["five_hour"]
            .get("seen_at_ms")
            .is_none());
        // validate refuses a bad one
        for bad in [
            json!(-1),
            json!(1.5),
            json!("x"),
            json!(null),
            json!(1_000_000 + SEEN_SKEW_MS + 1),
            json!(UINT_MAX + 1),
        ] {
            let mut v = mk(900_000);
            v["accounts"][0]["five_hour"]["seen_at_ms"] = bad.clone();
            assert!(validate(&v).is_err(), "{bad} passed");
        }
    }

    #[test]
    fn email_is_an_optional_account_key_that_validates() {
        let with = |email: Option<&str>| {
            let mut v = good();
            match email {
                Some(e) => v["accounts"][0]["email"] = json!(e),
                None => assert!(v["accounts"][0].get("email").is_none()),
            }
            v
        };
        // absent: the summary from before the key (and one with no known email) validates
        validate(&with(None)).unwrap();
        validate(&with(Some("me@example.com"))).unwrap();
        for bad in [
            "no-at",
            "a@@b",
            "a b@example.com",
            "@b",
            "a@",
            "",
            &"a".repeat(255),
        ] {
            let e = validate(&with(Some(bad))).unwrap_err().to_string();
            assert!(e.contains("email"), "{bad:?}: {e}");
            assert!(
                bad.is_empty() || !e.contains(bad),
                "the value is never echoed"
            );
        }
        let mut v = good();
        v["accounts"][0]["email"] = json!(5);
        assert!(validate(&v).is_err());
        // build carries a snapshot's email, and only that
        let snap = Snapshot {
            alias: "acct-a".into(),
            org: None,
            org_id: None,
            email: Some("me@example.com".into()),
            root: None,
            auth_state: None,
            identity_tier: None,
            observed_at_ms: None,
            written_at_ms: 5,
            five_hour: None,
            seven_day: None,
            seen_sessions: Vec::new(),
        };
        let v = build(
            &[],
            std::slice::from_ref(&snap),
            &host_alias("h"),
            7,
            &Default::default(),
        );
        validate(&v).unwrap();
        assert_eq!(v["accounts"][0]["email"], "me@example.com");
        // and its display name: the default, or the operator's; never for a bare acct- hash
        assert_eq!(v["accounts"][0]["name"], "me");
        let set = super::super::names::Names([("acct-a".to_string(), "公司".to_string())].into());
        let v = build(&[], std::slice::from_ref(&snap), &host_alias("h"), 7, &set);
        validate(&v).unwrap();
        assert_eq!(v["accounts"][0]["name"], "公司");
        // an email local part that looks like a key is no name, and the summary still validates
        let keyish = Snapshot {
            email: Some("acct-ops@example.com".into()),
            ..snap.clone()
        };
        let v = build(&[], &[keyish], &host_alias("h"), 7, &Default::default());
        validate(&v).unwrap();
        assert!(v["accounts"][0].get("name").is_none(), "{v}");
        let bare = Snapshot {
            email: None,
            ..snap
        };
        let v = build(&[], &[bare], &host_alias("h"), 7, &Default::default());
        validate(&v).unwrap();
        assert!(v["accounts"][0].get("name").is_none(), "{v}");
        let mut bad = v.clone();
        bad["accounts"][0]["name"] = json!("acct-a");
        assert!(validate(&bad).is_err());
    }

    #[test]
    fn auth_state_is_an_optional_account_key_with_a_closed_set() {
        // absent: legal — a summary from before the key, and a row whose writer does not know
        let v = good();
        assert!(v["accounts"][0].get("auth_state").is_none());
        validate(&v).unwrap();
        // the four values are legal
        for s in ["ok", "expired", "revoked", "unknown"] {
            let mut v = good();
            v["accounts"][0]["auth_state"] = json!(s);
            validate(&v).unwrap();
        }
        // anything else is refused, and the value is never echoed
        for bad in [
            "OK",
            " expired",
            "revokedx",
            "bogus",
            "",
            "me@example.com",
            &"x".repeat(64),
        ] {
            let mut v = good();
            v["accounts"][0]["auth_state"] = json!(bad);
            let e = validate(&v).unwrap_err().to_string();
            assert!(e.contains("auth_state"), "{bad:?}: {e}");
            assert!(
                bad.is_empty() || !e.contains(bad),
                "the value is never echoed"
            );
        }
        for bad in [
            json!(5),
            json!(null),
            json!(true),
            json!(["ok"]),
            json!({"ok": 1}),
        ] {
            let mut v = good();
            v["accounts"][0]["auth_state"] = bad;
            assert!(validate(&v).is_err(), "off-set value passed");
        }
    }

    #[test]
    fn build_writes_the_auth_state_and_omits_it_for_a_writer_that_does_not_know() {
        // a row whose writer knows the state: the string is written, and the summary validates
        let snap = Snapshot {
            alias: "grok-1a2b3c4d".into(),
            org: None,
            org_id: None,
            email: None,
            root: None,
            written_at_ms: 5,
            identity_tier: None,
            observed_at_ms: Some(5),
            five_hour: None,
            seven_day: Some(Window {
                pct: 0.3,
                resets_at: 9,
                seen: None,
            }),
            auth_state: Some(AuthState::Expired),
            seen_sessions: Vec::new(),
        };
        let v = build(
            &[],
            std::slice::from_ref(&snap),
            &host_alias("h"),
            7,
            &Default::default(),
        );
        validate(&v).unwrap();
        assert_eq!(v["accounts"][0]["auth_state"], "expired");
        // a row whose writer does not know (claude/codex/trinity): the key is absent
        let snap = Snapshot {
            alias: "acct-a".into(),
            auth_state: None,
            ..snap
        };
        let v = build(
            &[],
            std::slice::from_ref(&snap),
            &host_alias("h"),
            7,
            &Default::default(),
        );
        validate(&v).unwrap();
        assert!(v["accounts"][0].get("auth_state").is_none());
    }

    #[test]
    fn the_org_id_column_carries_an_8_char_prefix_and_unknown_stays_absent() {
        // B94 (hangar 01M8H0K7): a known org row proves quota attribution with the uuid's
        // first 8 chars; a pin/unknown writer omits the key entirely (never "" or "unknown").
        let snap = Snapshot {
            alias: "acct-a".into(),
            org: Some("acme".into()),
            org_id: Some("79948ce1-b8d0-4a2e-9a1f-0123456789ab".into()),
            email: None,
            root: None,
            identity_tier: None,
            observed_at_ms: Some(5),
            written_at_ms: 5,
            five_hour: Some(Window {
                pct: 0.62,
                resets_at: 9,
                seen: None,
            }),
            seven_day: None,
            auth_state: None,
            seen_sessions: Vec::new(),
        };
        let v = build(
            &[],
            std::slice::from_ref(&snap),
            &host_alias("h"),
            7,
            &Default::default(),
        );
        validate(&v).unwrap();
        assert_eq!(v["accounts"][0]["org_id"], "79948ce1");
        // a pin lane (org unknown by design) and a blank id: the key is absent, the row valid
        for id in [
            None,
            Some(String::new()),
            Some("short".into()),
            Some("ZZ123456".into()),
        ] {
            let snap = Snapshot {
                org_id: id,
                ..snap.clone()
            };
            let v = build(
                &[],
                std::slice::from_ref(&snap),
                &host_alias("h"),
                7,
                &Default::default(),
            );
            validate(&v).unwrap();
            assert!(
                v["accounts"][0].get("org_id").is_none(),
                "{:?}",
                snap.org_id
            );
        }
    }

    #[test]
    fn a_forged_org_id_column_is_refused() {
        // the pane validates by the same grammar: a full uuid or a non-hex prefix never ships
        let mut v = build(
            &[],
            std::slice::from_ref(&Snapshot {
                alias: "acct-a".into(),
                org: None,
                org_id: Some("79948ce1b8d04a2e9a1f0123456789ab".into()),
                email: None,
                root: None,
                written_at_ms: 5,
                identity_tier: None,
                observed_at_ms: None,
                five_hour: None,
                seven_day: None,
                auth_state: None,
                seen_sessions: Vec::new(),
            }),
            &host_alias("h"),
            7,
            &Default::default(),
        );
        v["accounts"][0]["org_id"] = serde_json::json!("79948ce1b8d04a2e9a1f0123456789ab");
        assert!(validate(&v).is_err());
        v["accounts"][0]["org_id"] = serde_json::json!("79948CE1");
        assert!(validate(&v).is_err());
    }

    #[test]
    fn a_snapshot_with_no_windows_is_a_valid_auth_state_only_row() {
        // a denial with no cache leaves a row carrying only the state (B76): both windows
        // null, the summary still builds and validates
        for (state, s) in [
            (AuthState::Expired, "expired"),
            (AuthState::Revoked, "revoked"),
        ] {
            let snap = Snapshot {
                alias: "grok-1a2b3c4d".into(),
                org: None,
                org_id: None,
                email: None,
                root: None,
                auth_state: Some(state),
                identity_tier: None,
                observed_at_ms: None,
                written_at_ms: 5,
                five_hour: None,
                seven_day: None,
                seen_sessions: Vec::new(),
            };
            let v = build(
                &[],
                std::slice::from_ref(&snap),
                &host_alias("h"),
                7,
                &Default::default(),
            );
            validate(&v).unwrap();
            let a = &v["accounts"][0];
            assert_eq!(a["auth_state"], s);
            assert!(a["five_hour"].is_null());
            assert!(a["seven_day"].is_null());
        }
    }

    #[test]
    fn built_summary_is_exact_and_carries_no_project_root_or_hostname() {
        let v = good();
        validate(&v).unwrap();
        let text = v.to_string();
        for m in ["MARKERPROJ", "MARKERHOST", "1a2b3c4d", "project", "root"] {
            assert!(!text.contains(m), "{m} in summary");
        }
        let days = v["days"].as_array().unwrap();
        assert_eq!(
            days.len(),
            3,
            "projects are summed away, speed and model kept apart"
        );
        let cost = |model: &str, speed: &str| {
            days.iter()
                .find(|d| d["model"] == model && d["speed"] == speed)
                .unwrap()["cost_usd"]
                .clone()
        };
        assert_eq!(cost("claude-opus-5-5", "standard"), json!(4.0));
        assert_eq!(cost("claude-opus-5-5", "fast"), json!(8.0));
        assert_eq!(cost("gpt-6.1-sol", "standard"), Value::Null);
    }

    #[test]
    fn validate_refuses_extra_keys_and_bad_values_at_every_depth() {
        let mut cases: Vec<(&str, Value)> = Vec::new();
        let mut v = good();
        v["extra"] = json!(1);
        cases.push(("top-level key", v));
        let mut v = good();
        v["accounts"][0]["login"] = json!("x");
        cases.push(("key in accounts", v));
        let mut v = good();
        v["days"][0]["project"] = json!("repo");
        cases.push(("key in days", v));
        let mut v = good();
        v["days"][0]["model"] = json!("/home/me/secret");
        cases.push(("path in model", v));
        let mut v = good();
        v["days"][0]["model"] = json!("me@example.com");
        cases.push(("email in model", v));
        let mut v = good();
        v["accounts"][0]["alias"] = json!("me@example.com");
        cases.push(("email in alias", v));
        let mut v = good();
        v["days"][0]["account"] = json!("/home/me");
        cases.push(("path in account", v));
        let mut v = good();
        v["host"] = json!("my-laptop");
        cases.push(("hostname", v));
        let mut v = good();
        v["days"][0]["input"] = json!(-1);
        cases.push(("negative count", v));
        let mut v = good();
        v["days"][0]["speed"] = json!("turbo");
        cases.push(("speed enum", v));
        let mut v = good();
        v["accounts"][0]["five_hour"]["note"] = json!("x");
        cases.push(("key in a window", v));
        let mut v = good();
        v["days"][0]["input"] = json!(UINT_MAX + 1);
        cases.push(("count past 2^53-1", v));
        let mut v = good();
        v["accounts"][0]["five_hour"]["resets_at"] = json!(UINT_MAX + 1);
        cases.push(("resets_at past 2^53-1", v));
        let mut v = good();
        v["accounts"][0]["five_hour"]["resets_at"] = json!(-1);
        cases.push(("negative resets_at", v));
        for (what, v) in cases {
            assert!(validate(&v).is_err(), "{what} passed");
        }
    }

    #[cfg(unix)]
    #[test]
    fn push_uploads_the_validated_bytes_under_a_fixed_name() {
        use std::os::unix::fs::PermissionsExt;
        let base = tempfile::tempdir().unwrap();
        let dir = summary_dir(&base.path().join("MARKERDIR"));
        let path = write(&dir, &good()).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // a fake fleet: records its argv and the uploaded bytes, prints a sha
        let fake = base.path().join("fleet");
        let log = base.path().join("argv");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{log}'\ncp \"$2\" '{log}.bytes'\necho \"uploaded usage-summary.json; fetch: fleet fetch {}\"\n",
                "ab".repeat(32),
                log = log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).unwrap();
        let sha = push(&reader_env(&dir), fake.to_str().unwrap()).unwrap();
        assert_eq!(sha, "ab".repeat(32));
        let argv = std::fs::read_to_string(&log).unwrap();
        assert!(argv.contains("--name\nusage-summary.json\n"), "{argv}");
        assert_eq!(
            std::fs::read(log.with_extension("bytes")).unwrap(),
            std::fs::read(&path).unwrap()
        );
        // an account email never goes into the blob; the rest is uploaded unchanged
        let mut with_email = good();
        with_email["accounts"][0]["email"] = json!("someone@example.com");
        with_email["accounts"][0]["name"] = json!("someone");
        validate(&with_email).unwrap();
        crate::live::write_live_json(&dir, FILE, &with_email).unwrap();
        push(&reader_env(&dir), fake.to_str().unwrap()).unwrap();
        let sent: Value =
            serde_json::from_slice(&std::fs::read(log.with_extension("bytes")).unwrap()).unwrap();
        assert!(sent["accounts"][0].get("email").is_none(), "{sent}");
        assert!(sent["accounts"][0].get("name").is_none(), "{sent}");
        let mut expect = with_email.clone();
        let o = expect["accounts"][0].as_object_mut().unwrap();
        o.remove("email");
        o.remove("name");
        assert_eq!(sent, expect);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("someone@example.com"));
        // an invalid summary on disk is refused before fleet runs
        std::fs::remove_file(&log).unwrap();
        let mut bad = good();
        bad["days"][0]["model"] = json!("/home/me");
        crate::live::write_live_json(&dir, FILE, &bad).unwrap();
        assert!(push(&reader_env(&dir), fake.to_str().unwrap()).is_err());
        assert!(!log.exists(), "fleet ran on an invalid summary");
        // no fleet binary: a clear error
        let err = push(
            &reader_env(&base.path().join("nope").join("..")),
            "/nonexistent/fleet",
        )
        .unwrap_err()
        .to_string();
        assert!(!err.is_empty());
    }

    #[test]
    fn export_bytes_strips_email_and_name_and_validates() {
        let base = tempfile::tempdir().unwrap();
        let dir = summary_dir(&base.path().join("MARKERDIR"));
        let mut v = good();
        v["accounts"][0]["email"] = json!("a@example.com");
        v["accounts"][0]["name"] = json!("alpha");
        validate(&v).unwrap();
        write(&dir, &v).unwrap();
        let out = export_bytes(&reader_env(&dir)).unwrap();
        let out: Value = serde_json::from_slice(&out).unwrap();
        validate(&out).unwrap();
        assert!(out["accounts"][0].get("email").is_none(), "{out}");
        assert!(out["accounts"][0].get("name").is_none(), "{out}");
        // every other key unchanged
        let mut expect = v.clone();
        let o = expect["accounts"][0].as_object_mut().unwrap();
        o.remove("email");
        o.remove("name");
        assert_eq!(out, expect);
        // the local file keeps the identity
        let local: Value = serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(local["accounts"][0]["email"], "a@example.com");
        assert_eq!(local["accounts"][0]["name"], "alpha");
    }

    #[test]
    fn export_bytes_refuses_an_invalid_summary() {
        let base = tempfile::tempdir().unwrap();
        let dir = summary_dir(&base.path().join("MARKERDIR"));
        let mut v = good();
        v["days"][0]["model"] = json!("/home/me");
        write(&dir, &v).unwrap();
        let e = export_bytes(&reader_env(&dir)).unwrap_err().to_string();
        assert!(!e.contains("MARKERDIR") && !e.contains("/home/me"), "{e}");
        // no summary yet: an error, no output
        let empty = summary_dir(&base.path().join("MARKEREMPTY"));
        std::fs::create_dir_all(&empty).unwrap();
        assert!(export_bytes(&reader_env(&empty)).is_err());
    }

    #[test]
    fn export_bytes_without_identity_is_byte_identical() {
        let base = tempfile::tempdir().unwrap();
        let dir = summary_dir(&base.path().join("MARKERDIR"));
        let path = write(&dir, &good()).unwrap();
        let on_disk = std::fs::read(&path).unwrap();
        assert_eq!(export_bytes(&reader_env(&dir)).unwrap(), on_disk);
    }

    #[test]
    fn host_alias_is_a_hash() {
        let h = host_alias("box.example");
        assert!(is_host(&h) && !h.contains("box"));
    }

    #[cfg(unix)]
    #[test]
    fn errors_name_files_and_fields_never_local_paths_or_raw_values() {
        use std::os::unix::fs::PermissionsExt;
        let base = tempfile::tempdir().unwrap();
        let dir = summary_dir(&base.path().join("MARKERDIR"));
        let home = dirs::home_dir().unwrap();
        let clean = |e: anyhow::Error| {
            let full = format!("{e:?}");
            for bad in [
                "MARKER",
                "me@example.com",
                home.to_str().unwrap(),
                base.path().to_str().unwrap(),
            ] {
                assert!(!full.contains(bad), "{bad} in error: {full}");
            }
            full
        };
        // no summary yet
        std::fs::create_dir_all(&dir).unwrap();
        clean(push(&reader_env(&dir), "fleet").unwrap_err());
        // an unexpected key is counted, not echoed
        let mut v = good();
        v["accounts"][0]["me@example.com"] = json!(1);
        let full = clean(validate(&v).unwrap_err());
        assert!(full.contains("1 個不允許的欄位"), "{full}");
        // fleet missing, and fleet failing with a path on its stderr
        write(&dir, &good()).unwrap();
        clean(
            push(
                &reader_env(&dir),
                base.path().join("MARKERBIN/fleet").to_str().unwrap(),
            )
            .unwrap_err(),
        );
        let fake = base.path().join("fleet-fail");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\necho 'cannot read {}/MARKERSECRET' >&2\nexit 3\n",
                home.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).unwrap();
        let full = clean(push(&reader_env(&dir), fake.to_str().unwrap()).unwrap_err());
        assert!(full.contains("exit 3"), "{full}");
        // writing where a file stands in for the dir
        let blocked = base.path().join("MARKERFILE");
        std::fs::write(&blocked, b"").unwrap();
        clean(write(&blocked.join("usage"), &good()).unwrap_err());
    }

    fn snap_with(alias: &str, written_at_ms: i64, pct: f64, resets_at: i64) -> Snapshot {
        Snapshot {
            alias: alias.into(),
            org: None,
            org_id: None,
            email: None,
            root: None,
            auth_state: None,
            identity_tier: None,
            observed_at_ms: Some(written_at_ms),
            written_at_ms,
            five_hour: Some(Window {
                pct,
                resets_at,
                seen: None,
            }),
            seven_day: None,
            seen_sessions: Vec::new(),
        }
    }

    #[test]
    fn sentinel_resets_at_is_not_emitted() {
        // upstream's "no real reset" marker must not reach the summary: a window stamped
        // 2100-01-01 reads live forever and poisons downstream merges (hangar 01M8H0N14J)
        let snap = snap_with("acct-a", 5_000, 0.3, RESET_SENTINEL_S);
        let v = build(
            &[],
            &[snap],
            &host_alias("h"),
            1_000_000,
            &Default::default(),
        );
        let five = &v["accounts"][0]["five_hour"];
        assert_eq!(five["pct"].as_f64(), Some(0.3), "pct must survive");
        assert!(
            five.get("resets_at").is_none(),
            "sentinel resets_at must not be emitted"
        );
        validate(&v).unwrap();

        // a window that simply lacks resets_at is not a bad snapshot
        let real = snap_with("acct-b", 5_000, 0.5, 9_000);
        let mut v2 = build(
            &[],
            &[real],
            &host_alias("h"),
            1_000_000,
            &Default::default(),
        );
        v2["accounts"][0]["five_hour"]
            .as_object_mut()
            .unwrap()
            .remove("resets_at");
        validate(&v2).expect("a window without resets_at is not a bad snapshot");
    }

    #[test]
    fn one_bad_snapshot_is_dropped_and_counted_not_fatal() {
        let max = UINT_MAX as i64;
        let snaps = [
            snap_with("acct-a", 5, 0.3, 9),
            snap_with("acct-bad1", 5, 0.3, max + 1),
            snap_with("acct-bad2", max + 1, 0.3, 9),
            snap_with("acct-bad3", -1, 0.3, 9),
            snap_with("acct-bad4", 5, 0.3, -1),
            snap_with("acct-bad5", 5, 9.0, 9),
            snap_with("acct-z", 6, 0.1, 10),
        ];
        let v = build(
            &[row("claude-opus-5-5", "standard", "p")],
            &snaps,
            &host_alias("h"),
            7,
            &Default::default(),
        );
        validate(&v).expect("a bad snapshot must not fail the whole summary");
        let aliases: Vec<&str> = v["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["alias"].as_str().unwrap())
            .collect();
        assert_eq!(aliases, ["acct-a", "acct-z"]);
        assert_eq!(v["days"].as_array().unwrap().len(), 1);
        // not silent: reasons are an enum, counts are numbers, no alias leaks
        assert_eq!(
            v["dropped_accounts"],
            json!({
                "written_at_ms_out_of_range": 2,
                "resets_at_out_of_range": 2,
                "pct_out_of_range": 1,
            })
        );
        assert!(!v.to_string().contains("acct-bad"));
        // nothing dropped: the key is absent, so the shape is the old one
        assert!(good().get("dropped_accounts").is_none());
    }

    #[test]
    fn validate_refuses_a_malformed_dropped_record() {
        let ok = |d: Value| {
            let mut v = good();
            v["dropped_accounts"] = d;
            validate(&v)
        };
        ok(json!({"resets_at_out_of_range": 1})).unwrap();
        assert!(ok(json!({"acct-a": 1})).is_err());
        assert!(ok(json!({"resets_at_out_of_range": -1})).is_err());
        assert!(ok(json!({"resets_at_out_of_range": "x"})).is_err());
        assert!(ok(json!([])).is_err());
    }

    #[test]
    fn the_pane_parses_by_the_same_contract() {
        // plugins/forge-stats/hooks/model.ts carries the contract between two markers as strict JSON
        let ts = include_str!("../../plugins/forge-stats/hooks/model.ts");
        let block = ts
            .split("// contract:begin")
            .nth(1)
            .and_then(|r| r.split("// contract:end").next())
            .expect("contract block in model.ts");
        let json = &block[block.find('{').unwrap()..=block.rfind('}').unwrap()];
        let pane: Value = serde_json::from_str(json).expect("the block is strict JSON");
        assert_eq!(pane, contract());
    }

    #[test]
    fn the_contract_regexes_describe_the_grammar_functions() {
        // no regex crate here: the samples pin each grammar's edges, the pane uses the regexes
        assert_eq!(ALIAS_RE, "^[a-z0-9-]{1,24}$");
        for (s, ok) in [
            ("acct-1a2b3c4d", true),
            ("a", true),
            (&"a".repeat(24)[..], true),
            (&"a".repeat(25)[..], false),
            ("Acct", false),
            ("a_b", false),
            ("", false),
        ] {
            assert_eq!(valid_alias(s), ok, "{s}");
        }
        assert_eq!(MODEL_RE, "^[A-Za-z0-9._-]{1,64}$");
        for (s, ok) in [
            ("claude-opus-5-5", true),
            ("gpt-6.1_x", true),
            (&"a".repeat(64)[..], true),
            (&"a".repeat(65)[..], false),
            ("a/b", false),
            ("a b", false),
        ] {
            assert_eq!(super::super::collect::model_id(Some(s)) == s, ok, "{s}");
        }
        assert_eq!(HOST_RE, "^host-[0-9a-f]{8}$");
        for (s, ok) in [
            ("host-1a2b3c4d", true),
            ("host-1A2B3C4D", false),
            ("host-1a2b3c4", false),
            ("1a2b3c4d", false),
        ] {
            assert_eq!(is_host(s), ok, "{s}");
        }
        assert_eq!(ORG_ID_RE, "^[0-9a-f]{8}$");
        for (s, ok) in [
            ("79948ce1", true),
            ("00000000", true),
            ("79948CE1", false),
            ("79948ce", false),
            ("79948ce1b", false),
            ("", false),
        ] {
            assert_eq!(valid_org_prefix(s), ok, "{s}");
        }
    }
}
