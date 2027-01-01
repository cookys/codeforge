use crate::daemon::strategy::DEFAULT_STRATEGY;
use crate::db;
use crate::pet::live_state::LiveState;
use crate::pet::session::update_last_seen;
use crate::pet::village::VILLAGES;
/// Statusline — exactly one line, never the pet (the pet lives in its own tab; PM 01M7MEY1).
use anyhow::Result;
use owo_colors::OwoColorize;
use std::io::{self, Write};
use std::time::{SystemTime, UNIX_EPOCH};
use unicode_width::UnicodeWidthStr;

pub fn run(ctx: &db::Context) -> Result<()> {
    let (mut data, raw) = read_status_input();
    write_live_context(&raw);
    // why this run wrote no quota file (see `SKIP_*`); `None` = the reading went to the merge
    let quota_skip: Option<&'static str>;
    // a note beside the reading (see `usage::alias::WARN_ALIAS_OVERRIDDEN`); `None` = nothing to say
    let quota_warn: Option<&'static str>;
    // "<dropped>><kept>" for an account filed under an org and a no-org alias (see `quota::collapse_duplicates`)
    let quota_dups: Vec<String>;
    let mut quota_account = "unknown".to_string();
    let view_stdin: StdinReading;
    let view_lane: &str;
    let view_seat: Option<String>;
    let view_registered_pool: Option<String>;
    let view_pool_check: Option<&'static str>;
    let raw_sid = raw["session_id"].as_str().unwrap_or("");
    // The statusline is always one line and never draws the pet: the pet lives in its own tab
    // (operator via PM 01M7MEY1, 2026-11-17). It used to draw a full RPG box unless a fresh
    // forge-stats `layout: band` heartbeat existed for this session (15be75a).
    {
        let (live_base, _source) = crate::live::resolve_live_base();
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        // G36: this account's quota snapshot out, the other accounts' back in.
        // A setup-token lane sets CODEFORGE_ACCOUNT_ALIAS and does not rewrite the login
        // file (PM 01M76F3F). That override is the whole identity: do not read the login.
        // A token lane without the override would be filed under the login file's account,
        // which is another org's (hangar 01M77KXH): such a session is pinned unattributed.
        // A process without a token is the account it actually logged in as: the alias env is
        // ignored (a stale or mis-set one would file this reading under another account) and a
        // differing alias is only reported (`quota.warn`).
        // Only the token env's presence is checked; its value is never read.
        // Decision lives in usage::lane_pin (also used at SessionStart for headless -p).
        let lane = crate::usage::lane_pin::lane_pin_from_env();
        let is_token = lane.is_some();
        let (config_dir, acct) = if let Some(lane) = &lane {
            let acct = lane
                .override_alias
                .as_ref()
                .map(|alias| crate::usage::alias::override_identity(alias));
            (lane.config_dir.clone(), acct)
        } else {
            crate::usage::alias::current_claude_account(&live_base)
        };
        // Session-view lane fields: always written, `null` when there is no value.
        view_seat = std::env::var("FLEET_SEAT").ok().filter(|s| !s.is_empty());
        let check = lane.as_ref().and_then(|l| l.check.clone());
        view_lane = if is_token { "token" } else { "login" };
        view_registered_pool = if is_token {
            check.as_ref().and_then(|c| c.registered_pool.clone())
        } else {
            None
        };
        view_pool_check = if is_token {
            check.as_ref().map(|c| c.check.as_str())
        } else {
            None
        };
        quota_warn = crate::usage::alias::alias_overridden_by_login(
            std::env::var(crate::usage::alias::ACCOUNT_ALIAS_ENV)
                .ok()
                .as_deref(),
            is_token,
            acct.as_ref(),
        );
        let quota_dir = crate::usage::quota::quota_dir(&live_base);
        let root_hash = crate::usage::alias::path_hash8(&config_dir);
        let session = crate::live::sanitize_session_id(raw_sid);
        let stdin_reading = (
            data.five_hour_pct,
            data.five_hour_resets_at,
            data.seven_day_pct,
            data.seven_day_resets_at,
        );
        data.api_ms = raw["cost"]["total_api_duration_ms"]
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v as i64);
        data.session_started_ms = raw["transcript_path"]
            .as_str()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.created().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64);
        data.process_started_ms = crate::cli::proc_start::claude_start_ms();
        view_stdin = stdin_reading;
        data.stdin_had_reading = (stdin_reading.0.is_some() && stdin_reading.1.is_some())
            || (stdin_reading.2.is_some() && stdin_reading.3.is_some());
        // A token lane never writes an account quota file, never runs the session gate or
        // `judge_window`: it only pins its session, reads the others, and draws stdin's numbers.
        let (others, skip) = if let Some(lane) = &lane {
            crate::usage::lane_pin::pin_lane_session(lane, &live_base, raw_sid, now_ms);
            let check = check.as_ref();
            let exclude: Vec<&str> = match check {
                Some(c) if c.check == crate::usage::seat_pool::PoolCheck::Ok => {
                    c.aliases.iter().map(String::as_str).collect()
                }
                _ => Vec::new(),
            };
            let others = crate::usage::quota::read_others_excluding(&quota_dir, &exclude, now_ms);
            let skip = match check.map(|c| c.check) {
                Some(crate::usage::seat_pool::PoolCheck::Mismatch) => Some(SKIP_POOL_UNCONFIRMED),
                Some(crate::usage::seat_pool::PoolCheck::Ok) if !data.stdin_had_reading => {
                    Some(SKIP_NO_RATE_LIMITS)
                }
                _ => Some(SKIP_ACCOUNT_UNVERIFIED),
            };
            (others, skip)
        } else {
            record_quota_diag(
                &mut data,
                &quota_dir,
                acct.as_ref(),
                &root_hash,
                &session,
                now_ms,
            )
        };
        if !is_token && skip.is_none() {
            if let Some(a) = &acct {
                quota_account = a.alias.clone();
            }
        }
        data.reading_unverified = match (is_token, check.as_ref()) {
            (true, Some(c)) if c.check == crate::usage::seat_pool::PoolCheck::Ok => false,
            (true, _) => true,
            _ => skip_is_unverified(skip),
        };
        data.unverified_label = match skip {
            Some(SKIP_ACCOUNT_UNVERIFIED) => Some(ACCOUNT_UNVERIFIED),
            Some(SKIP_READING_CONFLICT) => Some(READING_CONFLICT_LABEL),
            Some(SKIP_UNVERIFIED) | Some(SKIP_SESSION_CARRY) => Some(LOGIN_UNVERIFIED),
            Some(SKIP_NO_ORG_ID) => Some(NO_ORG_ID_LABEL),
            _ => None,
        };
        quota_skip = skip;
        quota_dups =
            crate::usage::quota::collapse_duplicates(crate::usage::quota::read_all(&quota_dir))
                .1
                .into_iter()
                .map(|d| format!("{}>{}", d.dropped, d.kept))
                .collect();
        data.others = others;
        data.own_org = acct.as_ref().and_then(|a| a.org.clone());
        let snaps = crate::usage::quota::read_all(&quota_dir);
        // Two accounts can share the display name "personal": the matched row then needs
        // the account's last four digits so the 100 % one is tellable from the other.
        let personal_aliases: Vec<String> = snaps
            .iter()
            .filter(|s| s.org.as_deref() == Some(crate::usage::alias::ORG_PERSONAL))
            .map(|s| s.alias.clone())
            .collect();
        // rule A (PM 01M9DHV1PE, login seats): the pool the stdin reset times actually belong
        // to, not the alias the login file derives. A token seat never matches a file: it draws
        // its own numbers and, once confirmed, names its registered pool.
        let blocked = skip == Some(SKIP_READING_CONFLICT);
        let matched = if is_token || blocked {
            None
        } else {
            crate::usage::quota::matched_account(
                snaps,
                stdin_reading.1,
                stdin_reading.3,
                tie_break_session(&session),
            )
        };
        let last6 = |a: &str| -> String {
            a.chars()
                .rev()
                .take(6)
                .collect::<String>()
                .chars()
                .rev()
                .collect()
        };
        data.own_pool_competitors = matched
            .as_ref()
            .filter(|s| {
                s.org.as_deref() == Some(crate::usage::alias::ORG_PERSONAL)
                    && personal_aliases.len() > 1
            })
            .map(|s| {
                personal_aliases
                    .iter()
                    .filter(|a| a.as_str() != s.alias.as_str())
                    .map(|a| last6(a))
                    .collect()
            })
            .unwrap_or_default();
        data.own_pool = if is_token {
            match check.as_ref() {
                Some(c) if c.check == crate::usage::seat_pool::PoolCheck::Ok => c
                    .pool_name
                    .as_deref()
                    .map(|p| p.chars().filter(|c| !c.is_control()).take(64).collect()),
                _ => None,
            }
        } else {
            matched
                .as_ref()
                .map(|s| {
                    s.org
                        .as_ref()
                        .map(|o| {
                            if o == crate::usage::alias::ORG_PERSONAL && personal_aliases.len() > 1
                            {
                                let last6 = |a: &str| -> String {
                                    a.chars()
                                        .rev()
                                        .take(6)
                                        .collect::<String>()
                                        .chars()
                                        .rev()
                                        .collect()
                                };
                                let collide = personal_aliases.iter().any(|a| {
                                    a.as_str() != s.alias.as_str() && last6(a) == last6(&s.alias)
                                });
                                personal_label(o, &s.alias, collide)
                            } else {
                                o.clone()
                            }
                        })
                        .unwrap_or_else(|| pool_label_for_alias(&s.alias))
                })
                .filter(|_| !data.reading_unverified)
        };
        data.own_alias_label = acct.as_ref().map(|a| pool_label_for_alias(&a.alias));
        let disk_render = (
            data.five_hour_pct,
            data.five_hour_resets_at,
            data.seven_day_pct,
            data.seven_day_resets_at,
        );
        settle_own_bars(
            &mut data,
            stdin_reading,
            matched.as_ref(),
            disk_render,
            now_ms / 1000,
        );
        if is_token {
            drop_ended_windows(&mut data, now_ms / 1000);
        }
        data.stale_for_s = row_stale_for_s(&data, matched.as_ref(), now_ms);
        data.names = crate::usage::names::load_default();
        let own_aliases: Vec<&str> = if is_token {
            match check.as_ref() {
                Some(c) if c.check == crate::usage::seat_pool::PoolCheck::Ok => {
                    c.aliases.iter().map(String::as_str).collect()
                }
                _ => Vec::new(),
            }
        } else if blocked {
            Vec::new()
        } else {
            acct.as_ref()
                .map(|a| a.alias.as_str())
                .into_iter()
                .collect()
        };
        let loaded = crate::usage::quota_mirror_read::load_for_statusline(now_ms / 1000);
        data.mirror_no_data = loaded.as_ref().is_some_and(|e| e.is_empty());
        data.mirror = loaded.map(|entries| drop_own_mirror_entry(entries, &own_aliases));
        // G36: a background `usage collect` at most every 15 min (no SessionEnd hook needed).
        // Never from a test build: current_exe() would be the test harness.
        #[cfg(not(test))]
        crate::usage::autocollect::maybe_trigger(
            &crate::usage::summary::summary_dir(&live_base),
            std::env::var(crate::usage::autocollect::ENV_OFF)
                .ok()
                .as_deref(),
            now_ms,
            crate::usage::autocollect::spawn_collect,
        );
        data.band_facts = read_band_facts(&live_base, raw_sid, now_ms);
        data.tps = read_seat_tps(&live_base, raw_sid, now_ms);
    }
    let conn = ctx.open_db()?;
    let has_pet = LiveState::exists(&conn).unwrap_or(false);

    let width = statusline_width(
        std::env::var("CODEFORGE_WIDTH").ok().as_deref(),
        std::env::var("COLUMNS").ok().as_deref(),
    );

    let stdout = io::stdout();
    let mut out = stdout.lock();

    // LiveState composes daemon-authored pet_snapshot (fallback: Phase 1 pet)
    // with an overlay of unseen event_inbox XP — so the pet number reacts
    // to hook events immediately, without waiting for the daemon tick.
    let loaded = if has_pet {
        LiveState::load(&conn).ok().flatten()
    } else {
        None
    };

    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Window is closed — next statusline call sees a fresh baseline.
    let _ = update_last_seen(&conn, now_unix);

    let (brain, active_l1) = brain_health(ctx);

    // Colours follow the terminal theme (PM 01M88BD7K5): the line is drawn with the dark palette
    // and recoloured once; the layout never changes.
    let theme = detect_theme(|k| std::env::var(k).ok(), &raw);
    let mut line = Vec::new();
    render_line(&mut line, &data, width)?;
    out.write_all(apply_theme(&String::from_utf8_lossy(&line), theme).as_bytes())?;
    match loaded {
        Some(live) => {
            let village = VILLAGES
                .iter()
                .find(|v| v.id == live.state.village)
                .unwrap_or(&VILLAGES[2]);
            let strategy = live.strategy.unwrap_or(DEFAULT_STRATEGY);
            crate::pet::view::publish(
                Some((&live.state, village)),
                crate::pet::view::Extras {
                    mood: live.mood,
                    strategy: Some(strategy.as_str()),
                    message: live.last_message.as_deref(),
                },
            );
        }
        None => crate::pet::view::publish(None, Default::default()),
    }

    out.flush()?;

    let (memory_light, brain_light) = light_words(&brain);
    crate::pet::view::write_session_view(
        raw_sid,
        memory_light,
        active_l1,
        brain_light,
        quota_skip,
        &quota_dups,
        quota_warn,
        &quota_account,
        view_stdin,
        data.api_ms,
        view_lane,
        view_seat.as_deref(),
        view_registered_pool.as_deref(),
        view_pool_check,
    );

    // Task 8: fire-and-forget detached probe spawn (after render, non-blocking).
    // Conditions: opted_in && should_refresh && lock acquired → spawn child.
    crate::mnemos::health::maybe_spawn_probe();

    Ok(())
}

// ─── Brain health (Task 13): local + central lights ─────────────────────────

/// The local (L1 memory) and central (Mnemos) lights plus the active L1 count,
/// computed once per statusline run for the bottom border and the session view.
fn brain_health(ctx: &db::Context) -> (crate::mnemos::health::BrainHealth, usize) {
    use crate::memory::l1;
    use crate::mnemos::config::MnemosConfig;
    use crate::mnemos::health::{
        central_light, fresh_enough, local_light, queue_degraded, read_liveness, read_ship,
        BrainHealth,
    };

    let store_dir = ctx.project_dir.join("store");
    let active_l1 = l1::count_active(&store_dir);
    let has_store_history = store_dir.join("concepts").exists();
    let local = local_light(active_l1, has_store_history);

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let lv = read_liveness();
    let lv_fresh = lv.as_ref().filter(|l| fresh_enough(l, now));
    let central = central_light(
        MnemosConfig::opted_in(),
        lv_fresh,
        read_ship().as_ref(),
        queue_degraded(),
        now,
    );
    (BrainHealth { local, central }, active_l1)
}

/// Session-view words for the lights (`codeforge.session-view/1`).
fn light_words(b: &crate::mnemos::health::BrainHealth) -> (&'static str, &'static str) {
    use crate::mnemos::health::{CentralLight, LocalLight};
    let memory = match b.local {
        LocalLight::Active => "active",
        LocalLight::Empty => "empty",
        LocalLight::Hidden => "hidden",
    };
    let brain = match b.central {
        CentralLight::Ok => "ok",
        CentralLight::Degraded => "degraded",
        CentralLight::Offline => "offline",
        CentralLight::Pending => "pending",
        CentralLight::Hidden => "hidden",
    };
    (memory, brain)
}

// ─── forge-stats band heartbeat (doc/plans/2026-10-31-statusline-band.md §2.5) ─

/// Autopilot band-facts older than this are treated as absent.
const BAND_FACTS_FRESH_MS: i64 = 30_000;
/// Heartbeats and band-facts are short status files; anything larger is rejected.
const LIVE_JSON_MAX_BYTES: u64 = 4096;

/// Read a size-capped per-session JSON file whose `session_id` equals `raw_sid`
/// and whose `written_at_ms` is within `0..fresh_ms` of `now_ms`.
fn read_live_session_json(
    dir: &std::path::Path,
    raw_sid: &str,
    now_ms: i64,
    fresh_ms: i64,
) -> Option<serde_json::Value> {
    if raw_sid.is_empty() {
        return None;
    }
    let path = dir.join(format!(
        "{}.json",
        crate::live::sanitize_session_id(raw_sid)
    ));
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > LIVE_JSON_MAX_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let age = v["written_at_ms"]
        .as_i64()
        .and_then(|w| now_ms.checked_sub(w))?;
    if v["session_id"].as_str() != Some(raw_sid) || !(0..fresh_ms).contains(&age) {
        return None;
    }
    Some(v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RoundMode {
    Floor,
    Round,
}

#[derive(Clone, Debug, PartialEq)]
struct Contract {
    quota_warn_pct: f64,
    quota_error_pct: f64,
    round: RoundMode,
    bar_on: String,
    bar_off: String,
    alert: String,
    #[allow(dead_code)] // v1 contract field reserved for age labels
    age: String,
}

impl Default for Contract {
    fn default() -> Self {
        Self {
            quota_warn_pct: 80.0,
            quota_error_pct: 100.0,
            round: RoundMode::Floor,
            bar_on: "▰".to_string(),
            bar_off: "▱".to_string(),
            alert: "⏶".to_string(),
            age: "◷".to_string(),
        }
    }
}

/// Strip control characters first, then take at most `max_chars` Unicode scalar values.
fn clean_user_str(s: &str, max_chars: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect()
}

fn clean_glyph(v: Option<&serde_json::Value>, default: &str) -> String {
    v.and_then(|x| x.as_str())
        .map(|s| clean_user_str(s, 2))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.to_string())
}

impl Contract {
    fn from_json(v: &serde_json::Value) -> Self {
        let def = Self::default();
        let Some(obj) = v.as_object() else {
            return def;
        };
        let quota_warn_pct = obj
            .get("quota_warn_pct")
            .and_then(|x| x.as_f64())
            .filter(|x| x.is_finite() && *x >= 0.0)
            .unwrap_or(def.quota_warn_pct);
        let quota_error_pct = obj
            .get("quota_error_pct")
            .and_then(|x| x.as_f64())
            .filter(|x| x.is_finite() && *x >= 0.0)
            .unwrap_or(def.quota_error_pct);
        let round = match obj.get("round").and_then(|x| x.as_str()) {
            Some("round") => RoundMode::Round,
            _ => def.round,
        };
        Self {
            quota_warn_pct,
            quota_error_pct,
            round,
            bar_on: clean_glyph(obj.get("bar_on"), &def.bar_on),
            bar_off: clean_glyph(obj.get("bar_off"), &def.bar_off),
            alert: clean_glyph(obj.get("alert"), &def.alert),
            age: clean_glyph(obj.get("age"), &def.age),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct BandFacts {
    contract: Contract,
    live_dispatches: u64,
    position: Option<String>,
    unit: Option<String>,
    review_round: Option<u64>,
    decisions_open: u64,
    usd: Option<f64>,
    cap_usd: Option<f64>,
}

/// Seat tok/s file older than this is not drawn (autopilot rewrites an idle file at most every 60 s).
const SEAT_TPS_FRESH_MS: i64 = 90_000;

#[derive(Clone, Copy, Debug, PartialEq)]
struct SeatTps {
    tps: u64,
    /// The rate includes prompt processing, so it is only a lower bound (drawn with `≥`).
    floor: bool,
}

/// Read `<live_base>/seat-tps/<sanitized sid>.json` (autopilot `seatTpsTick`, untrusted):
/// `{at_ms, main, sub, latest: {tps, floor, at_ms} | null}`. Drawn only when the file's own
/// top-level `at_ms` is within `0..90 s` of `now_ms` and `latest.tps` is a finite number >= 0.
fn read_seat_tps(base: &std::path::Path, raw_sid: &str, now_ms: i64) -> Option<SeatTps> {
    if raw_sid.is_empty() {
        return None;
    }
    let path = base.join("seat-tps").join(format!(
        "{}.json",
        crate::live::sanitize_session_id(raw_sid)
    ));
    if std::fs::metadata(&path).ok()?.len() > LIVE_JSON_MAX_BYTES {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
    let age = now_ms.checked_sub(v["at_ms"].as_i64()?)?;
    if !(0..SEAT_TPS_FRESH_MS).contains(&age) {
        return None;
    }
    let latest = v.get("latest")?;
    let tps = latest["tps"]
        .as_f64()
        .filter(|t| t.is_finite() && *t >= 0.0)?;
    if tps >= 1e9 {
        return None;
    }
    Some(SeatTps {
        tps: tps.round() as u64,
        floor: latest["floor"].as_bool().unwrap_or(false),
    })
}

/// Read `<live_base>/autopilot/band-facts/<sid>.json` (v1, untrusted).
/// Valid only if it parses, `v == 1`, `session_id` equals `raw_sid`, size `<= 4096`, and age `< 30 s`.
fn read_band_facts(base: &std::path::Path, raw_sid: &str, now_ms: i64) -> Option<BandFacts> {
    let dir = base.join("autopilot").join("band-facts");
    let v = read_live_session_json(&dir, raw_sid, now_ms, BAND_FACTS_FRESH_MS)?;
    if v["v"].as_u64() != Some(1) {
        return None;
    }
    let p = &v["progress"];
    let s = &v["spend"];
    Some(BandFacts {
        contract: Contract::from_json(&v["contract"]),
        live_dispatches: p["live_dispatches"].as_u64().unwrap_or(0),
        position: p["position"]
            .as_str()
            .map(|raw| clean_user_str(raw, 16))
            .filter(|clean| !clean.is_empty()),
        unit: p["unit"]
            .as_str()
            .map(|raw| clean_user_str(raw, 12))
            .filter(|clean| !clean.is_empty()),
        review_round: p["review_round"].as_u64(),
        decisions_open: p["decisions_open"].as_u64().unwrap_or(0),
        usd: s["usd"].as_f64().filter(|x| x.is_finite() && *x >= 0.0),
        cap_usd: s["cap_usd"].as_f64().filter(|x| x.is_finite() && *x > 0.0),
    })
}

/// The width to draw at: `CODEFORGE_WIDTH` when set, else the terminal's `COLUMNS` (set by
/// Claude Code when it starts the statusline, following a resize) minus 4 (Claude Code indents
/// the statusline 2 columns and keeps 2 free on the right: measured at 120 and 160 columns),
/// else 100.
fn statusline_width(codeforge_width: Option<&str>, columns: Option<&str>) -> usize {
    let parse = |v: Option<&str>| v.and_then(|v| v.trim().parse::<usize>().ok());
    parse(codeforge_width)
        .or_else(|| parse(columns).map(|c| c.saturating_sub(4)))
        .unwrap_or(100)
}

// ─── Input ────────────────────────────────────────────────────────────────────

#[derive(Default)]
struct StatusInput {
    model: Option<String>,
    cwd: Option<String>,
    /// B92: git branch as an injection seam; `None` keeps the production path
    /// (`git_branch()` at render). Tests pass a short synthetic value so the
    /// width budget no longer depends on the checkout's real branch name.
    branch: Option<String>,
    /// B92: git ahead/behind as an injection seam; `None` keeps the production
    /// path (`git_ahead_behind()` at render). Tests pass a fixed value so the
    /// width budget no longer depends on the invoking checkout's upstream state
    /// (ahead 5 in a worktree vs 506 in a fleet checkout flips the w=40 layout).
    ahead_behind: Option<(u32, u32)>,
    version: Option<String>, // running session version (from /proc tree)
    latest_version: Option<String>, // latest installed version (symlink target)
    update_available: bool,  // latest > session version
    context_pct: Option<f64>, // 0.0–1.0
    /// stdin `context_window.total_input_tokens`; drawn only when there is no quota percentage.
    context_tokens: Option<u64>,
    /// When this session's own reading was first taken (an idle session re-sends an old one).
    reading_at_ms: Option<i64>,
    /// Set when that reading, and the matched account's, are older than [`STALE_AFTER_S`].
    stale_for_s: Option<i64>,
    /// The session gate kept this reading out of the login's quota file (see
    /// `logins::SessionGate`). The row still draws the process's own numbers, under
    /// [`POOL_UNCONFIRMED`] instead of the login's name (operator via PM 01MB4T63XWCC).
    reading_unverified: bool,
    /// Label replacing the account name when [`Self::reading_unverified`] (see `SKIP_*`);
    /// `None` falls back to [`POOL_UNCONFIRMED`].
    unverified_label: Option<&'static str>,
    /// Whether this run's stdin carried a `pct` + `resets_at` pair in either window.
    stdin_had_reading: bool,
    /// When this session began (its transcript file's birth); `None` when unknown.
    session_started_ms: Option<i64>,
    /// When the Claude Code process running this statusline started (Linux `/proc`); `None` when
    /// unknown. A resumed conversation has an old transcript but a new process.
    process_started_ms: Option<i64>,
    /// stdin `cost.total_api_duration_ms`: grows with every model response of this session.
    api_ms: Option<i64>,
    five_hour_pct: Option<f64>,
    five_hour_resets_at: Option<i64>,
    seven_day_pct: Option<f64>,
    seven_day_resets_at: Option<i64>,
    /// G36: the other accounts' fresh quota snapshots, most constrained first.
    others: Vec<crate::usage::quota::Snapshot>,
    /// The operator's account names (`codeforge usage alias set`); see `usage::names`.
    names: crate::usage::names::Names,
    /// G40: the quota mirror's merged entries; `None` while `<live_dir>/quota/` does not exist (then `others` is drawn, as before).
    mirror: Option<Vec<crate::usage::quota_mirror_read::QEntry>>,
    /// the mirror dir existed but held no entries before the own account was filtered out
    mirror_no_data: bool,
    /// Autopilot band-facts for the compact top row and unified quota styling.
    band_facts: Option<BandFacts>,
    /// This seat's latest tok/s from autopilot's `<live_base>/seat-tps/<sid>.json`; `None` = draw nothing.
    tps: Option<SeatTps>,
    /// The session's own account's display org (e.g. "cookys"), from the login
    /// identity; `None` for no-login and override lanes. Names the bars when another
    /// pool is on the same row.
    own_org: Option<String>,
    /// The org of the one account file whose two windows match this session's stdin reset
    /// times (`quota::matched_account`); `None` = not confirmed.
    own_pool: Option<String>,
    /// Last-six suffixes of the other `personal` accounts, when `own_pool` is a
    /// `personal-XXXXXX` label: narrow rendering keeps digits that separate
    /// this suffix from each of them.
    own_pool_competitors: Vec<String>,
    /// Pool label for an account that names no org: the name the local alias table gives its
    /// alias, else the alias itself. Last resort before "not confirmed".
    own_alias_label: Option<String>,
}

// ─── G36 per-account quota (doc/plans/2026-11-03-usage-collector.md §2–3) ─────

/// Show this account's on-disk snapshot in place of the stdin `rate_limits`. A window the
/// file does not have (or a missing file) is cleared, so a pre-switch reading is not drawn
/// as the new account's. A read problem leaves the bars empty rather than failing the render.
fn apply_disk_quota(data: &mut StatusInput, dir: &std::path::Path, alias: &str, now_ms: i64) {
    use crate::usage::quota::{read_own, Window};
    let snap = read_own(dir, alias);
    let live = |w: Option<Window>| w.filter(|w| w.resets_at * 1000 > now_ms);
    let (five, seven) = match snap {
        Some(s) => (live(s.five_hour), live(s.seven_day)),
        None => (None, None),
    };
    data.five_hour_pct = five.as_ref().map(|w| w.pct);
    data.five_hour_resets_at = five.as_ref().map(|w| w.resets_at);
    data.seven_day_pct = seven.as_ref().map(|w| w.pct);
    data.seven_day_resets_at = seven.as_ref().map(|w| w.resets_at);
}

/// Merge this account's quota into its snapshot when Claude Code reported `rate_limits`
/// (throttled, 0600; another session cannot lower a window, see `quota::merge_snapshot_with_warn`) and show
/// the merged value on this session's own bars, so an idle session no longer shows the
/// lower value of its last API call. Then read the other accounts' snapshots back.
/// Never fails the statusline: a write or read error only means fewer accounts shown.
///
/// A session that already filed this exact `rate_limits` fingerprint under another alias
/// is still showing the pre-switch response. That reading is not merged; the bars show
/// the current account's snapshot on disk instead. Any new read or write error skips the
/// gate and merges as before, with nothing on stderr.
#[cfg(test)]
fn record_quota(
    data: &mut StatusInput,
    dir: &std::path::Path,
    acct: Option<&crate::usage::alias::Identity>,
    root: &str,
    session: &str,
    now_ms: i64,
) -> Vec<crate::usage::quota::Snapshot> {
    // most tests are about the merge, not the first-reading hold: start from an established session
    let resets = (data.five_hour_resets_at, data.seven_day_resets_at);
    if let (Some(parent), Some(a)) = (dir.parent(), acct) {
        if !reading_fits(dir, &a.alias, resets, now_ms / 1000) {
            crate::usage::logins::establish_session(parent, root, session, &a.alias, now_ms);
        }
    }
    record_quota_diag(data, dir, acct, root, session, now_ms).0
}

/// Margin on the process start time: `/proc` start times are rebuilt from whole-second `btime`
/// plus clock ticks, so they can run up to about a second late, and a wall-clock step moves them
/// too. A process must have begun clearly after the login change to count.
const PROC_START_MARGIN_MS: i64 = 2_000;

/// Start-time evidence that this process serves the current login. When the Claude process
/// start is known it decides alone: a process older than the login change keeps the old
/// account's credentials, so a newer transcript made inside it proves nothing. Only when the
/// process time is unknown does the transcript's creation time stand in.
fn started_after_login(
    transcript_ms: Option<i64>,
    process_ms: Option<i64>,
    login_since_ms: Option<i64>,
) -> bool {
    let Some(since) = login_since_ms else {
        return false;
    };
    match process_ms {
        Some(p) => p >= since.saturating_add(PROC_START_MARGIN_MS),
        None => matches!(transcript_ms, Some(t) if t >= since),
    }
}

/// True when a stdin reading agrees with `alias`'s file: every window it carries that the file also
/// has, still running at `now_s`, is dated alike (within `SAME_WINDOW_S`), and at least one such
/// window exists. A carried window the file has not recorded, or has already closed, is unknown,
/// not a contradiction; one the file still runs and dates differently is. A missing snapshot, or
/// no live window in common, never fits.
fn reading_fits(
    dir: &std::path::Path,
    alias: &str,
    (five_at, seven_at): (Option<i64>, Option<i64>),
    now_s: i64,
) -> bool {
    use crate::usage::quota::{read_own, SAME_WINDOW_S};
    let Some(s) = read_own(dir, alias) else {
        return false;
    };
    // the year-2100 sentinel means "never resets": not a window to match on
    let real = |v: Option<i64>| v.filter(|v| *v < crate::usage::quota::RESET_SENTINEL_S);
    // Some(true) = same window, Some(false) = another window, None = nothing to compare
    let cmp = |a: Option<i64>, w: &Option<crate::usage::quota::Window>| match (a, w) {
        (Some(a), Some(w))
            if w.resets_at > now_s && w.resets_at < crate::usage::quota::RESET_SENTINEL_S =>
        {
            Some((a - w.resets_at).abs() < SAME_WINDOW_S)
        }
        _ => None,
    };
    let (f, d) = (
        cmp(real(five_at), &s.five_hour),
        cmp(real(seven_at), &s.seven_day),
    );
    f != Some(false) && d != Some(false) && (f.is_some() || d.is_some())
}

/// True when every incoming window the file also has sits on that window's
/// cadence — the same live window, or a whole number of periods later — and at
/// least one such window exists. A process known to have begun before the login
/// must not file a reading by matching one live window while another incoming
/// window is off this account's cadence.
fn cadence_vs_file(
    dir: &std::path::Path,
    alias: &str,
    (five_at, seven_at): (Option<i64>, Option<i64>),
    now_s: i64,
) -> bool {
    use crate::usage::quota::{read_own, SAME_WINDOW_S};
    let Some(file) = read_own(dir, alias) else {
        return false;
    };
    // a non-positive reset is not an absent window: it is a broken reading
    if five_at.is_some_and(|v| v <= 0) || seven_at.is_some_and(|v| v <= 0) {
        return false;
    }
    let real = |v: Option<i64>| v.filter(|v| *v > 0 && *v < crate::usage::quota::RESET_SENTINEL_S);
    let (five_at, seven_at) = (real(five_at), real(seven_at));
    // every incoming window, whether the file has it or not, must be a live
    // window resetting within the next period
    if [(five_at, 5 * 3600), (seven_at, 7 * 86_400)]
        .into_iter()
        .any(|(cur, period)| {
            cur.is_some_and(|cur| cur <= now_s || cur - now_s > period + SAME_WINDOW_S)
        })
    {
        return false;
    }
    // every incoming window must be one the file has: a window the file has not
    // recorded leaves that reset with no account to vouch for it. A window the
    // file has but the reading omits is simply unreported this turn.
    if [(five_at, 5 * 3600), (seven_at, 7 * 86_400)]
        .into_iter()
        .zip([
            real(file.five_hour.as_ref().map(|w| w.resets_at)),
            real(file.seven_day.as_ref().map(|w| w.resets_at)),
        ])
        .any(|((cur, _), f)| cur.is_some() && f.is_none())
    {
        return false;
    }
    let on = |file_at: Option<i64>, cur: Option<i64>, period: i64| -> Option<bool> {
        let (Some(file_at), Some(cur)) = (file_at, cur) else {
            return None;
        };
        if cur <= now_s || cur - now_s > period + SAME_WINDOW_S {
            return Some(false);
        }
        if file_at > now_s {
            Some((cur - file_at).abs() < SAME_WINDOW_S)
        } else {
            let delta = cur - file_at;
            if delta + SAME_WINDOW_S < period {
                return Some(false);
            }
            let rem = delta % period;
            Some(rem < SAME_WINDOW_S || period - rem < SAME_WINDOW_S)
        }
    };
    let checks = [
        on(
            real(file.five_hour.as_ref().map(|w| w.resets_at)),
            real(five_at),
            5 * 3600,
        ),
        on(
            real(file.seven_day.as_ref().map(|w| w.resets_at)),
            real(seven_at),
            7 * 86_400,
        ),
    ];
    // at least one shared window must be live in the file and on cadence: an
    // entirely expired snapshot proves nothing by periodic alignment alone, and
    // a live window the reading does not carry is not evidence
    let any_live = [file.five_hour.as_ref(), file.seven_day.as_ref()]
        .iter()
        .zip(checks.iter())
        .any(|(w, c)| *c == Some(true) && w.is_some_and(|w| w.resets_at > now_s));
    any_live && !checks.contains(&Some(false))
}

/// True when the reading shares at least one real reset window with the
/// `alias` file, so `reading_fits` / `on_prev_cadence` can actually rule
/// that account out. With nothing comparable, "not a fit" proves nothing.
fn has_comparable_window(
    dir: &std::path::Path,
    alias: &str,
    (five_at, seven_at): (Option<i64>, Option<i64>),
) -> bool {
    use crate::usage::quota::{read_own, RESET_SENTINEL_S};
    let Some(file) = read_own(dir, alias) else {
        return false;
    };
    let real = |v: Option<i64>| v.filter(|v| *v > 0 && *v < RESET_SENTINEL_S);
    let comparable =
        |f: Option<i64>, cur: Option<i64>| matches!((real(f), real(cur)), (Some(_), Some(_)));
    comparable(file.five_hour.as_ref().map(|w| w.resets_at), five_at)
        || comparable(file.seven_day.as_ref().map(|w| w.resets_at), seven_at)
}
/// Tri-state verdict on whether a reading sits on the `alias` file's cadence:
/// `Some(true)` when any shared window aligns (same live window or a whole
/// number of periods later, so the reading may be that account's), `Some(false)`
/// only when a definitively live window contradicts it, and `None` when every
/// shared window is expired or within clock skew and off periodic cadence —
/// an expired window may have restarted after idle time, so that proves
/// nothing either way. Unlike [`cadence_vs_file`] no live file window is
/// required: an entirely expired old file still vouches for its own
/// successors.
fn on_prev_cadence(
    dir: &std::path::Path,
    alias: &str,
    (five_at, seven_at): (Option<i64>, Option<i64>),
    now_s: i64,
) -> Option<bool> {
    use crate::usage::quota::{read_own, SAME_WINDOW_S};
    let file = read_own(dir, alias)?;
    let real = |v: Option<i64>| v.filter(|v| *v > 0 && *v < crate::usage::quota::RESET_SENTINEL_S);
    let on = |file_at: Option<i64>, cur: Option<i64>, period: i64| -> Option<bool> {
        let (Some(file_at), Some(cur)) = (file_at, cur) else {
            return None;
        };
        if cur <= now_s || cur - now_s > period + SAME_WINDOW_S {
            // an ended or far-future incoming window is no account's: a
            // live file window rules it out conclusively
            return if file_at > now_s + SAME_WINDOW_S {
                Some(false)
            } else {
                None
            };
        }
        let rem = (cur - file_at).rem_euclid(period);
        let aligned = rem < SAME_WINDOW_S || period - rem < SAME_WINDOW_S;
        if file_at > now_s + SAME_WINDOW_S {
            Some(aligned)
        } else {
            // a file window within `SAME_WINDOW_S` of `now_s` may already
            // have rolled over under clock skew: judge it periodically, so
            // its successor is still recognised as the old account's. An
            // expired window that is off periodic cadence (it may have
            // restarted after idle time) says nothing either way
            aligned.then_some(true)
        }
    };
    let checks = [
        on(
            real(file.five_hour.as_ref().map(|w| w.resets_at)),
            real(five_at),
            5 * 3600,
        ),
        on(
            real(file.seven_day.as_ref().map(|w| w.resets_at)),
            real(seven_at),
            7 * 86_400,
        ),
    ];
    if checks.contains(&Some(true)) {
        Some(true)
    } else if checks.contains(&Some(false)) {
        Some(false)
    } else {
        None
    }
}

/// Evidence that a session outliving a login switch just changed hands: the switch to
/// `own_alias` happened after the reading this session last filed, every reset time
/// both readings carry differs by at least `SAME_WINDOW_S` (one window rolling over is
/// the old account's own next window, not a switch), and the reading sits on the own
/// account's file cadence (same live window, or whole 5h / 7d periods later). A
/// process still serving the old account keeps reporting the old account's windows,
/// so its resets match the recorded fingerprint and this stays false; a `/login` in
/// the same conversation switches the next response to the new account. An ended
/// reading window is the old account's previous window, never evidence.
#[allow(clippy::too_many_arguments)]
fn relogin_evidence(
    dir: &std::path::Path,
    prev_alias: &str,
    recorded_fp: &str,
    recorded_at_ms: i64,
    login_since_ms: i64,
    own_alias: &str,
    prev_login: Option<&str>,
    timeline_quiet: bool,
    (five_at, seven_at): (Option<i64>, Option<i64>),
    now_s: i64,
) -> bool {
    use crate::usage::quota::{read_own, SAME_WINDOW_S};
    // the login before this one must be the recorded alias, and no other
    // login may have intervened since the recorded reading: a re-entry into
    // that alias after an intervening one still leaves the process free to
    // serve the intervening account
    if prev_alias == own_alias
        || prev_login != Some(prev_alias)
        || !timeline_quiet
        || recorded_at_ms <= 0
        || login_since_ms <= recorded_at_ms
    {
        return false;
    }
    // a non-positive reset is not an absent window: it is a broken reading
    if five_at.is_some_and(|v| v <= 0) || seven_at.is_some_and(|v| v <= 0) {
        return false;
    }
    if read_own(dir, own_alias).is_none() {
        return false;
    }
    // Positive evidence the reading is this account's: each of its windows that the
    // file also has must sit on the file window's own cadence — the same live window,
    // or a whole number of 5h / 7d periods later. A reading dated apart from every
    // window of a stale file, or from no window at all, matches no account.
    let Some(file) = read_own(dir, own_alias) else {
        return false;
    };
    // the upstream year-2100 marker means "never resets": not a window at all
    let real = |v: Option<i64>| v.filter(|v| *v > 0 && *v < crate::usage::quota::RESET_SENTINEL_S);
    let (five_at, seven_at) = (real(five_at), real(seven_at));
    // the reading must not still fit the previous account's current file, nor
    // sit on its cadence as a successor of an expired window: a reading both
    // accounts match is ambiguous, not evidence of a switch
    if reading_fits(dir, prev_alias, (five_at, seven_at), now_s)
        || matches!(
            on_prev_cadence(dir, prev_alias, (five_at, seven_at), now_s),
            Some(true)
        )
        || !has_comparable_window(dir, prev_alias, (five_at, seven_at))
    {
        return false;
    }
    // every incoming window, whether the file has it or not, must be a live window
    // resetting within the next period: a reset days ahead is no account's window
    for (cur, period) in [(five_at, 5 * 3600), (seven_at, 7 * 86_400)] {
        if cur.is_some_and(|cur| cur <= now_s || cur - now_s > period + SAME_WINDOW_S) {
            return false;
        }
    }
    let on_cadence = |file_at: Option<i64>, cur: Option<i64>, period: i64| -> Option<bool> {
        let (Some(file_at), Some(cur)) = (file_at, cur) else {
            return None;
        };
        // a live window resets within the next period, never arbitrarily far ahead;
        // SAME_WINDOW_S of slack covers jitter and clock skew
        if cur <= now_s || cur - now_s > period + SAME_WINDOW_S {
            return Some(false);
        }
        if file_at > now_s {
            Some((cur - file_at).abs() < SAME_WINDOW_S)
        } else {
            // at least one whole period must have elapsed: a delta within
            // SAME_WINDOW_S of zero is the same window, not the next one
            let delta = cur - file_at;
            if delta + SAME_WINDOW_S < period {
                return Some(false);
            }
            let rem = delta % period;
            Some(rem < SAME_WINDOW_S || period - rem < SAME_WINDOW_S)
        }
    };
    let cadence = [
        on_cadence(
            real(file.five_hour.as_ref().map(|w| w.resets_at)),
            five_at,
            5 * 3600,
        ),
        on_cadence(
            real(file.seven_day.as_ref().map(|w| w.resets_at)),
            seven_at,
            7 * 86_400,
        ),
    ];
    // The reading and the file must carry the same windows, and every shared
    // window must be on cadence: a window either side lacks leaves that reset
    // with no account to vouch for it.
    let file_real = [
        real(file.five_hour.as_ref().map(|w| w.resets_at)),
        real(file.seven_day.as_ref().map(|w| w.resets_at)),
    ];
    if file_real
        .iter()
        .zip([five_at, seven_at].iter())
        .any(|(f, c)| f.is_some() != c.is_some())
        || cadence.contains(&Some(false))
        || !cadence.contains(&Some(true))
    {
        return false;
    }
    // fingerprint: five_pct|five_resets_at|seven_pct|seven_resets_at ("-" when absent).
    // A field that is neither "-" nor a number is malformed: never guess from it.
    // a fingerprint is exactly four fields; the percentage fields must be "-"
    // or a finite number, or the whole thing is malformed and proves nothing
    let parts: Vec<&str> = recorded_fp.split('|').collect();
    let pct_ok = |v: &str| v == "-" || v.parse::<f64>().is_ok_and(|n| n.is_finite());
    if parts.len() != 4 || !pct_ok(parts[0]) || !pct_ok(parts[2]) {
        return false;
    }
    let parse_reset = |v: &str| -> Option<Option<i64>> {
        if v == "-" {
            Some(None)
        } else {
            match v.parse::<i64>() {
                // a non-positive reset is a broken reading, not an absent window
                Ok(n) if n <= 0 => None,
                Ok(n) => Some((n < crate::usage::quota::RESET_SENTINEL_S).then_some(n)),
                Err(_) => None,
            }
        }
    };
    let recorded = match (parse_reset(parts[1]), parse_reset(parts[3])) {
        (Some(a), Some(b)) => [a, b],
        _ => return false,
    };
    // At least one recorded window must still be live: once both have expired, the
    // old account's own successors can land on the new account's cadence by chance,
    // and nothing left distinguishes them. That session holds until it is reopened.
    // At least one window must be live in the recorded fingerprint, actually
    // compared, and changed: once every compared recorded window has expired, the
    // old account's own successors can land on the new account's cadence by chance,
    // and nothing left distinguishes them. That session holds until it is reopened.
    // "Live" means more than `SAME_WINDOW_S` past `now_s`: a window that
    // close may already have rolled over under clock skew, and its successor
    // is not a switch.
    let mut compared_live_changed = false;
    for (old, cur) in recorded.into_iter().zip([five_at, seven_at]) {
        if let (Some(old), Some(cur)) = (old, cur) {
            if cur <= now_s || (cur - old).abs() < SAME_WINDOW_S {
                return false;
            }
            if old > now_s + SAME_WINDOW_S {
                compared_live_changed = true;
            }
        }
    }
    compared_live_changed
}

/// True when a stdin reading's reset times match the `prev` account's snapshot and not the
/// `own` account's: the reading belongs to `prev`. A reset time matches within `SAME_WINDOW_S`;
/// a missing snapshot or window never matches.
fn reading_is_foreign(
    dir: &std::path::Path,
    prev: &str,
    own: &str,
    (five_at, seven_at): (Option<i64>, Option<i64>),
    now_s: i64,
) -> bool {
    let matches = |alias: &str| reading_fits(dir, alias, (five_at, seven_at), now_s);
    matches(prev) && !matches(own)
}

/// Skip reasons written to the session view (`quota.skip_reason`) when this run did not
/// merge a reading into the account's quota file. `None` means the reading was handed to
/// the merge (which may still keep the older file by its own rules).
pub const SKIP_NO_RATE_LIMITS: &str = "no_rate_limits";
pub const SKIP_NO_LOGIN: &str = "no_login";
pub const SKIP_INVALID_ALIAS: &str = "invalid_alias";
pub const SKIP_SESSION_CARRY: &str = "session_carry_other_alias";
pub const SKIP_UNVERIFIED: &str = "session_unverified";
pub const SKIP_NO_ORG_ID: &str = "merge_refused_no_org_id";
pub const SKIP_MERGE_ERROR: &str = "merge_error";
pub const SKIP_POOL_UNCONFIRMED: &str = "pool_unconfirmed";
pub const SKIP_ACCOUNT_UNVERIFIED: &str = "account_unverified";
pub const SKIP_READING_CONFLICT: &str = "reading_conflict";

/// A run that filed nothing because the reading is not known to be this login's: the row draws
/// the process's own numbers without the login's name (a Carry is the old account's reading, a Hold unknown).
fn skip_is_unverified(skip: Option<&str>) -> bool {
    matches!(
        skip,
        Some(SKIP_UNVERIFIED)
            | Some(SKIP_SESSION_CARRY)
            | Some(SKIP_POOL_UNCONFIRMED)
            | Some(SKIP_ACCOUNT_UNVERIFIED)
            | Some(SKIP_READING_CONFLICT)
            | Some(SKIP_NO_ORG_ID)
    )
}

/// Same as [`record_quota`], plus the reason nothing was written (see `SKIP_*`).
fn record_quota_diag(
    data: &mut StatusInput,
    dir: &std::path::Path,
    acct: Option<&crate::usage::alias::Identity>,
    root: &str,
    session: &str,
    now_ms: i64,
) -> (Vec<crate::usage::quota::Snapshot>, Option<&'static str>) {
    use crate::usage::logins::{self, SessionGate};
    use crate::usage::quota::{merge_snapshot_with_warn, read_others, Seen, Snapshot, Window};
    let window = |pct: Option<f64>, at: Option<i64>, read_at_ms: i64| match (pct, at) {
        // an overrun past the cap is filed as the cap, so the file always reads back
        (Some(pct), Some(resets_at))
            if pct.is_finite()
                && pct >= 0.0
                && resets_at < crate::usage::quota::RESET_SENTINEL_S =>
        {
            Some(Window {
                pct: pct.min(crate::usage::quota::PCT_CAP),
                resets_at,
                seen: Some(Seen {
                    at_ms: read_at_ms,
                    session: session.to_string(),
                }),
            })
        }
        _ => None,
    };
    // no login: unattributed, nothing written (PM 01M7052H79); the others are still read.
    let Some(acct) = acct else {
        return (read_others(dir, "", now_ms), Some(SKIP_NO_LOGIN));
    };
    let mut login_since_ms: Option<i64> = None;
    if let Some(parent) = dir.parent() {
        if crate::usage::quota::is_hash8(root) && crate::usage::alias::valid_alias(&acct.alias) {
            if let Ok(t) = logins::observe(parent, root, &acct.alias, now_ms) {
                login_since_ms = t.current_since_ms(&acct.alias);
            }
        }
    }
    // fingerprint the stdin values before a merge or a disk render replaces them; the gate also
    // says when this reading was first taken (an idle session re-sends an old one)
    let has_limits_in = data.five_hour_pct.is_some() && data.five_hour_resets_at.is_some()
        || data.seven_day_pct.is_some() && data.seven_day_resets_at.is_some();
    let mut read_at_ms: Option<i64> = None;
    let mut held = false;
    let carried = has_limits_in
        && dir.parent().is_some_and(|parent| {
            let fp = logins::rate_fingerprint(
                data.five_hour_pct,
                data.five_hour_resets_at,
                data.seven_day_pct,
                data.seven_day_resets_at,
            );
            // A process known to have begun under this login cannot be answering with the old
            // account's credentials: equal reset times (the old file may have been filled by
            // mistake) do not make its reading foreign. A transcript's age is not enough here.
            let began_here = data.process_started_ms.is_some()
                && started_after_login(None, data.process_started_ms, login_since_ms);
            let foreign = |prev: &str| {
                let reading = (data.five_hour_resets_at, data.seven_day_resets_at);
                !began_here && reading_is_foreign(dir, prev, &acct.alias, reading, now_ms / 1000)
            };
            // Evidence the reading is this account's own: every carried window dated like this account's file,
            // a process that began after this login took over (its transcript, created at the
            // first message, or the Claude process itself for a resumed conversation, is not
            // older than the login's first sighting: no grace). A new account with no
            // file on disk yet has nothing to check cadence against, so a reading
            // merely dated apart from the old account's is not evidence of it:
            // hold until a process begun after the login files its first file.
            // A changed percentage is none: a process that outlived a switch keeps getting new
            // responses of the old account.
            // What this session filed before the switch, if anything: a `/login` in the
            // same conversation changes the next response's reset times, a login in
            // another conversation does not change this process's readings at all.
            let recorded_prev = logins::recorded(parent, root, session);
            let fits = |prev: Option<&str>| {
                started_after_login(
                    data.session_started_ms,
                    data.process_started_ms,
                    login_since_ms,
                ) || match prev {
                    // Bound to another alias: one live window agreeing with this
                    // account's file is not enough — the old account's reading can
                    // share a reset time with it. The switch itself must be proved
                    // (changed resets on this account's cadence).
                    Some(p) if p != acct.alias.as_str() => {
                        let timeline = logins::read(parent, root).ok();
                        recorded_prev.as_ref().is_some_and(|(rp, fp, at_ms)| {
                            rp.as_str() == p
                                && login_since_ms.is_some_and(|since| {
                                    relogin_evidence(
                                        dir,
                                        p,
                                        fp,
                                        *at_ms,
                                        since,
                                        &acct.alias,
                                        timeline
                                            .as_ref()
                                            .and_then(|t| t.prev_alias().map(str::to_string))
                                            .as_deref(),
                                        timeline.is_some_and(|t| t.quiet_since(*at_ms)),
                                        (data.five_hour_resets_at, data.seven_day_resets_at),
                                        now_ms / 1000,
                                    )
                                })
                        })
                    }
                    // No binding, or bound to this alias: the file fit decides,
                    // except a process known to have begun before this login,
                    // whose reading must sit on this account's cadence on every
                    // shared window, not just match one live window.
                    _ => {
                        // known to have begun before this login: by the process time
                        // when it is known, else by the transcript's creation. An
                        // unknown start after a known switch is treated the same
                        // when a prior login exists: `reading_fits` alone would
                        // let the old account's reading ride one shared live
                        // window into the new account's file.
                        let start = data.process_started_ms.or(data.session_started_ms);
                        // every alias before the current login: a process
                        // surviving several switches may still serve any of
                        // them, not just the one right before this login
                        let prior: Vec<String> = logins::read(parent, root)
                            .ok()
                            .map(|t| t.prior_aliases(&acct.alias))
                            .unwrap_or_default();
                        let predates = match (start, login_since_ms) {
                            (Some(s), Some(ls)) => s < ls.saturating_add(PROC_START_MARGIN_MS),
                            (None, Some(_)) => !prior.is_empty(),
                            _ => false,
                        };
                        if predates {
                            // a reading that fits any prior account's file,
                            // or sits on its cadence as a successor of an
                            // expired window, is that account's, whatever
                            // this account shares; a prior file that cannot
                            // be read cannot be checked, so hold
                            prior.iter().all(|p| {
                                crate::usage::quota::read_own(dir, p).is_some()
                                    && has_comparable_window(
                                        dir,
                                        p,
                                        (data.five_hour_resets_at, data.seven_day_resets_at),
                                    )
                                    && !reading_fits(
                                        dir,
                                        p,
                                        (data.five_hour_resets_at, data.seven_day_resets_at),
                                        now_ms / 1000,
                                    )
                                    && matches!(
                                        on_prev_cadence(
                                            dir,
                                            p,
                                            (data.five_hour_resets_at, data.seven_day_resets_at),
                                            now_ms / 1000,
                                        ),
                                        Some(false)
                                    )
                            }) && cadence_vs_file(
                                dir,
                                &acct.alias,
                                (data.five_hour_resets_at, data.seven_day_resets_at),
                                now_ms / 1000,
                            )
                        } else {
                            reading_fits(
                                dir,
                                &acct.alias,
                                (data.five_hour_resets_at, data.seven_day_resets_at),
                                now_ms / 1000,
                            )
                        }
                    }
                }
            };
            match logins::session_gate_at_with(
                parent,
                root,
                session,
                &acct.alias,
                &fp,
                now_ms,
                data.api_ms,
                &foreign,
                &fits,
            ) {
                Ok((SessionGate::Carry, _)) => true,
                Ok((SessionGate::Hold, _)) => {
                    held = true;
                    false
                }
                Ok((SessionGate::Merge, at)) => {
                    read_at_ms = at;
                    false
                }
                // a gate error: file the reading as before
                Err(_) => false,
            }
        });
    // Judge each window against the file before any merge (and before `at_for`
    // fills an unknown age with now): a conflict writes nothing, a Keep window
    // is dropped from the snapshot so the file's window stands.
    let mut five_verdict = None;
    let mut seven_verdict = None;
    let mut reading_conflict = false;
    if !held && !carried && has_limits_in {
        use crate::usage::quota::{judge_window, Verdict};
        let file = crate::usage::quota::read_own(dir, &acct.alias);
        let first_seen = dir
            .parent()
            .and_then(|parent| logins::first_seen_ms(parent, root, session))
            .unwrap_or(now_ms);
        let judge = |file_w: Option<&Window>, resets: Option<i64>| -> Option<Verdict> {
            let resets = resets?;
            Some(judge_window(
                file_w,
                file.as_ref().map_or(0, |f| f.written_at_ms),
                resets,
                read_at_ms,
                first_seen,
                session,
                now_ms,
            ))
        };
        five_verdict = judge(
            file.as_ref().and_then(|f| f.five_hour.as_ref()),
            data.five_hour_pct.and(data.five_hour_resets_at),
        );
        seven_verdict = judge(
            file.as_ref().and_then(|f| f.seven_day.as_ref()),
            data.seven_day_pct.and(data.seven_day_resets_at),
        );
        reading_conflict = matches!(five_verdict, Some(Verdict::Conflict))
            || matches!(seven_verdict, Some(Verdict::Conflict));
        if reading_conflict && read_at_ms.is_none() {
            if let Some(parent) = dir.parent() {
                let _ = logins::mark_age_unknown(parent, root, session);
            }
        }
    }
    // A reading of unknown age (first run of this session) is not assumed fresh: it takes the time of
    // the file's reading of the same window, so the merge falls back to the larger percentage.
    let disk = read_at_ms
        .is_none()
        .then(|| crate::usage::quota::read_own(dir, &acct.alias))
        .flatten();
    let at_for = |resets_at: Option<i64>, on_disk: Option<&Window>| -> i64 {
        read_at_ms.unwrap_or_else(|| {
            match (
                resets_at,
                on_disk.and_then(|w| w.seen.as_ref().map(|s| (w, s))),
            ) {
                (Some(r), Some((w, s)))
                    if (r - w.resets_at).abs() < crate::usage::quota::SAME_WINDOW_S =>
                {
                    s.at_ms.min(now_ms)
                }
                _ => now_ms,
            }
        })
    };
    let five_hour = window(
        data.five_hour_pct,
        data.five_hour_resets_at,
        at_for(
            data.five_hour_resets_at,
            disk.as_ref().and_then(|d| d.five_hour.as_ref()),
        ),
    );
    let seven_day = window(
        data.seven_day_pct,
        data.seven_day_resets_at,
        at_for(
            data.seven_day_resets_at,
            disk.as_ref().and_then(|d| d.seven_day.as_ref()),
        ),
    );
    let has_limits = five_hour.is_some() || seven_day.is_some();
    // A carried reading has no age from the gate, and the current login's file belongs to
    // another account: its age is when the same value was last filed, under any alias.
    data.reading_at_ms = if carried {
        filed_at_ms(
            &crate::usage::quota::read_all(dir),
            [five_hour.as_ref(), seven_day.as_ref()],
        )
    } else {
        newest_seen_ms(five_hour.as_ref(), seven_day.as_ref())
    };
    // This run's input carried a reading: it was received now, whether or not the value changed
    // (the gate's old `at_ms` is when the value last CHANGED, which is not how long ago it was
    // last read). The merge keeps ordering by `seen`; only the staleness clock uses this.
    if has_limits_in && !carried {
        data.reading_at_ms = Some(now_ms);
    }
    let snap = Snapshot {
        alias: acct.alias.clone(),
        org: acct.org.clone(),
        org_id: acct.org_id.clone(),
        email: acct.email.clone(),
        root: crate::usage::quota::is_hash8(root).then(|| root.to_string()),
        written_at_ms: now_ms,
        // the session's own login state is not reported in the row: the writer does not know
        auth_state: None,
        // what the login file backed this alias with (a pinned override never read one: none)
        identity_tier: Some(acct.tier),
        // when THIS process parsed the stdin `rate_limits` (PM ruling 01M8P0C7): only a turn
        // that actually carried a reading observes; a rewrite without one never sets this
        observed_at_ms: has_limits.then_some(now_ms),
        five_hour,
        seven_day,
        // B125: only a run that carried a reading registers its session
        seen_sessions: has_limits
            .then(|| Seen {
                at_ms: now_ms,
                session: session.to_string(),
            })
            .into_iter()
            .collect(),
    };
    // A Keep window leaves the file's window alone: drop it from this snapshot.
    let mut snap = snap;
    if !reading_conflict {
        if matches!(five_verdict, Some(crate::usage::quota::Verdict::Keep)) {
            snap.five_hour = None;
        }
        if matches!(seven_verdict, Some(crate::usage::quota::Verdict::Keep)) {
            snap.seven_day = None;
        }
    }
    let skip: Option<&'static str>;
    if reading_conflict {
        data.reading_at_ms = None;
        skip = Some(SKIP_READING_CONFLICT);
    } else if held {
        // not this process's own account, or not known to be: nothing is filed (the row
        // still draws its own numbers, unconfirmed: `settle_own_bars`)
        data.reading_at_ms = None;
        skip = Some(SKIP_UNVERIFIED);
    } else if carried {
        skip = Some(SKIP_SESSION_CARRY);
        apply_disk_quota(data, dir, &acct.alias, now_ms);
    } else if !has_limits {
        skip = Some(SKIP_NO_RATE_LIMITS);
    } else {
        // B96/B97: a refusal (no-org_id reading vs a known-org book) says so on stderr in the
        // operator's locale — the statusline is a one-shot, so this is what a hand-run
        // operator sees; the hook-captured stderr never reaches the header.
        let msg = crate::usage::quota_view::Tr::current()
            .t("quota.merge_refused", &[("alias", acct.alias.as_str())]);
        let refused = std::cell::Cell::new(false);
        let other_org = std::cell::Cell::new(false);
        let w: &mut dyn FnMut(&str) = &mut |tok: &str| {
            if tok == "no_org_id" {
                refused.set(true);
                eprintln!("{msg}")
            } else if tok == "org_mismatch" {
                other_org.set(true);
            }
        };
        let merge_res = merge_snapshot_with_warn(dir, &snap, Some(w));
        skip = match &merge_res {
            Err(_) => Some(SKIP_MERGE_ERROR),
            Ok(_) if refused.get() => Some(SKIP_NO_ORG_ID),
            // another org's book: the reading contradicts the file
            Ok(_) if other_org.get() => Some(SKIP_READING_CONFLICT),
            Ok(_) if !crate::usage::alias::valid_alias(&acct.alias) => Some(SKIP_INVALID_ALIAS),
            Ok(_) => None,
        };
        if let Ok((merged, _)) = merge_res {
            // a window past its reset is unknown (quota.rs), on this account's own row too
            let live = |w: Option<Window>| w.filter(|w| w.resets_at * 1000 > now_ms);
            if let Some(w) = live(merged.five_hour) {
                data.five_hour_pct = Some(w.pct);
                data.five_hour_resets_at = Some(w.resets_at);
            }
            if let Some(w) = live(merged.seven_day) {
                data.seven_day_pct = Some(w.pct);
                data.seven_day_resets_at = Some(w.resets_at);
            }
        }
    }
    (read_others(dir, &acct.alias, now_ms), skip)
}

/// The quota part of the usage row: the mirror's chips when the mirror exists (G40), else the G36
/// snapshot chips exactly as before. The statusline never draws both.
fn quota_segment(
    data: &StatusInput,
    now_s: i64,
    avail: usize,
    yellow_taken: bool,
    contract: &Contract,
) -> String {
    match &data.mirror {
        None => others_segment(
            &data.others,
            &data.names,
            now_s,
            avail,
            yellow_taken,
            contract,
        ),
        Some(entries) if entries.is_empty() && data.mirror_no_data => no_data_chip(
            &crate::usage::quota_view::Tr::current().t("quota.sl_no_others", &[]),
            avail,
        ),
        Some(entries) => mirror_segment(entries, now_s, avail),
    }
}

/// ` · ` then a dim "no data" marker; nothing when it does not fit `avail` (it is the first to go).
fn no_data_chip(text: &str, avail: usize) -> String {
    let text: String = text.chars().take(40).collect();
    if 3 + vis(&text) > avail {
        return String::new();
    }
    format!("{}{}", tc(" · ", DELIM), tc(&text, DELIM))
}

/// G40 chips: ` · ` then the widest form of the quota group that fits `avail` (design 6.1 drop order);
/// nothing when no form fits or there is nothing to draw (never an empty ` · `).
fn mirror_segment(
    entries: &[crate::usage::quota_mirror_read::QEntry],
    now_s: i64,
    avail: usize,
) -> String {
    use crate::usage::quota_view as qv;
    let tr = qv::Tr::current();
    let band = qv::quota_band(entries, now_s, &tr);
    let sep_w = 3;
    for form in qv::band_forms(&band) {
        if sep_w + qv::width(&form) > avail {
            continue;
        }
        let mut out = tc(" · ", DELIM);
        for part in &form {
            out.push_str(&match part.style {
                qv::Style::Warn => tc(&part.text, BAR_MID),
                qv::Style::Idle => tc(&part.text, REMAIN),
                qv::Style::Dim => tc(&part.text, DELIM),
                qv::Style::Bold => tc_bold(&part.text, BAR_LBL),
                qv::Style::Plain => tc(&part.text, BAR_LBL),
            });
        }
        return out;
    }
    String::new()
}

/// Drop the session's own account from the mirror band: its 7d is already on the bars from
/// stdin `rate_limits`, and the hint row is for the others — the same own-alias exclusion
/// `read_others` applies on the G36 path (operator via PM 01M8VVB0A9).
fn drop_own_mirror_entry(
    entries: Vec<crate::usage::quota_mirror_read::QEntry>,
    own_aliases: &[&str],
) -> Vec<crate::usage::quota_mirror_read::QEntry> {
    entries
        .into_iter()
        .filter(|e| !own_aliases.contains(&e.alias.as_str()))
        .collect()
}

/// The other accounts on the usage row, only those with a weekly warning: ` · ⏶ name 7d 97% 3d1h
/// 後重置` when the week will run short (or is at 95 %+), ` · name 7d 12% 20h 後重置 會浪費` when
/// it will be wasted; nothing else. The name comes from `usage::names` (the set name, else the
/// org short form): the `acct-` key is never drawn, and an account with no name (an identity
/// from before the login-derived alias) is skipped. Most constrained first, as many as fit in
/// `avail` cells (an account that does not fit with its countdown is tried without it; the first
/// that does not fit ends the list). Red at 95 %, else yellow for the first short account only
/// (one yellow per row), the rest bold. `yellow_taken`: the row already shows a yellow (this
/// session's own bars, see [`own_bars_yellow`]).
fn others_segment(
    others: &[crate::usage::quota::Snapshot],
    names: &crate::usage::names::Names,
    now_s: i64,
    avail: usize,
    yellow_taken: bool,
    contract: &Contract,
) -> String {
    use crate::usage::fleet_quota as fq;
    use crate::usage::names::{assign, Who};
    let who: Vec<Who> = others
        .iter()
        .map(|s| Who {
            key: &s.alias,
            org: s.org.as_deref(),
            email: s.email.as_deref(),
        })
        .collect();
    let tr = crate::usage::quota_view::Tr::current();
    let mut out = String::new();
    let mut used = 0usize;
    let mut yellow_used = yellow_taken;
    for (s, name) in others.iter().zip(assign(&who, names)) {
        // no name: an identity from before the login-derived alias, never drawn
        let Some(name) = name else {
            continue;
        };
        let Some(w) = s.seven_day.as_ref().filter(|w| w.resets_at > now_s) else {
            continue;
        };
        let wk = fq::weekly(
            fq::Win {
                pct: w.pct,
                resets_at: w.resets_at,
            },
            now_s,
            fq::DEFAULT_USE_TARGET,
        );
        let short = w.pct >= 0.95 || wk.warn == Some(fq::Warn::Short);
        let waste = !short && wk.warn == Some(fq::Warn::Waste);
        if !short && !waste {
            continue;
        }
        let pct = fmt_pct(w.pct, contract);
        let wk_lbl = tr.t("quota.sl_weekly", &[]);
        let head = if short {
            format!("{} {name} {wk_lbl} {pct}", contract.alert)
        } else {
            format!("{name} {wk_lbl} {pct}")
        };
        let mut tail = tr.t(
            "quota.sl_resets_in",
            &[("t", &fmt_remaining_at(w.resets_at, now_s))],
        );
        if waste {
            tail = format!("{tail} {}", tr.t("quota.fleet_waste", &[]));
        }
        let color = |t: &str| {
            if !short {
                tc(t, REMAIN)
            } else if w.pct >= 0.95 {
                tc(t, BAR_HIGH)
            } else if !yellow_used {
                tc(t, BAR_MID)
            } else {
                tc_bold(t, BAR_LBL)
            }
        };
        let sep = tc(" · ", DELIM);
        let head_w = 3 + vis(&head);
        let full_w = head_w + 1 + vis(&tail);
        let (piece, w_piece) = if used + full_w <= avail {
            (
                format!("{sep}{} {}", color(&head), tc(&tail, REMAIN)),
                full_w,
            )
        } else if used + head_w <= avail {
            (format!("{sep}{}", color(&head)), head_w)
        } else {
            break;
        };
        if short && w.pct < 0.95 {
            yellow_used = true;
        }
        out.push_str(&piece);
        used += w_piece;
    }
    out
}

/// Returns the rendered `StatusInput` plus the raw parsed JSON (or
/// `Value::Null` when stdin was empty/unparseable) — the live-context
/// writer builds its record from the raw value, per plan §2.5, rather than
/// from the display struct.
fn read_status_input() -> (StatusInput, serde_json::Value) {
    use std::io::BufRead;
    let stdin = std::io::stdin();
    let mut line = String::new();
    if stdin.lock().read_line(&mut line).is_ok() && !line.trim().is_empty() {
        if std::env::var("CODEFORGE_DEBUG").is_ok() {
            let _ = std::fs::write(std::env::temp_dir().join("codeforge-sl.json"), &line);
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
            let model = v["model"]["display_name"]
                .as_str()
                .or_else(|| v["model"]["id"].as_str())
                .or_else(|| v["model"].as_str())
                .map(|s| s.replace("claude-", "").replace("-20", " 20"));

            let context_pct = v["context_window"]["used_percentage"]
                .as_f64()
                .map(|p| p / 100.0);
            let context_tokens = v["context_window"]["total_input_tokens"].as_u64();
            let five_hour_pct = v["rate_limits"]["five_hour"]["used_percentage"]
                .as_f64()
                .map(|p| p / 100.0);
            let five_hour_resets_at = v["rate_limits"]["five_hour"]["resets_at"].as_i64();
            let seven_day_pct = v["rate_limits"]["seven_day"]["used_percentage"]
                .as_f64()
                .map(|p| p / 100.0);
            let seven_day_resets_at = v["rate_limits"]["seven_day"]["resets_at"].as_i64();

            // Compute version info once — avoids triple subprocess spawn.
            // session_v: running CC version from /proc tree; latest_v: from `claude --version`
            // stdin `version` is what this very session runs; the /proc walk is the fallback.
            let session_v = v["version"]
                .as_str()
                .filter(|s| valid_version(s))
                .map(|s| s.to_string())
                .or_else(claude_session_version);
            let latest_v = claude_latest_version();
            let update_available = update_available(session_v.as_deref(), latest_v.as_deref());

            let input = StatusInput {
                model,
                ahead_behind: None,
                context_tokens,
                reading_at_ms: None,
                stale_for_s: None,
                reading_unverified: false,
                unverified_label: None,
                stdin_had_reading: false,
                session_started_ms: None,
                process_started_ms: None,
                api_ms: None,
                own_org: None,
                own_pool: None,
                own_pool_competitors: Vec::new(),
                own_alias_label: None,
                cwd: v["cwd"]
                    .as_str()
                    .or_else(|| v["workspace"]["current_dir"].as_str())
                    .map(|s| s.to_string()),
                version: session_v.or_else(|| latest_v.clone()),
                latest_version: latest_v,
                update_available,
                context_pct,
                five_hour_pct,
                five_hour_resets_at,
                seven_day_pct,
                seven_day_resets_at,
                others: Vec::new(),
                names: Default::default(),
                mirror: None,
                mirror_no_data: false,
                band_facts: None,
                tps: None,
                branch: None,
            };
            return (input, v);
        }
    }
    (StatusInput::default(), serde_json::Value::Null)
}

/// Build the main live-context record from the raw stdin JSON and write it
/// to `<live-base>/context/<sid>.json`. Never touches rendering or exit
/// code — write failures are logged to stderr once per process (see
/// `crate::live::warn_once`-style behaviour inside `write_live_json`) and
/// otherwise swallowed here.
fn write_live_context(raw: &serde_json::Value) {
    if raw.is_null() {
        return;
    }
    let (base, _source) = crate::live::resolve_live_base();
    let context_dir = base.join("context");
    write_live_context_to(raw, &context_dir);
}

/// Build the main record from `raw` (built from the raw `serde_json::Value`,
/// not the display struct — plan §2.5) and write it to
/// `<context_dir>/<sid>.json`. Split out from `write_live_context` so tests
/// can point at an isolated directory instead of the process-cached
/// `resolve_live_base()` base.
fn write_live_context_to(raw: &serde_json::Value, context_dir: &std::path::Path) {
    let session_id = raw["session_id"].as_str().unwrap_or("");
    let sid = crate::live::sanitize_session_id(session_id);
    let record = build_main_record(raw, session_id);
    if let Err(e) = crate::live::write_live_json(context_dir, &format!("{sid}.json"), &record) {
        eprintln!("codeforge: failed to write live context file: {e}");
    }
}

/// Build the main live-context record schema (`schema_version: 1`) from the
/// raw stdin JSON. Fields are copied only when present in `raw` — never
/// invented.
fn build_main_record(raw: &serde_json::Value, session_id: &str) -> serde_json::Value {
    let mut record = serde_json::json!({
        "schema_version": 1,
        "session_id": session_id,
        "written_at": chrono::Utc::now().to_rfc3339(),
    });
    let obj = record.as_object_mut().expect("object literal");
    if let Some(v) = raw.get("version") {
        obj.insert("cc_version".to_string(), v.clone());
    }
    if let Some(model) = raw.get("model") {
        let mut m = serde_json::Map::new();
        if let Some(id) = model.get("id") {
            m.insert("id".to_string(), id.clone());
        }
        if let Some(dn) = model.get("display_name") {
            m.insert("display_name".to_string(), dn.clone());
        }
        obj.insert("model".to_string(), serde_json::Value::Object(m));
    }
    if let Some(cw) = raw.get("context_window") {
        let mut c = serde_json::Map::new();
        for key in [
            "context_window_size",
            "used_percentage",
            "total_input_tokens",
        ] {
            if let Some(v) = cw.get(key) {
                c.insert(key.to_string(), v.clone());
            }
        }
        if let Some(v) = cw.get("current_usage") {
            c.insert("current_usage".to_string(), v.clone());
        }
        obj.insert("context_window".to_string(), serde_json::Value::Object(c));
    }
    record
}

// ─── UX Pro color palette (ANSI256 → truecolor) ───────────────────────────────

type Rgb = (u8, u8, u8);

// Dark palette (on black): normal text >= 4.5:1, dim / secondary >= 3:1 (WCAG). The light
// palette is LIGHT below; every role and its bar is listed in THEME_ROLES.
const DELIM: Rgb = (0x6C, 0x6C, 0x6C); // ( ) separators, 4.0:1 (was 0x44, 2.2:1)
const DELIM_DIM: Rgb = (0x6C, 0x6C, 0x6C); // dimmed separator (ctx>80%), 3.17:1 on the pane's #1e1e1e (was 0x5C, 2.50:1 there)
const AHEAD_BEHIND: Rgb = (0x87, 0xAF, 0xD7); // 110 — git ⇡⇣ chip (soft blue)
const MODEL_C: Rgb = (0xFF, 0xD7, 0x87); // 222 — model name
const CWD_C: Rgb = (0x5F, 0xAF, 0xAF); // 73  — cwd path
const BRANCH_C: Rgb = (0x87, 0xD7, 0x87); // 114 — git branch
const BAR_LOW: Rgb = (0x87, 0xD7, 0x87); // 114 — bar <warn (default 80%)
const BAR_MID: Rgb = (0xD7, 0xAF, 0x5F); // 179 — bar warn..error (default 80-100%)
const BAR_HIGH: Rgb = (0xD7, 0x5F, 0x5F); // 167 — bar >=error (default 100%)
const BAR_EMPTY: Rgb = (0x6C, 0x6C, 0x6C); // bar ▱, 3.17:1 on the pane's #1e1e1e (B114: was 0x5C, 2.50:1 there; 256-quantized 242 #6c6c6c measured in a real capture)
const BAR_LBL: Rgb = (0x8A, 0x8A, 0x8A); // 245 — "5h" "7d" "ctx"
const REMAIN: Rgb = (0x94, 0x94, 0x94); // "4h2m", 5.47:1 on the pane's #1e1e1e (B114: was 0x88, which the real CC
                                        // quantizes to 256-colour 244 #808080 = 4.22:1 there — under the text bar.
                                        // 0x94 sits exactly on the 256 ramp (246), so true and quantized agree.
                                        // Light 0x4A is pinned by the shared-dark rule (same dark as STAT_VAL).)
const STAT_VAL: Rgb = (0x94, 0x94, 0x94); // 246 — stat numbers
const UPDATE_C: Rgb = (0xFF, 0xAF, 0x00); // 214 — amber update banner

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Theme {
    Dark,
    Light,
}

/// Contrast a role needs against its background.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Bar {
    Text, // 4.5:1
    Dim,  // 3:1
}

/// Every colour the line draws: (role, dark, light, bar). Same-hue families: model amber, branch
/// and low bar green, cwd teal, ahead/behind blue, bar green/amber/red, update amber.
/// The real CC statusline renderer rewrites truecolour to 256 before drawing, per channel
/// `round(v/51)` → cube level, drawn as the xterm value of that level (0/95/135/175/215/255);
/// all-equal channels instead go to the grey ramp `8+10·round((v-8)/10)` (measured in the
/// 2026-11-29 captures: 0x875F00 drew as #AF8700 = 3.34:1, while 118/138 greys drew exact).
/// So a light value is not the colour the user sees unless it survives: emit 51·level (0x00/33/
/// 66/99/cc/ff) and the drawn colour is exactly the intended xterm cube colour; greys must sit on
/// the ramp (…, 0x6C, 0x76, 0x8A, …) or equal a cube channel value that rounds back to itself
/// (0xAF does, 0x87 and 0x5F do not).
const THEME_ROLES: [(&str, Rgb, Rgb, Bar); 14] = [
    // The three roles sharing dark 0x6C share one light value (light_of maps by dark): 0x76 not
    // 0x8A, because the version chip is drawn in DELIM and the gate judges it as text (4.5).
    ("DELIM", DELIM, (0x76, 0x76, 0x76), Bar::Dim),
    ("DELIM_DIM", DELIM_DIM, (0x76, 0x76, 0x76), Bar::Dim),
    ("AHEAD_BEHIND", AHEAD_BEHIND, (0x00, 0x33, 0x99), Bar::Text),
    ("MODEL_C", MODEL_C, (0x66, 0x33, 0x00), Bar::Text),
    ("CWD_C", CWD_C, (0x00, 0x33, 0x33), Bar::Text),
    ("BRANCH_C", BRANCH_C, (0x00, 0x33, 0x00), Bar::Text),
    ("BAR_LOW", BAR_LOW, (0x00, 0x33, 0x00), Bar::Text),
    ("BAR_MID", BAR_MID, (0x66, 0x33, 0x00), Bar::Text),
    ("BAR_HIGH", BAR_HIGH, (0xAF, 0x00, 0x00), Bar::Text),
    ("BAR_EMPTY", BAR_EMPTY, (0x76, 0x76, 0x76), Bar::Dim),
    ("BAR_LBL", BAR_LBL, (0x76, 0x76, 0x76), Bar::Dim),
    ("REMAIN", REMAIN, (0x4A, 0x4A, 0x4A), Bar::Text),
    ("STAT_VAL", STAT_VAL, (0x4A, 0x4A, 0x4A), Bar::Text),
    ("UPDATE_C", UPDATE_C, (0x66, 0x33, 0x00), Bar::Text),
];

/// Theme, first match wins (PM 01M88BD7K5): `CODEFORGE_THEME` = light|dark (the settings switch,
/// set in Claude Code settings.json `env`), then `COLORFGBG` (last field = background index:
/// 7 or 9-15 light, 0-6 or 8 dark), then a theme field in the statusline stdin (`theme`,
/// `theme_mode`, `output_style.theme`; Claude Code sends none today), then dark.
fn detect_theme(env: impl Fn(&str) -> Option<String>, stdin: &serde_json::Value) -> Theme {
    match env("CODEFORGE_THEME")
        .map(|v| v.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("light") => return Theme::Light,
        Some("dark") => return Theme::Dark,
        _ => {}
    }
    if let Some(bg) = env("COLORFGBG").and_then(|v| {
        v.rsplit(';')
            .next()
            .and_then(|b| b.trim().parse::<u8>().ok())
    }) {
        match bg {
            7 | 9..=15 => return Theme::Light,
            0..=6 | 8 => return Theme::Dark,
            _ => {}
        }
    }
    for v in [
        &stdin["theme"],
        &stdin["theme_mode"],
        &stdin["output_style"]["theme"],
    ] {
        if let Some(t) = v.as_str().map(str::to_ascii_lowercase) {
            if t.contains("light") {
                return Theme::Light;
            }
            if t.contains("dark") {
                return Theme::Dark;
            }
        }
    }
    Theme::Dark
}

fn light_of(c: Rgb) -> Rgb {
    THEME_ROLES.iter().find(|r| r.1 == c).map_or(c, |r| r.2)
}

/// Recolour every `38;2;r;g;b` foreground of a dark-palette line for `theme`, in one pass.
fn apply_theme(line: &str, theme: Theme) -> String {
    if theme == Theme::Dark {
        return line.to_string();
    }
    const TAG: &str = "38;2;";
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find(TAG) {
        out.push_str(&rest[..i + TAG.len()]);
        rest = &rest[i + TAG.len()..];
        let end = rest
            .find(|ch: char| ch != ';' && !ch.is_ascii_digit())
            .unwrap_or(rest.len());
        let nums: Vec<&str> = rest[..end].splitn(4, ';').collect();
        let rgb: Option<Rgb> = match nums.as_slice() {
            [r, g, b, ..] => r
                .parse()
                .ok()
                .zip(g.parse().ok())
                .zip(b.parse().ok())
                .map(|((r, g), b)| (r, g, b)),
            _ => None,
        };
        if let Some(c) = rgb {
            let (r, g, b) = light_of(c);
            let used = nums[0].len() + nums[1].len() + nums[2].len() + 2;
            out.push_str(&format!("{r};{g};{b}"));
            rest = &rest[used..];
        }
    }
    out.push_str(rest);
    out
}
// Brain indicator palette (Task 13)

// ─── Color helpers ────────────────────────────────────────────────────────────
// The statusline's stdout is consumed by Claude Code's renderer (which handles
// ANSI escape codes), NOT a raw terminal — CC ALWAYS pipes it. So we colorize by
// default and gate ONLY on the standard NO_COLOR env var. We must NOT use
// tty/if_supports_color detection: a pipe is not a tty, so that strips all color
// in the real statusline (the 2026-06-24 regression this replaces). NO_COLOR
// (non-empty, per https://no-color.org) is the one switch that turns color off.
fn color_enabled() -> bool {
    no_color_allows(std::env::var_os("NO_COLOR").as_deref())
}

/// The NO_COLOR switch as a pure judgement (B46): a non-empty value turns color
/// off (https://no-color.org); unset or empty keeps it on. Never a tty gate.
fn no_color_allows(v: Option<&std::ffi::OsStr>) -> bool {
    v.is_none_or(|v| v.is_empty())
}

/// The paint core, pure over its `on` switch: the call sites pass
/// `color_enabled()`, tests pass the switch directly (B46). `on == true` must
/// emit ANSI even when stdout is a pipe — CC always pipes the statusline
/// (the 2026-06-24 regression this structure encodes: no tty detection here).
fn paint(s: &str, (r, g, b): Rgb, bold: bool, on: bool) -> String {
    if !on {
        return s.to_string();
    }
    if bold {
        format!("{}", s.truecolor(r, g, b).bold())
    } else {
        format!("{}", s.truecolor(r, g, b))
    }
}

fn tc(s: &str, rgb: Rgb) -> String {
    paint(s, rgb, false, color_enabled())
}

fn tc_bold(s: &str, rgb: Rgb) -> String {
    paint(s, rgb, true, color_enabled())
}

fn tcs(s: String, rgb: Rgb) -> String {
    paint(&s, rgb, false, color_enabled())
}

fn fmt_pct(pct: f64, contract: &Contract) -> String {
    let p = pct.max(0.0) * 100.0;
    let n = match contract.round {
        RoundMode::Floor => (p + 1e-9).floor() as i64,
        RoundMode::Round => p.round() as i64,
    };
    format!("{n}%")
}

fn bar_rgb(pct: f64, contract: &Contract) -> Rgb {
    let p = pct * 100.0;
    if p < contract.quota_warn_pct {
        BAR_LOW
    } else if p < contract.quota_error_pct {
        BAR_MID
    } else {
        BAR_HIGH
    }
}

/// Colored progress bar (filled=semantic, empty=dim 236)
fn colored_bar(pct: f64, width: usize, contract: &Contract) -> String {
    let filled = ((pct.clamp(0.0, 1.0) * width as f64) as usize).min(width);
    let empty = width.saturating_sub(filled);
    format!(
        "{}{}",
        tcs(contract.bar_on.repeat(filled), bar_rgb(pct, contract)),
        tcs(contract.bar_off.repeat(empty), BAR_EMPTY)
    )
}

/// Visible column width (handles wide chars: CJK=2col, ASCII/▰▱=1col)
/// Use this for calculating layout, NOT str.len() or chars().count()
fn vis(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Shorten path keeping tail, using column width (~/projects/very/long → …/very/long)
fn shorten_path(path: &str, max_cols: usize) -> String {
    if max_cols == 0 {
        return "…".to_string();
    }
    if vis(path) <= max_cols {
        return path.to_string();
    }
    // Walk from end, collect chars until we've used max_cols-1 columns
    let mut cols = 0usize;
    let tail: String = path
        .chars()
        .rev()
        .take_while(|c| {
            let w = UnicodeWidthStr::width(c.encode_utf8(&mut [0u8; 4]));
            if cols + w > max_cols - 1 {
                return false;
            }
            cols += w;
            true
        })
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("…{}", tail)
}

/// Shorten string keeping head, using column width
fn shorten_str(s: &str, max_cols: usize) -> String {
    if max_cols == 0 {
        return "…".to_string();
    }
    if vis(s) <= max_cols {
        return s.to_string();
    }
    let mut cols = 0usize;
    let head: String = s
        .chars()
        .take_while(|c| {
            let w = UnicodeWidthStr::width(c.encode_utf8(&mut [0u8; 4]));
            if cols + w > max_cols - 1 {
                return false;
            }
            cols += w;
            true
        })
        .collect();
    format!("{}…", head)
}

fn to_home_rel(path: &str) -> String {
    if let Some(home) = dirs::home_dir() {
        let h = home.to_string_lossy();
        if let Some(rest) = path.strip_prefix(h.as_ref()) {
            return format!("~{}", rest);
        }
    }
    path.to_string()
}

/// Strip ANSI/VT escape sequences from a string for visible-width measurement.
/// Handles CSI sequences (ESC [ ... <final>) where final byte is 0x40–0x7E,
/// covering SGR (colors/bold), cursor movement, erase, etc.
/// Note: OSC sequences (ESC ] ... BEL/ST) are not produced by owo_colors and
/// are not handled here — callers must only pass owo_colors output.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next(); // consume '['
                          // Consume until ANSI CSI final byte (0x40–0x7E = '@'–'~')
            for c2 in chars.by_ref() {
                if ('\x40'..='\x7e').contains(&c2) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Visible column width of an ANSI string (excludes escape codes)
fn ansi_vis(s: &str) -> usize {
    vis(&strip_ansi(s))
}

/// True when this session's own usage bars already draw the yellow (`BAR_MID`),
/// so the other accounts must not add a second one.
fn own_bars_yellow(data: &StatusInput, contract: &Contract) -> bool {
    [data.five_hour_pct, data.seven_day_pct, data.context_pct]
        .into_iter()
        .flatten()
        .any(|p| bar_rgb(p, contract) == BAR_MID)
}

fn fmt_remaining(resets_at: i64) -> String {
    fmt_remaining_at(resets_at, chrono::Utc::now().timestamp())
}

/// `resets_at` epoch as a readable local clock (`HH:MM`) — the 5h column on
/// narrow rows, where a relative countdown alone reads as "no data" next to
/// the omitted account segment (fleet 01MAPKT87EARR3KBBSBAEJA2WA).
fn fmt_reset_clock(resets_at: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(resets_at, 0)
        .single()
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_else(|| fmt_remaining(resets_at))
}

fn fmt_remaining_at(resets_at: i64, now_s: i64) -> String {
    let secs = (resets_at - now_s).max(0) as u64;
    if secs >= 86400 {
        format!("{}d{}h", secs / 86400, (secs % 86400) / 3600)
    } else if secs >= 3600 {
        format!("{}h{}m", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("{}m", secs / 60)
    }
}

/// Extract Claude version from a binary path like:
///   /home/user/.local/share/claude/versions/2.1.107
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // only the Linux /proc walk calls it
fn extract_claude_ver(path: &str) -> Option<String> {
    let after = path.split("/versions/").nth(1)?;
    let ver = after.split('/').next()?;
    if valid_version(ver) {
        Some(ver.to_string())
    } else {
        None
    }
}

/// Walk up the /proc process tree to find the Claude Code binary version.
/// Claude Code uses a symlink model: ~/.local/share/claude/versions/X.Y.Z
/// The running session's ancestor process has that path as its exe.
#[cfg(target_os = "linux")]
fn claude_session_version() -> Option<String> {
    fn ppid(pid: u32) -> Option<u32> {
        let s = std::fs::read_to_string(format!("/proc/{}/status", pid)).ok()?;
        s.lines()
            .find(|l| l.starts_with("PPid:\t"))
            .and_then(|l| l.split('\t').nth(1)?.trim().parse().ok())
    }
    let mut pid = std::process::id();
    for _ in 0..10 {
        pid = ppid(pid)?;
        if pid <= 1 {
            break;
        }
        if let Ok(exe) = std::fs::read_link(format!("/proc/{}/exe", pid)) {
            if let Some(ver) = extract_claude_ver(&exe.to_string_lossy()) {
                return Some(ver);
            }
        }
    }
    None
}

#[cfg(not(target_os = "linux"))]
fn claude_session_version() -> Option<String> {
    None
}

/// The whole string is `^[0-9]+(\.[0-9]+)*([-+][0-9A-Za-z.+-]*)?$`: no whitespace, newline or
/// escape can reach the one-line chip.
fn valid_version(v: &str) -> bool {
    let (core, tail) = match v.find(['-', '+']) {
        Some(i) => (&v[..i], Some(&v[i + 1..])),
        None => (v, None),
    };
    !core.is_empty()
        && core
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && tail.is_none_or(|t| {
            t.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
        })
}

/// Numeric dotted-version key; a non-numeric part (e.g. a `-beta` suffix) reads as 0.
fn version_key(v: &str) -> Vec<u64> {
    v.split('.')
        .map(|p| {
            p.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap_or(0)
        })
        .collect()
}

/// An update is available only when the installed latest is numerically newer than the running one.
fn update_available(running: Option<&str>, latest: Option<&str>) -> bool {
    matches!((running, latest), (Some(r), Some(l)) if version_newer(l, r))
}

/// `a` is strictly newer than `b`, compared numerically (not as strings).
fn version_newer(a: &str, b: &str) -> bool {
    version_key(a) > version_key(b)
}

/// Highest semver directory name under `<dir>` (Claude Code keeps every installed version there).
fn highest_installed_version(dir: &std::path::Path) -> Option<String> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| valid_version(n))
        .max_by_key(|n| version_key(n))
}

/// Latest installed Claude version: the highest dir in `~/.local/share/claude/versions`,
/// else `claude --version` (output "2.1.107 (Claude Code)").
fn claude_latest_version() -> Option<String> {
    if let Some(home) = std::env::var_os("HOME") {
        let dir = std::path::Path::new(&home).join(".local/share/claude/versions");
        if let Some(v) = highest_installed_version(&dir) {
            return Some(v);
        }
    }
    std::process::Command::new("claude")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| {
            let t = s.trim();
            // strip_prefix/strip_suffix: one-shot match, unlike trim_*_matches which repeats
            let t = t.strip_prefix("claude ").unwrap_or(t);
            let t = t.strip_suffix(" (Claude Code)").unwrap_or(t);
            t.to_string()
        })
        .filter(|s| valid_version(s))
}

fn git_branch() -> Option<String> {
    std::process::Command::new("git")
        .args(["branch", "--show-current"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Local ahead / behind counts vs upstream. Returns (ahead, behind).
/// `None` means no upstream is set, no git repo, or the command failed —
/// caller renders nothing in that case. Powerlevel10k-style indicator.
fn git_ahead_behind() -> Option<(u32, u32)> {
    let out = std::process::Command::new("git")
        .args(["rev-list", "--count", "--left-right", "@{u}...HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let mut parts = s.split_whitespace();
    let behind: u32 = parts.next()?.parse().ok()?;
    let ahead: u32 = parts.next()?.parse().ok()?;
    Some((ahead, behind))
}

/// Powerlevel10k-style `⇡N⇣M` chip. Empty string when in sync (or unknown).
fn fmt_ahead_behind(ab: Option<(u32, u32)>) -> String {
    match ab {
        Some((0, 0)) | None => String::new(),
        Some((a, 0)) => format!("⇡{}", a),
        Some((0, b)) => format!("⇣{}", b),
        Some((a, b)) => format!("⇡{}⇣{}", a, b),
    }
}

fn current_dir_short() -> Option<String> {
    let cwd = std::env::current_dir().ok()?;
    let home = dirs::home_dir()?;
    let path = if let Ok(rel) = cwd.strip_prefix(&home) {
        format!("~/{}", rel.display())
    } else {
        cwd.display().to_string()
    };
    Some(shorten_path(&path, 25))
}

// ─── Usage segment builder ────────────────────────────────────────────────────

/// Usage segment WITHOUT ▏▕ wrappers — for box layout row 1
fn usage_bare(label: &str, pct: f64, remain: Option<String>, contract: &Contract) -> String {
    let bar = colored_bar(pct, 6, contract);
    let pct_num = fmt_pct(pct, contract);
    let (r, g, b) = bar_rgb(pct, contract);
    let remain_part = match &remain {
        Some(s) => format!(" {}", tc(s, REMAIN)),
        None => String::new(),
    };
    format!(
        "{} {} {}{}",
        tc(label, BAR_LBL),
        bar,
        tc(&pct_num, (r, g, b)),
        remain_part,
    )
}

/// Age as minutes under an hour, else hours.
fn fmt_age(age_s: i64) -> String {
    if age_s < 3600 {
        format!("{}分鐘", (age_s / 60).max(1))
    } else {
        format!("{}小時", age_s / 3600)
    }
}

/// A last-known bar of a stale reading: all dim, no countdown; a window past its reset time
/// shows a dash instead of a percentage.
fn usage_stale(
    label: &str,
    pct: f64,
    resets_at: Option<i64>,
    now_s: i64,
    contract: &Contract,
) -> String {
    if resets_at.is_some_and(|at| at <= now_s) {
        return format!("{} {}", tc(label, REMAIN), tc("─", REMAIN));
    }
    let bar = strip_ansi(&colored_bar(pct, 6, contract));
    let text = format!("{label} {bar} {}", fmt_pct(pct, contract));
    tc(&text, REMAIN)
}

// ─── Position-based renderer ──────────────────────────────────────────────────

fn band_facts_pieces(facts: &BandFacts) -> Vec<(String, usize)> {
    let mut pieces = Vec::new();
    if facts.live_dispatches > 0 {
        let s = format!("◉ {}", facts.live_dispatches);
        pieces.push((tc(&s, AHEAD_BEHIND), vis(&s)));
    }
    if let Some(pos) = &facts.position {
        pieces.push((tc(pos, STAT_VAL), vis(pos)));
    }
    if let Some(unit) = &facts.unit {
        pieces.push((tc(unit, BAR_LBL), vis(unit)));
    }
    if let Some(round) = facts.review_round {
        let s = format!("↺ R{round}");
        pieces.push((tc(&s, BAR_LBL), vis(&s)));
    }
    if facts.decisions_open > 0 {
        let s = format!("⬥ {}", facts.decisions_open);
        pieces.push((tc_bold(&s, BAR_LBL), vis(&s)));
    }
    if let Some(usd) = facts.usd {
        let dollars = format!("${}", (usd + 1e-9).floor() as u64);
        if let Some(cap) = facts.cap_usd.filter(|c| *c > 0.0) {
            let pct = usd / cap;
            let rgb = bar_rgb(pct, &facts.contract);
            let bar = colored_bar(pct, 5, &facts.contract);
            let styled = format!("{} {}", tc(&dollars, rgb), bar);
            let w = ansi_vis(&styled);
            pieces.push((styled, w));
        } else {
            pieces.push((tc(&dollars, BAR_LBL), vis(&dollars)));
        }
    }
    pieces
}

fn fit_band_facts(pieces: &[(String, usize)], avail: usize) -> (String, usize) {
    let mut out = String::new();
    let mut used = 0usize;
    for (styled, w) in pieces {
        let need = 2 + *w;
        if used + need > avail {
            break;
        }
        out.push_str("  ");
        out.push_str(styled);
        used += need;
    }
    (out, used)
}

/// The own bars after the quota merge. With both stdin windows present the bars show the
/// process's own reading; when exactly one account's file matches both reset times (`matched`),
/// each window shows the larger of the own value and that file's value for the SAME window
/// (reset times under `SAME_WINDOW_S` apart). A window past its reset is another window: the file's
/// old high value never holds the new low one up. No unique account: the own value only.
/// Without stdin limits the merge's disk render stays as it was.
fn apply_own_reading(
    data: &mut StatusInput,
    stdin: (Option<f64>, Option<i64>, Option<f64>, Option<i64>),
    matched: Option<&crate::usage::quota::Snapshot>,
) {
    use crate::usage::quota::floor_in_window;
    let (f_pct, f_at, s_pct, s_at) = stdin;
    // Both windows come from one source: once stdin carries either, a window it lacks stays
    // empty rather than being filled from a file that may be another account's (PM 01M9EA0ZHZ).
    if (f_pct.is_some() && f_at.is_some()) || (s_pct.is_some() && s_at.is_some()) {
        data.five_hour_pct = None;
        data.five_hour_resets_at = None;
        data.seven_day_pct = None;
        data.seven_day_resets_at = None;
    }
    if let (Some(p), Some(at)) = (f_pct, f_at) {
        data.five_hour_pct = Some(floor_in_window(
            p,
            at,
            matched.and_then(|m| m.five_hour.as_ref()),
        ));
        data.five_hour_resets_at = Some(at);
    }
    if let (Some(p), Some(at)) = (s_pct, s_at) {
        data.seven_day_pct = Some(floor_in_window(
            p,
            at,
            matched.and_then(|m| m.seven_day.as_ref()),
        ));
        data.seven_day_resets_at = Some(at);
    }
}

/// An idle seat re-sends the reading of its last call; once that window's reset time has passed
/// and another session of the same login has filed a live window, the bars take the file's
/// window instead of the idle seat's dead one (the merge already refused to let the dead window
/// replace the live one). A window that has not passed is never replaced.
fn adopt_fresher_disk_windows(
    data: &mut StatusInput,
    disk: (Option<f64>, Option<i64>, Option<f64>, Option<i64>),
    now_s: i64,
) {
    let dead = |at: Option<i64>| at.is_some_and(|at| at <= now_s);
    let live = |at: Option<i64>| at.is_some_and(|at| at > now_s);
    if dead(data.five_hour_resets_at) && live(disk.1) {
        data.five_hour_pct = disk.0;
        data.five_hour_resets_at = disk.1;
    }
    if dead(data.seven_day_resets_at) && live(disk.3) {
        data.seven_day_pct = disk.2;
        data.seven_day_resets_at = disk.3;
    }
}

type StdinReading = (Option<f64>, Option<i64>, Option<f64>, Option<i64>);

/// A window past its reset is unknown. A token seat has no file to take a newer one from.
fn drop_ended_windows(data: &mut StatusInput, now_s: i64) {
    if data.five_hour_resets_at.is_some_and(|at| at <= now_s) {
        (data.five_hour_pct, data.five_hour_resets_at) = (None, None);
    }
    if data.seven_day_resets_at.is_some_and(|at| at <= now_s) {
        (data.seven_day_pct, data.seven_day_resets_at) = (None, None);
    }
}

/// The bars this row draws: the process's own stdin reading, then the login file's live window
/// where the own one has ended. An unverified reading never borrows from that file (it is
/// another account's, as far as this run knows): its ended windows are dropped instead.
fn settle_own_bars(
    data: &mut StatusInput,
    stdin: StdinReading,
    matched: Option<&crate::usage::quota::Snapshot>,
    disk: StdinReading,
    now_s: i64,
) {
    if !data.reading_unverified {
        apply_own_reading(data, stdin, matched);
        adopt_fresher_disk_windows(data, disk, now_s);
        return;
    }
    let live = |pct: Option<f64>, at: Option<i64>| match (pct, at) {
        (Some(p), Some(at)) if at > now_s => (Some(p), Some(at)),
        _ => (None, None),
    };
    (data.five_hour_pct, data.five_hour_resets_at) = live(stdin.0, stdin.1);
    (data.seven_day_pct, data.seven_day_resets_at) = live(stdin.2, stdin.3);
}

/// A reading older than this is shown as expired instead of as a percentage.
const STALE_AFTER_S: i64 = 2 * 3600;

fn newest_seen_ms(
    five: Option<&crate::usage::quota::Window>,
    seven: Option<&crate::usage::quota::Window>,
) -> Option<i64> {
    [five, seven]
        .into_iter()
        .filter_map(|w| w.and_then(|w| w.seen.as_ref()).map(|s| s.at_ms))
        .max()
}

/// The newest time any quota file saw one of these windows with this same percentage.
fn filed_at_ms(
    snaps: &[crate::usage::quota::Snapshot],
    mine: [Option<&crate::usage::quota::Window>; 2],
) -> Option<i64> {
    snaps
        .iter()
        .flat_map(|s| [s.five_hour.as_ref(), s.seven_day.as_ref()])
        .flatten()
        .filter(|f| {
            mine.iter().flatten().any(|m| {
                (m.resets_at - f.resets_at).abs() < crate::usage::quota::SAME_WINDOW_S
                    && (m.pct - f.pct).abs() < 0.005
            })
        })
        .filter_map(|f| f.seen.as_ref().map(|s| s.at_ms))
        .max()
}

/// Seconds since the newest reading behind the bars (this session's own, or the matched
/// account file's), when that is over [`STALE_AFTER_S`]. No known time is not called stale.
fn stale_for_s(
    own_at_ms: Option<i64>,
    matched: Option<&crate::usage::quota::Snapshot>,
    now_ms: i64,
) -> Option<i64> {
    let file = matched.and_then(|m| {
        newest_seen_ms(m.five_hour.as_ref(), m.seven_day.as_ref())
            .into_iter()
            .chain(m.observed_at_ms)
            .max()
    });
    let newest = own_at_ms.into_iter().chain(file).max()?;
    Some((now_ms - newest) / 1000).filter(|age| *age > STALE_AFTER_S)
}

/// [`stale_for_s`] for this row. An unverified row draws only what this process was just sent, in
/// windows still live, so the age of an account file that happens to share its reset times says
/// nothing about it (it would hide the numbers again).
fn row_stale_for_s(
    data: &StatusInput,
    matched: Option<&crate::usage::quota::Snapshot>,
    now_ms: i64,
) -> Option<i64> {
    if data.reading_unverified {
        return None;
    }
    stale_for_s(data.reading_at_ms, matched, now_ms)
}

/// The statusline: exactly one line, never the pet (operator via PM 01M7MEY1).
/// Identity left (model ── cwd ⇡⇣ branch [band-facts]), usage then version right. When it
/// does not fit, band-facts shrink first, then the version goes, then the line is cut at
/// `width` columns; it never wraps into a second row.
/// The own bars carry the pool name only when another pool is on the same row: the
/// hint chips name their account ("personal 7d 77% …") but the bars did not, so one
/// row read as one account (operator via PM, fleet 01M8VXD1…). The name is the login
/// identity's display org — the same rendering the snapshot chips use. An override
/// lane (org None) stays unlabeled, and so do bars with no segments (`─`).
///
/// The login file's org is disk state: a token-injected seat or a `/login` inside the
/// session leaves it pointing at the wrong pool, and fleet's seat-pool name had the same
/// flaw (PM 01M9D99VZ2, fleet 01M9CR5GEN…). So the name comes from the reset times the
/// process itself reported (`own_pool`, `quota::matched_account`, PM 01M9DHV1PE rule A):
/// both must match exactly one account file. When they do not, the login org is shown
/// with a warning mark (`cookys⚠`) if it is known; only a missing org stays unconfirmed.
const POOL_UNCONFIRMED: &str = "池名待確認";

/// Trailing warn mark on the org-fallback pool label: the pool could not be
/// confirmed, so the login org is shown with this mark (`cookys⚠`). It sits at
/// the END of the label, so anything that shortens the label must reserve its
/// columns before shrinking the name (fleet 01MAPKT87EARR3KBBSBAEJA2WA).
const POOL_WARN_MARK: &str = "⚠";

/// Drawn in the account-name slot when a token lane's alias is not verified.
const ACCOUNT_UNVERIFIED: &str = "帳號未核對";
/// Drawn in the account-name slot when a reading contradicts the alias file.
const READING_CONFLICT_LABEL: &str = "讀數矛盾";
/// Drawn in the account-name slot when the login itself is not verified.
const LOGIN_UNVERIFIED: &str = "登入待核對";
/// Drawn in the account-name slot when a no-org reading meets a known-org book.
const NO_ORG_ID_LABEL: &str = "缺組織碼";
/// Drawn when no live window remains but stdin carried a reading.
const READING_EXPIRED_LABEL: &str = "讀數已過期";
/// Drawn when no live window remains and stdin carried no reading.
const NO_READING_LABEL: &str = "未收到讀數";
const NO_PCT_SOURCE: &str = "無百分比來源";

/// The sanitized session id as a pool tie-breaker; an empty raw id sanitizes to "unknown",
/// which names no session and must not break a tie.
fn tie_break_session(session: &str) -> Option<&str> {
    (session != "unknown").then_some(session)
}

/// Test seam: quota tests cannot build [`StatusInput`], so they ask for the same label
/// the statusline would print for this `(own_pool, own_org)` pair.
#[cfg(test)]
pub(crate) fn pool_label_for(own_pool: Option<&str>, own_org: Option<&str>) -> String {
    let data = StatusInput {
        own_pool: own_pool.map(str::to_string),
        own_org: own_org.map(str::to_string),
        ..Default::default()
    };
    own_pool_label(&data).into_owned()
}

/// Render a 6-digit hex suffix in `budget` (4–5) columns so it stays distinct
/// from every competitor suffix. A fixed head…tail split collides whenever
/// two suffixes differ only in the dropped middle digits, and letting each
/// label pick its own pattern can collide too — one label's head can equal
/// another's tail — so the whole competing set is assigned renders together.
fn distinct_suffix_render(hex: &str, budget: usize, competitors: &[String]) -> String {
    // (head_len, tail_len, separator): every split that fits `budget`,
    // with and without the separator, so a suffix has many distinct renders
    let patterns: &[(usize, usize, &str)] = match budget {
        4 => &[
            (3, 0, ""),
            (0, 3, ""),
            (1, 2, "…"),
            (2, 1, "…"),
            (3, 0, "…"),
            (0, 3, "…"),
            (1, 1, "…"),
            (2, 0, "…"),
            (0, 2, "…"),
            (1, 0, "…"),
            (0, 1, "…"),
        ],
        _ => &[
            (4, 0, ""),
            (0, 4, ""),
            (1, 3, "…"),
            (2, 2, "…"),
            (3, 1, "…"),
            (4, 0, "…"),
            (0, 4, "…"),
            (1, 2, "…"),
            (2, 1, "…"),
            (3, 0, "…"),
            (0, 3, "…"),
            (1, 1, "…"),
            (2, 0, "…"),
            (0, 2, "…"),
            (1, 0, "…"),
            (0, 1, "…"),
        ],
    };
    let render = |s: &str, (head, tail, sep): &(usize, usize, &str)| -> String {
        let head_part = &s[..*head];
        let tail_part = if *tail == 0 { "" } else { &s[s.len() - tail..] };
        if sep.is_empty() {
            format!("{head_part}{tail_part}")
        } else {
            format!("{head_part}{sep}{tail_part}")
        }
    };
    let mut set: Vec<&str> = std::iter::once(hex)
        .chain(
            competitors
                .iter()
                .map(String::as_str)
                .filter(|c| c.len() == 6 && c.chars().all(|ch| ch.is_ascii_hexdigit())),
        )
        .collect();
    set.sort_unstable();
    set.dedup();
    // Assign each suffix the first pattern-render not already taken, in
    // sorted order: every account sees the same set, so all agree on the
    // assignment, and no two accounts render the same label even when no
    // single pattern separates the whole set. If every pattern is taken,
    // the sorted position is still distinct by construction.
    let mut used: Vec<String> = Vec::new();
    let mut assigned = String::new();
    for (pos, s) in set.iter().enumerate() {
        let mut pick: Option<String> = None;
        for pattern in patterns {
            let r = render(s, pattern);
            if !used.contains(&r) {
                pick = Some(r);
                break;
            }
        }
        let r = pick.unwrap_or_else(|| {
            let fb = format!("…{pos}");
            fb.chars()
                .skip(fb.chars().count().saturating_sub(budget))
                .collect()
        });
        if *s == hex {
            assigned = r.clone();
        }
        used.push(r);
    }
    assigned
}

fn own_pool_label(data: &StatusInput) -> std::borrow::Cow<'_, str> {
    if data.reading_unverified {
        // the login's name would claim numbers that may be another account's
        std::borrow::Cow::Borrowed(data.unverified_label.unwrap_or(POOL_UNCONFIRMED))
    } else if let Some(pool) = data.own_pool.as_deref() {
        std::borrow::Cow::Borrowed(pool)
    } else if let Some(org) = data.own_org.as_deref() {
        std::borrow::Cow::Owned(format!("{org}{POOL_WARN_MARK}"))
    } else if let Some(label) = data.own_alias_label.as_deref() {
        std::borrow::Cow::Borrowed(label)
    } else {
        std::borrow::Cow::Borrowed(POOL_UNCONFIRMED)
    }
}

/// The display name for a matched account: when two accounts share the name
/// `personal`, the row needs the account's last six digits to tell them apart
/// (four collide too easily between distinct aliases); if even those collide,
/// the whole alias is the only thing that still tells them apart.
fn personal_label(org: &str, alias: &str, collide: bool) -> String {
    if collide {
        return alias.to_string();
    }
    let last6: String = alias
        .chars()
        .rev()
        .take(6)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{org}-{last6}")
}

/// Env var naming the local pool alias table (TSV: pool name, token file, account alias).
const POOL_ALIAS_ENV: &str = "CODEFORGE_POOL_ALIAS_FILE";

/// The pool name the local alias table gives `alias` (third column), `None` when the table is
/// unset, missing, unreadable or has no such row. Only columns 1 and 3 are used; column 2 (a
/// token file path) is never opened. Lines starting with `#` and blank lines are skipped.
fn pool_name_from_table(text: &str, alias: &str) -> Option<String> {
    crate::usage::seat_pool::pool_name_for_alias(text, alias)
}

/// Table name for `alias`, or the alias itself; never fails and never blocks.
fn pool_label_for_alias(alias: &str) -> String {
    let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    let path = crate::usage::seat_pool::pool_alias_table_path(
        std::env::var(POOL_ALIAS_ENV).ok().as_deref(),
        &home,
    );
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| pool_name_from_table(&t, alias))
        .unwrap_or_else(|| alias.to_string())
}

fn render_line<W: Write>(out: &mut W, data: &StatusInput, width: usize) -> Result<()> {
    let default_contract = Contract::default();
    let contract = data
        .band_facts
        .as_ref()
        .map_or(&default_contract, |f| &f.contract);
    let facts_pieces = data
        .band_facts
        .as_ref()
        .map(band_facts_pieces)
        .unwrap_or_default();

    // One line: identity left (model ── cwd ⇡⇣ branch [band-facts]), then the band facts, the
    // usage bars pinned flush right, and the version last (operator via PM 01M8VVB0A9). Width
    // budget, in the order things give way: the version (dropped whole), the quota hints (a
    // narrower form), the band facts; cwd and branch shrink so the bars keep their room; the
    // line is cut only as the last resort.
    let dimmed = data.context_pct.is_some_and(|p| p > 0.8);
    let delim_c = if dimmed { DELIM_DIM } else { DELIM };

    let (model_text, model_vis) = render_model(&data.model, MODEL_C);

    let cwd_raw = data
        .cwd
        .clone()
        .or_else(current_dir_short)
        .unwrap_or_else(|| "~".to_string());
    let cwd_home = to_home_rel(&cwd_raw);

    let branch_full = data
        .branch
        .clone()
        .or_else(git_branch)
        .unwrap_or_else(|| "—".to_string());
    let ab_str = fmt_ahead_behind(data.ahead_behind.or_else(git_ahead_behind));
    // ab_part carries ONLY its leading space.
    // The space BEFORE branch is always written explicitly so cwd and branch
    // can't glue together when ab_part is empty (no-upstream case).
    let (ab_part, ab_vis) = if ab_str.is_empty() {
        (String::new(), 0)
    } else {
        (format!(" {}", tc(&ab_str, AHEAD_BEHIND)), 1 + vis(&ab_str))
    };

    let (full_ver_str, full_ver_vis) = render_version(data, delim_c, true);
    let (plain_ver_str, plain_ver_vis) = render_version(data, delim_c, false);

    // Usage bars (5h / 7d / ctx), built first: they reserve their room before cwd and branch.
    let mut usage_parts: Vec<String> = Vec::new();
    // A stale reading keeps its last-known bars, dimmed, behind an age tag; a window whose reset
    // time has already passed is another window now, so it shows no percentage.
    let now_s = chrono::Utc::now().timestamp();
    if let Some(age) = data.stale_for_s {
        usage_parts.push(tc(&format!("讀數過期 {}前", fmt_age(age)), REMAIN));
    }
    // no bar left although something was (or should have been) read: say why
    if (data.reading_unverified || data.stdin_had_reading)
        && data.five_hour_pct.is_none()
        && data.seven_day_pct.is_none()
    {
        let label = if data.stdin_had_reading {
            READING_EXPIRED_LABEL
        } else {
            NO_READING_LABEL
        };
        usage_parts.push(tc(label, REMAIN));
    }
    for (label, pct, at) in [
        ("5h", data.five_hour_pct, data.five_hour_resets_at),
        ("7d", data.seven_day_pct, data.seven_day_resets_at),
    ] {
        let Some(pct) = pct else {
            continue;
        };
        if data.stale_for_s.is_some() {
            usage_parts.push(usage_stale(label, pct, at, now_s, contract));
        } else if label == "5h" && width <= 80 && at.is_some() {
            // Narrow rows: both 5h columns — pct and resets_at as a readable
            // clock — instead of the relative countdown (fleet
            // 01MAPKT87EARR3KBBSBAEJA2WA). Wider rows keep `usage_bare`.
            usage_parts.push(usage_bare(
                label,
                pct,
                at.map(|a| format!("@{}", fmt_reset_clock(a))),
                contract,
            ));
        } else {
            usage_parts.push(usage_bare(label, pct, at.map(fmt_remaining), contract));
        }
    }
    // A session that has had a reply (ctx above zero) but no `rate_limits` has no percentage
    // source: say so, with the token count, so an empty row is not read as 0% (PM 01M9E32YHC).
    // Before the first reply the limits are merely not in yet, and nothing is claimed.
    if usage_parts.is_empty() && data.context_pct.is_some_and(|p| p > 0.0) {
        let tokens = data
            .context_tokens
            .map(|t| format!(" {}k tok", t / 1000))
            .unwrap_or_default();
        usage_parts.push(tc(&format!("{NO_PCT_SOURCE}{tokens}"), REMAIN));
    }
    if let Some(pct) = data.context_pct {
        usage_parts.push(usage_bare("ctx", pct, None, contract));
    }
    let build_bars = |parts: &[String]| {
        if parts.is_empty() {
            tc("─", delim_c)
        } else {
            // every row names its own pool, or says it cannot (PM 01M9DNGRZV): the operator tells
            // "this pool for sure" from "unknown" at a glance. The pool name is the
            // first thing to give way when the row is tight: truncate it (with …)
            // before the usage parts are built, so the final tail cut never
            // reaches the 5h pct / @HH:MM columns (fleet 01MAPKT87E).
            // Truncate only when the first usage part (the 5h pct / @HH:MM
            // columns at narrow widths) would itself be cut: reserve the
            // left block at its shrinkable minimum (cwd <=10, branch <=4, or
            // their actual length when shorter) plus the space after the
            // pool, and give the pool only what remains before that part.
            let reserve_left =
                1 + model_vis + 4 + vis(&cwd_home).min(10) + ab_vis + 1 + vis(&branch_full).min(4);
            let pool_budget = width.saturating_sub(reserve_left + 2 + 1 + ansi_vis(&parts[0]));
            let pool = own_pool_label(data);
            let pool_display = if vis(&pool) > pool_budget {
                // The org fallback ends the label with the warn mark (`⚠`);
                // shorten_str keeps the head and cuts the tail, so it would
                // clip that mark. Reserve the mark's columns first, shrink
                // only the name, and the `⚠` stays at the end.
                match pool.strip_suffix(POOL_WARN_MARK) {
                    Some(name) => format!(
                        "{}{}",
                        shorten_str(name, pool_budget.saturating_sub(vis(POOL_WARN_MARK))),
                        POOL_WARN_MARK
                    ),
                    // `personal-XXXX` carries its disambiguating suffix at the tail;
                    // keep it and shrink only the head, as with the warn mark — but
                    // only when the budget holds the suffix at all.
                    None if pool_budget >= 8
                        && pool.starts_with("personal-")
                        && pool.rsplit_once('-').is_some_and(|(_, s)| s.len() == 6) =>
                    {
                        let (head, suffix) = pool.rsplit_once('-').unwrap();
                        format!(
                            "{}-{}",
                            shorten_str(head, pool_budget.saturating_sub(7)),
                            suffix
                        )
                    }
                    // Six columns: the suffix alone still tells the two apart.
                    None if pool_budget >= 6
                        && pool.starts_with("personal-")
                        && pool.rsplit_once('-').is_some_and(|(_, s)| {
                            s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit())
                        }) =>
                    {
                        pool.rsplit_once('-').unwrap().1.to_string()
                    }
                    // Four or five columns: keep digits that separate this
                    // suffix from the other `personal` accounts, so values
                    // differing only in the last digit — or only in a middle
                    // one — still render differently.
                    None if pool_budget >= 4
                        && pool.starts_with("personal-")
                        && pool.rsplit_once('-').is_some_and(|(_, s)| {
                            s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit())
                        }) =>
                    {
                        let hex = pool.rsplit_once('-').unwrap().1;
                        distinct_suffix_render(hex, pool_budget, &data.own_pool_competitors)
                    }
                    // A full-alias fallback (`acct-XXXXXXXX`) truncated from the right
                    // loses its identity at narrow widths; keep head and tail digits.
                    // The suffix is only trusted as ASCII hex: slicing bytes of a
                    // multibyte pool name would panic.
                    None if pool_budget >= 6
                        && pool.starts_with("acct-")
                        && pool.rsplit_once('-').is_some_and(|(_, s)| {
                            s.len() == 8 && s.chars().all(|c| c.is_ascii_hexdigit())
                        }) =>
                    {
                        let hex = pool.rsplit_once('-').unwrap().1;
                        if pool_budget >= 8 {
                            hex.to_string()
                        } else {
                            let head_n = (pool_budget / 2).clamp(1, 4);
                            let tail_n = pool_budget - head_n - 1;
                            format!("{}…{}", &hex[..head_n], &hex[hex.len() - tail_n..])
                        }
                    }
                    // Four or five columns: head and tail digits, so a last-six
                    // collision still renders differently.
                    None if pool_budget >= 4
                        && pool.starts_with("acct-")
                        && pool.rsplit_once('-').is_some_and(|(_, s)| {
                            s.len() == 8 && s.chars().all(|c| c.is_ascii_hexdigit())
                        }) =>
                    {
                        let hex = pool.rsplit_once('-').unwrap().1;
                        let head_n = (pool_budget / 2).clamp(1, 4);
                        let tail_n = pool_budget - head_n - 1;
                        format!("{}…{}", &hex[..head_n], &hex[hex.len() - tail_n..])
                    }
                    None => shorten_str(&pool, pool_budget),
                }
            } else {
                pool.into_owned()
            };
            format!("{} {}", tc(&pool_display, REMAIN), parts.join("   "))
        }
    };
    let mut usage_bars = build_bars(&usage_parts);
    // No 5h window anywhere (stdin gave none, the disk has none): say it was not provided, in the
    // 5h slot, instead of drawing nothing (PM 01MAPHXXNW, wording 01MB4T9WK30N). Dropped first: only when cwd and branch keep
    // their minimum room next to it.
    let no_5h = data.five_hour_pct.is_none()
        && data.five_hour_resets_at.is_none()
        && !(data.reading_unverified && data.seven_day_pct.is_none())
        && data.stale_for_s.is_none();
    if no_5h {
        let chip: String = crate::usage::quota_view::Tr::current()
            .t("quota.sl_no_5h", &[])
            .chars()
            .take(20)
            .collect();
        let mut with_chip = usage_parts.clone();
        with_chip.insert(0, tc(&chip, DELIM));
        let bars = build_bars(&with_chip);
        let fixed = 1 + model_vis + 4 + ab_vis + 1;
        if fixed + 10 + 4 + ansi_vis(&bars) + 2 <= width {
            usage_bars = bars;
        }
    }
    let usage_bars_vis = ansi_vis(&usage_bars);

    // Left block: " " model " ── " cwd <ab_part> " " branch. The version is not reserved here
    // (it is dropped first); the bars and a 2-col gap are. cwd >= 10 cols, branch >= 4 cols.
    let fixed = 1 + model_vis + 4 + ab_vis + 1;
    let share = width.saturating_sub(fixed + usage_bars_vis + 2);
    let cwd_budget = share.saturating_sub(4).max(10);
    let cwd_display = shorten_path(&cwd_home, cwd_budget);
    let cwd_vis = vis(&cwd_display);
    let branch_budget = share.saturating_sub(cwd_vis).max(4);
    let branch_display = shorten_str(&branch_full, branch_budget);
    let branch_vis = vis(&branch_display);
    let left = format!(
        " {}{}{}{} {}",
        model_text,
        tc(" ── ", delim_c),
        tc(&cwd_display, CWD_C),
        ab_part,
        tc(&branch_display, BRANCH_C),
    );
    let left_vis = 1 + model_vis + 4 + cwd_vis + ab_vis + 1 + branch_vis;

    // The usage bars stay pinned at the right edge (operator via PM 01M8VJZ8Q): the quota hints
    // sit LEFT of them and the version TRAILS them (operator via PM 01M8VVB0A9); a tight width
    // truncates the hints, never the bars.
    let facts_avail = width.saturating_sub(left_vis + 2 + usage_bars_vis + 1);
    let (facts, facts_vis) = fit_band_facts(&facts_pieces, facts_avail);
    // The hint segment counts its own ` · ` prefix; one cell separates it from the bars.
    let hint_room = width.saturating_sub(left_vis + facts_vis + 2 + usage_bars_vis + 1);
    let hints = quota_segment(
        data,
        now_s,
        hint_room,
        own_bars_yellow(data, contract),
        contract,
    );
    let hints_vis = ansi_vis(&hints);
    let (hint_block, hint_block_vis) = if hints.is_empty() {
        (String::new(), 0)
    } else {
        (format!("{hints} "), hints_vis + 1)
    };
    // Version trails the right block (operator via PM 01M8VVB0A9); dropped whole before
    // anything is cut, so a tight width loses the version first and the bars last.
    // tight width: the `⬆ vLATEST` suffix goes first, then the whole chip
    let ver_fits = |vv: usize| {
        vv > 0
            && left_vis + facts_vis + 3 + vv + hint_block_vis + usage_bars_vis
                <= width.saturating_sub(2)
    };
    let (ver_str, ver_vis) = if ver_fits(full_ver_vis) {
        (full_ver_str, full_ver_vis)
    } else {
        (plain_ver_str, plain_ver_vis)
    };
    let with_ver = ver_fits(ver_vis);
    let (right, right_vis) = if with_ver {
        (
            format!("{hint_block}{usage_bars}   {ver_str}"),
            hint_block_vis + usage_bars_vis + 3 + ver_vis,
        )
    } else {
        (
            format!("{hint_block}{usage_bars}"),
            hint_block_vis + usage_bars_vis,
        )
    };
    let used = left_vis + facts_vis + right_vis;
    let pad = width.saturating_sub(used).max(2);
    // The tok/s chip sits in the free gap only: it is the first thing to give way and never
    // takes room from anything else (it needs 2 cells before and 2 after it).
    let tps_text = data
        .tps
        .map(|t| format!("{}{} tok/s", if t.floor { "≥" } else { "" }, t.tps));
    let gap = match &tps_text {
        Some(t) if used + 4 + vis(t) <= width => {
            format!("  {}{}", tc(t, REMAIN), " ".repeat(pad - 2 - vis(t)))
        }
        _ => " ".repeat(pad),
    };
    let line = format!("{left}{facts}{gap}{right}");
    writeln!(out, "{}", cut_to_width(&line, width))?;
    Ok(())
}

/// Cut an ANSI string to at most `width` visible columns, keeping escape codes whole and
/// resetting the colour when something was cut. Never splits a wide character.
fn cut_to_width(s: &str, width: usize) -> String {
    if ansi_vis(s) <= width {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut cols = 0;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            out.push(c);
            out.push(chars.next().unwrap_or('['));
            for c2 in chars.by_ref() {
                out.push(c2);
                if ('\x40'..='\x7e').contains(&c2) {
                    break;
                }
            }
            continue;
        }
        let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if cols + w > width {
            break;
        }
        cols += w;
        out.push(c);
    }
    if color_enabled() {
        out.push_str("\x1b[0m");
    }
    out
}

/// Format model name + optional context-window size. Shared between both modes.
/// Returns (rendered ansi string, visible width).
fn render_model(model: &Option<String>, color: Rgb) -> (String, usize) {
    match model {
        Some(m) => {
            let m_s = shorten_str(m, 20);
            (tc_bold(&m_s, color), vis(&m_s))
        }
        None => (tc("—", STAT_VAL), 1),
    }
}

/// Format CC version chip. Returns (rendered ansi, visible width). Empty when
/// neither version nor latest_version resolved (e.g. running outside Claude).
fn render_version(data: &StatusInput, dim_c: Rgb, with_update: bool) -> (String, usize) {
    if data.version.is_none() && data.latest_version.is_none() {
        return (String::new(), 0);
    }
    // always the running version; `⬆ vLATEST` is appended only when a newer one is installed
    let cur = data
        .version
        .as_deref()
        .or(data.latest_version.as_deref())
        .map(|v| format!("v{}", v))
        .unwrap_or_else(|| "—".to_string());
    let mut s = tc(&cur, dim_c);
    let mut w = vis(&cur);
    if data.update_available && with_update {
        if let Some(latest) = data.latest_version.as_deref().map(|v| format!("v{}", v)) {
            s = format!("{s} {} {}", tc_bold("⬆", UPDATE_C), tc(&latest, UPDATE_C));
            w += 3 + vis(&latest);
        }
    }
    (s, w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_session_never_breaks_a_pool_tie() {
        assert_eq!(tie_break_session("unknown"), None);
        assert_eq!(tie_break_session("s-1"), Some("s-1"));
    }

    // ── shared fixtures ──────────────────────────────────────────────────

    const HB_SID: &str = "93196c52-25cb-47ca-821c-cec391832eed";
    const HB_NOW: i64 = 1_793_400_000_000;

    #[test]
    fn width_is_codeforge_width_else_columns_minus_4_else_100() {
        assert_eq!(statusline_width(Some("90"), Some("160")), 90);
        assert_eq!(statusline_width(None, Some("160")), 156);
        assert_eq!(statusline_width(None, Some("120")), 116);
        assert_eq!(statusline_width(Some("x"), Some("130")), 126);
        assert_eq!(statusline_width(None, Some("4")), 0);
        assert_eq!(statusline_width(None, Some("30")), 26);
        assert_eq!(statusline_width(None, Some("wide")), 100);
        assert_eq!(statusline_width(None, None), 100);
    }

    fn compact_lines(data: &StatusInput, width: usize) -> Vec<String> {
        let mut buf = Vec::new();
        render_line(&mut buf, data, width).unwrap();
        strip_ansi(&String::from_utf8(buf).unwrap())
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn tps_file(base: &std::path::Path, name: &str, body: &str) {
        let d = base.join("seat-tps");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(name), body).unwrap();
    }

    #[test]
    fn seat_tps_reads_fresh_and_rejects_the_rest() {
        let t = tempfile::TempDir::new().unwrap();
        let b = t.path();
        let now = 1_800_000_000_000i64;
        let doc = |at: i64, latest: &str| {
            format!(r#"{{"at_ms":{at},"main":1.0,"sub":0.0,"latest":{latest}}}"#)
        };
        tps_file(
            b,
            "s1.json",
            &doc(now - 5_000, r#"{"tps":107,"floor":true,"at_ms":1}"#),
        );
        assert_eq!(
            read_seat_tps(b, "s1", now),
            Some(SeatTps {
                tps: 107,
                floor: true
            })
        );
        tps_file(
            b,
            "s2.json",
            &doc(now - 1_000, r#"{"tps":42.4,"floor":false,"at_ms":1}"#),
        );
        assert_eq!(
            read_seat_tps(b, "s2", now),
            Some(SeatTps {
                tps: 42,
                floor: false
            })
        );
        // 89 s draws, 91 s does not; a future stamp does not
        tps_file(
            b,
            "a89.json",
            &doc(now - 89_000, r#"{"tps":5,"floor":false}"#),
        );
        tps_file(
            b,
            "a91.json",
            &doc(now - 91_000, r#"{"tps":5,"floor":false}"#),
        );
        tps_file(
            b,
            "fut.json",
            &doc(now + 5_000, r#"{"tps":5,"floor":false}"#),
        );
        assert!(read_seat_tps(b, "a89", now).is_some());
        assert!(read_seat_tps(b, "a91", now).is_none());
        assert!(read_seat_tps(b, "fut", now).is_none());
        // latest null, bad values, malformed, missing, empty sid
        tps_file(b, "nul.json", &doc(now, "null"));
        tps_file(b, "neg.json", &doc(now, r#"{"tps":-3}"#));
        tps_file(b, "str.json", &doc(now, r#"{"tps":"9"}"#));
        tps_file(b, "bad.json", "{not json");
        for sid in ["nul", "neg", "str", "bad", "missing", ""] {
            assert!(read_seat_tps(b, sid, now).is_none(), "{sid}");
        }
        // a hostile id is sanitized into the seat-tps dir and never reads outside it
        std::fs::write(b.join("x.json"), doc(now, r#"{"tps":9}"#)).unwrap();
        assert!(read_seat_tps(b, "../x", now).is_none());
        tps_file(b, "___x.json", &doc(now, r#"{"tps":9}"#));
        assert!(read_seat_tps(b, "../x", now).is_some());
        // oversized file
        tps_file(b, "big.json", &" ".repeat(5000));
        assert!(read_seat_tps(b, "big", now).is_none());
    }

    #[test]
    fn tps_chip_is_the_first_to_go_and_the_line_stays_one_row() {
        let mk = || StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/範例專案".into()),
            version: Some("2.1.318".into()),
            context_pct: Some(0.31),
            five_hour_pct: Some(0.08),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 1830),
            seven_day_pct: Some(0.46),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 5 * 86400 + 1830),
            ..Default::default()
        };
        let with = StatusInput {
            tps: Some(SeatTps {
                tps: 107,
                floor: true,
            }),
            ..mk()
        };
        let base = mk();
        let wide = compact_lines(&with, 300);
        assert_eq!(wide.len(), 1);
        assert!(wide[0].contains("≥107 tok/s"), "{wide:?}");
        assert_eq!(vis(&wide[0]), 300);
        let plain = StatusInput {
            tps: Some(SeatTps {
                tps: 42,
                floor: false,
            }),
            ..mk()
        };
        assert!(compact_lines(&plain, 300)[0].contains(" 42 tok/s"));
        assert!(!compact_lines(&base, 300)[0].contains("tok/s"));
        // at every width: one row; with the chip, nothing the chipless line shows is lost;
        // without it the line is identical to the chipless one (it took nothing from anyone)
        let mut dropped_somewhere = false;
        for w in 0..=300 {
            let a = compact_lines(&with, w);
            let b = compact_lines(&base, w);
            assert_eq!(a.len(), 1, "width {w}");
            assert!(vis(&a[0]) <= w, "width {w}");
            if a[0].contains("tok/s") {
                for part in b[0].split_whitespace() {
                    assert!(a[0].contains(part), "width {w}: {part} lost: {a:?}");
                }
            } else {
                dropped_somewhere = true;
                assert_eq!(a[0], b[0], "width {w}");
            }
        }
        assert!(dropped_somewhere);
    }

    #[test]
    fn compact_form_is_one_line_exactly_when_everything_fits() {
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/範例專案".into()),
            version: Some("2.1.318".into()),
            context_pct: Some(0.31),
            five_hour_pct: Some(0.08),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 1800),
            seven_day_pct: Some(0.46),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 5 * 86400),
            ..Default::default()
        };
        // wide: one line, exactly `width` columns, identity left and usage right
        let wide = compact_lines(&data, 300);
        assert_eq!(wide.len(), 1, "{wide:?}");
        let line = &wide[0];
        assert_eq!(vis(line), 300, "{line:?}");
        for part in ["Opus 5.5", "範例專案", "5h", "7d", "ctx"] {
            assert!(line.contains(part), "{part} missing: {line:?}");
        }
        assert!(line.find("範例專案") < line.find("5h"));
        // the usage bars are pinned flush right; the version trails them (PM 01M8VVB0A9)
        assert!(line.find("v2.1.318") > line.find("ctx"), "{line:?}");
        assert!(line.ends_with("v2.1.318"), "{line:?}");
        // the threshold is the content: identity + 2 spaces + version and usage
        let pad = {
            let mut best = 0;
            let mut run = 0;
            for c in line.chars() {
                run = if c == ' ' { run + 1 } else { 0 };
                best = best.max(run);
            }
            best
        };
        let need = 300 - pad + 2;
        let at = compact_lines(&data, need);
        assert_eq!(at.len(), 1, "at the threshold {need}: {at:?}");
        assert!(vis(&at[0]) <= need);
        // one column short: still one line; the version goes first, the usage stays
        let below = compact_lines(&data, need - 1);
        assert_eq!(below.len(), 1, "one column short of {need}: {below:?}");
        assert!(vis(&below[0]) < need, "{below:?}");
        assert!(!below[0].contains("v2.1.318"), "{below:?}");
        assert!(below[0].contains("ctx"), "{below:?}");
        // narrow and tiny terminals: still one line, never wider than the width
        for w in [80, 40, 10, 0] {
            let l = compact_lines(&data, w);
            assert_eq!(l.len(), 1, "width {w}: {l:?}");
            assert!(vis(&l[0]) <= w, "width {w}: {l:?}");
        }
    }

    #[test]
    fn bars_stay_flush_right_when_other_account_hints_present() {
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/範例專案".into()),
            version: Some("2.1.318".into()),
            context_pct: Some(0.16),
            five_hour_pct: Some(0.08),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 1800),
            seven_day_pct: Some(0.74),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 13 * 3600 + 24 * 60),
            ahead_behind: Some((5, 0)),
            others: vec![quota_snap(
                "personal",
                0.97,
                chrono::Utc::now().timestamp() + 7 * 3600 + 24 * 60,
            )],
            ..Default::default()
        };
        // operator-visible pane widths: the line is exactly `width` columns and its tail is the
        // version when it fits, else the ctx bar (PM 01M8VJZ8Q — bars never move, hints and the
        // version give way first; PM 01M8VVB0A9 — version trails everything); CJK cwd included
        for w in [160, 120, 100] {
            let line = &compact_lines(&data, w)[0];
            assert_eq!(vis(line), w, "width {w}: {line:?}");
            let ctx_at = line.rfind("ctx").expect("ctx bar present");
            match line.find("v2.1.318") {
                Some(ver_at) => {
                    assert!(ver_at > ctx_at, "width {w}: {line:?}");
                    assert!(line.ends_with("v2.1.318"), "width {w}: {line:?}");
                }
                None => assert!(line.ends_with("16%"), "width {w}: {line:?}"),
            }
            // the other-account hint sits LEFT of the bars
            if let Some(hint_at) = line.find("personal") {
                assert!(hint_at < ctx_at, "width {w}: {line:?}");
            }
        }
    }

    #[test]
    fn no_five_hour_window_draws_no_5h_segment() {
        // PM 01MAPHXXNW (A): no 5h window shows a dim "5h 未提供" chip, no bar.
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            five_hour_pct: None,
            five_hour_resets_at: None,
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            own_org: Some("cookys".into()),
            others: vec![quota_snap(
                "acct-personal",
                0.97,
                chrono::Utc::now().timestamp() + 7 * 3600 + 24 * 60,
            )],
            ..Default::default()
        };
        let line = &compact_lines(&data, 200)[0];
        let no5h = crate::usage::quota_view::Tr::current().t("quota.sl_no_5h", &[]);
        assert!(line.contains(&no5h), "{line:?}");
        assert!(line.contains("7d") && line.contains("81%"), "{line:?}");
        assert!(line.contains("personal 7d 97%"), "{line:?}");
    }

    #[test]
    fn narrow_width_shows_five_hour_pct_and_reset_clock() {
        // Fleet 01MAPKT87EARR3KBBSBAEJA2WA: at 80 cols the account segment was
        // omitted and 5h read as no data even though the account file held
        // five_hour. The 80-wide row shows both 5h columns — pct and
        // resets_at as a readable clock — from the same data; wider rows
        // keep the bar + relative countdown, and no five_hour keeps the
        // existing "no data" chip.
        use chrono::TimeZone;
        let resets_at = chrono::Utc::now().timestamp() + 3 * 3600 + 12 * 60;
        let clock = chrono::Local
            .timestamp_opt(resets_at, 0)
            .single()
            .unwrap()
            .format("%H:%M")
            .to_string();
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            five_hour_pct: Some(0.19),
            five_hour_resets_at: Some(resets_at),
            ..Default::default()
        };
        let narrow = &compact_lines(&data, 80)[0];
        assert!(narrow.contains("5h"), "{narrow:?}");
        assert!(narrow.contains("19%"), "{narrow:?}");
        assert!(narrow.contains(&format!("@{clock}")), "{narrow:?}");
        assert!(vis(narrow) <= 80, "{narrow:?}");
        // 160-wide rendering is untouched: relative countdown, no clock.
        let wide = &compact_lines(&data, 160)[0];
        assert!(
            wide.contains("19%") && (wide.contains("3h12m") || wide.contains("3h11m")),
            "{wide:?}"
        );
        assert!(!wide.contains(&format!("@{clock}")), "{wide:?}");
        // No five_hour: current behaviour (no 5h bar / pct / clock).
        let absent = StatusInput {
            five_hour_pct: None,
            five_hour_resets_at: None,
            ..Default::default()
        };
        let line = &compact_lines(&absent, 80)[0];
        assert!(
            !line.contains("19%") && !line.contains(&format!("@{clock}")),
            "{line:?}"
        );
    }

    #[test]
    fn narrow_width_long_pool_name_keeps_five_hour_columns() {
        // Review of 01MAPKT87EARR3KBBSBAEJA2WA: at 80 cols an over-long pool
        // name pushed the line past the width and the tail cut clipped the
        // 5h pct / @HH:MM columns. The pool name gives way first (truncated
        // with …), never the 5h columns.
        use chrono::TimeZone;
        let resets_at = chrono::Utc::now().timestamp() + 3 * 3600 + 12 * 60;
        let clock = chrono::Local
            .timestamp_opt(resets_at, 0)
            .single()
            .unwrap()
            .format("%H:%M")
            .to_string();
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            five_hour_pct: Some(0.19),
            five_hour_resets_at: Some(resets_at),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            context_pct: Some(0.42),
            own_pool: Some("a-very-long-pool-name-that-exceeds-the-eighty-column-budget".into()),
            ..Default::default()
        };
        let line = &compact_lines(&data, 80)[0];
        assert!(line.contains("5h"), "{line:?}");
        assert!(line.contains("19%"), "{line:?}");
        assert!(line.contains(&format!("@{clock}")), "{line:?}");
        assert!(vis(line) <= 80, "{line:?}");
    }

    #[test]
    fn narrow_width_long_org_keeps_warn_and_five_hour() {
        // Review of 01MAPKT87EARR3KBBSBAEJA2WA: the org fallback labels the bars
        // `<org>⚠` (pool unconfirmed). At 80 cols an over-long org name pushed the
        // label past its budget, and the head-keeping truncation clipped the
        // trailing `⚠` off the end. The name gives way first; the warn mark stays.
        use chrono::TimeZone;
        let resets_at = chrono::Utc::now().timestamp() + 3 * 3600 + 12 * 60;
        let clock = chrono::Local
            .timestamp_opt(resets_at, 0)
            .single()
            .unwrap()
            .format("%H:%M")
            .to_string();
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            five_hour_pct: Some(0.19),
            five_hour_resets_at: Some(resets_at),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            context_pct: Some(0.42),
            own_pool: None,
            own_org: Some("a-very-long-org-name-that-exceeds-the-eighty-column-budget".into()),
            ..Default::default()
        };
        let line = &compact_lines(&data, 80)[0];
        assert!(line.contains("5h"), "{line:?}");
        assert!(line.contains("19%"), "{line:?}");
        assert!(line.contains(&format!("@{clock}")), "{line:?}");
        assert!(line.contains('⚠'), "{line:?}");
        // The mark ends the TRUNCATED label: the … left by shorten_str flows
        // straight into the preserved ⚠ — the tail-keep the fix guarantees
        // (fleet 01MAPKT87EARR3KBBSBAEJA2WA). Without the reservation the
        // label ends `…` and no ⚠ reaches the line at all.
        assert!(line.contains("…⚠"), "{line:?}");
        assert!(vis(line) <= 80, "{line:?}");
    }

    #[test]
    fn warn_mark_pinned_to_truncated_label_tail() {
        // The seam the fix rides on: a label ending in the warn mark keeps the
        // mark at the END after shortening, at any budget that forces a cut.
        // (Budget 1 is the degenerate exception: mark + … is 2 cols by design —
        // the mark wins over the last column.)
        for budget in [2, 3, 10, 40] {
            let label = format!("a-long-enough-org-name{POOL_WARN_MARK}");
            let shortened = if vis(&label) > budget {
                match label.strip_suffix(POOL_WARN_MARK) {
                    Some(name) => format!(
                        "{}{}",
                        shorten_str(name, budget.saturating_sub(vis(POOL_WARN_MARK))),
                        POOL_WARN_MARK
                    ),
                    None => shorten_str(&label, budget),
                }
            } else {
                label.clone()
            };
            assert!(shortened.ends_with(POOL_WARN_MARK), "{shortened:?}");
            assert!(vis(&shortened) <= budget, "{shortened:?}");
        }
    }

    #[test]
    fn personal_suffix_survives_narrow_widths() {
        // short left block, so the pool budget reaches the suffix-keeping ranges
        let base = StatusInput {
            cwd: Some("/p".into()),
            branch: Some("fix".into()),
            ahead_behind: Some((0, 0)),
            five_hour_pct: Some(0.40),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 3600),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            context_pct: Some(0.42),
            own_pool: Some("personal-69df20".into()),
            ..Default::default()
        };
        // at every width the label is cut, the six identifying digits stay
        for width in [45usize, 50, 55, 60, 70] {
            let line = &compact_lines(&base, width)[0];
            assert!(line.contains("69df20"), "width {width}: {line:?}");
            assert!(vis(line) <= width, "width {width}: {line:?}");
        }
        // a full-alias fallback keeps head and tail digits, so last-six
        // collisions still render differently
        let render = |alias: &str, width: usize, competitors: &[&str]| {
            let data = StatusInput {
                cwd: Some("/p".into()),
                branch: Some("fix".into()),
                ahead_behind: Some((0, 0)),
                five_hour_pct: Some(0.40),
                five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 3600),
                seven_day_pct: Some(0.81),
                seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
                context_pct: Some(0.42),
                own_pool: Some(alias.into()),
                own_pool_competitors: competitors.iter().map(|c| c.to_string()).collect(),
                ..Default::default()
            };
            compact_lines(&data, width).remove(0)
        };
        for width in [45usize, 50, 60] {
            let a = render("acct-1269df20", width, &[]);
            let b = render("acct-3469df20", width, &[]);
            assert!(a.contains("df20") && a.contains('1'), "{a:?}");
            assert!(b.contains("df20") && b.contains('3'), "{b:?}");
            assert_ne!(a, b);
        }
        // four and five columns keep digits that separate the suffix from
        // its competitors: values differing only in the last digit, or only
        // in a middle one, still render differently
        for width in [40usize, 41] {
            let a = render("personal-69df20", width, &["69df21"]);
            let b = render("personal-69df21", width, &["69df20"]);
            assert_ne!(a, b, "last-digit pair width {width}: {a:?} {b:?}");
            let a = render("personal-69af20", width, &["69bf20"]);
            let b = render("personal-69bf20", width, &["69af20"]);
            assert_ne!(a, b, "middle-digit pair width {width}: {a:?} {b:?}");
            // three competitors: one pattern must separate the whole set,
            // or one label's head can equal another's tail
            let a = render("personal-abc123", width, &["defabc", "def999"]);
            let b = render("personal-defabc", width, &["abc123", "def999"]);
            let c = render("personal-def999", width, &["abc123", "defabc"]);
            assert_ne!(a, b, "three-way width {width}: {a:?} {b:?} {c:?}");
            assert_ne!(a, c, "three-way width {width}: {a:?} {b:?} {c:?}");
            assert_ne!(b, c, "three-way width {width}: {a:?} {b:?} {c:?}");
            // a head-only render of one account must not equal a tail-only
            // render of another: the whole set takes one pattern
            let a = render("personal-123456", width, &["123789", "456789"]);
            let b = render("personal-123789", width, &["123456", "456789"]);
            let c = render("personal-456789", width, &["123456", "123789"]);
            assert_ne!(a, b, "agy19 width {width}: {a:?} {b:?} {c:?}");
            assert_ne!(a, c, "agy19 width {width}: {a:?} {b:?} {c:?}");
            assert_ne!(b, c, "agy19 width {width}: {a:?} {b:?} {c:?}");
            // five suffixes no single pattern separates: greedy assignment
            // still gives every account a distinct label
            let others = ["abc123", "abc999", "ccc123", "aad223", "abe993"];
            let mut rendered = Vec::new();
            for suffix in others {
                let rivals: Vec<&str> = others.iter().copied().filter(|o| *o != suffix).collect();
                rendered.push(render(&format!("personal-{suffix}"), width, &rivals));
            }
            for (i, r) in rendered.iter().enumerate() {
                for o in rendered.iter().skip(i + 1) {
                    assert_ne!(r, o, "five-way width {width}: {rendered:?}");
                }
            }
        }
    }

    #[test]
    fn own_bars_say_pool_unconfirmed_when_another_pool_is_on_the_row() {
        // operator via PM 01M8VXD1: with a foreign chip ("personal 7d …") on the row,
        // the own bars name their pool too — one row must not read as one account.
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            five_hour_pct: Some(0.40),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 3600),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            own_org: Some("cookys".into()),
            others: vec![quota_snap(
                "acct-personal",
                0.97,
                chrono::Utc::now().timestamp() + 7 * 3600 + 24 * 60,
            )],
            ..Default::default()
        };
        let line = &compact_lines(&data, 200)[0];
        assert!(line.contains("cookys⚠ 5h"), "{line:?}");
        assert!(!line.contains("池名待確認"), "{line:?}");
        assert!(line.contains("personal"), "{line:?}");
        assert!(
            line.find("personal").unwrap() < line.find("cookys⚠ 5h").unwrap(),
            "{line:?}"
        );
    }

    #[test]
    fn unmatched_pool_with_login_org_shows_org_warning() {
        // own_pool unmatched, login org known: show the login org with a warning mark
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            five_hour_pct: Some(0.40),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 3600),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            own_org: Some("cookys".into()),
            own_pool: None,
            ..Default::default()
        };
        let line = &compact_lines(&data, 200)[0];
        assert!(line.contains("cookys⚠"), "{line:?}");
        assert!(!line.contains("池名待確認"), "{line:?}");
    }

    #[test]
    fn tied_named_pools_show_login_org_warning_on_the_statusline() {
        // quota::matched_account stays None; the statusline then labels with the login org
        use crate::usage::quota::{matched_account, Snapshot, Window};
        let snap = |alias: &str, org: &str| Snapshot {
            alias: alias.into(),
            org: Some(org.into()),
            org_id: None,
            email: None,
            root: None,
            written_at_ms: 0,
            auth_state: None,
            identity_tier: None,
            observed_at_ms: None,
            five_hour: Some(Window {
                pct: 0.40,
                resets_at: 1_000_000,
                seen: None,
            }),
            seven_day: Some(Window {
                pct: 0.81,
                resets_at: 9_000_000,
                seen: None,
            }),
            seen_sessions: vec![],
        };
        let matched = matched_account(
            vec![
                snap("acct-cookys", "cookys"),
                snap("acct-singularaion", "singularaion"),
            ],
            Some(1_000_000),
            Some(9_000_000),
            None,
        );
        assert_eq!(matched, None);
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            five_hour_pct: Some(0.40),
            five_hour_resets_at: Some(1_000_000),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(9_000_000),
            own_org: Some("cookys".into()),
            own_pool: matched.and_then(|s| s.org),
            ..Default::default()
        };
        let line = &compact_lines(&data, 200)[0];
        assert!(line.contains("cookys⚠"), "{line:?}");
        assert!(!line.contains("池名待確認"), "{line:?}");
    }

    #[test]
    fn seven_day_only_stdin_with_a_unique_named_match_prints_the_pool_without_warning() {
        use crate::usage::quota::{matched_account, Snapshot, Window};
        let snap = |alias: &str, org: &str, seven_at: i64| Snapshot {
            alias: alias.into(),
            org: Some(org.into()),
            org_id: None,
            email: None,
            root: None,
            written_at_ms: 0,
            auth_state: None,
            identity_tier: None,
            observed_at_ms: None,
            five_hour: None,
            seven_day: Some(Window {
                pct: 0.81,
                resets_at: seven_at,
                seen: None,
            }),
            seen_sessions: vec![],
        };
        let matched = matched_account(
            vec![
                snap("acct-singularaion", "singularaion", 8_000_000),
                snap("acct-personal", "personal", 9_000_000),
            ],
            None,
            Some(9_000_000),
            None,
        );
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(9_000_000),
            own_org: Some("cookys".into()),
            own_pool: matched.and_then(|s| s.org),
            ..Default::default()
        };
        let line = &compact_lines(&data, 200)[0];
        assert!(line.contains("personal"), "{line:?}");
        assert!(
            !line.contains('⚠') && !line.contains(POOL_UNCONFIRMED),
            "{line:?}"
        );
    }

    #[test]
    fn pool_alias_table_maps_alias_to_name_and_ignores_the_path_column() {
        let t = "# pool\ttoken\talias\n\npool-x\t/nonexistent/tok\tacct-00000001\npool-y\t/nope\tacct-00000002\n";
        assert_eq!(
            pool_name_from_table(t, "acct-00000001").as_deref(),
            Some("pool-x")
        );
        assert_eq!(pool_name_from_table(t, "acct-00000003"), None);
        assert_eq!(
            pool_name_from_table("#pool-z\t/p\tacct-00000009\n", "acct-00000009"),
            None
        );
    }

    #[test]
    fn pool_label_for_alias_uses_table_else_alias_and_survives_a_missing_file() {
        // the only test touching the env var; sequential inside one test
        let dir = std::env::temp_dir().join(format!("cf-pool-alias-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("t.tsv");
        std::fs::write(&f, "pool-x\t/nonexistent\tacct-00000001\n").unwrap();
        std::env::set_var(POOL_ALIAS_ENV, &f);
        assert_eq!(pool_label_for_alias("acct-00000001"), "pool-x");
        assert_eq!(pool_label_for_alias("acct-00000002"), "acct-00000002");
        std::env::set_var(POOL_ALIAS_ENV, dir.join("missing.tsv"));
        assert_eq!(pool_label_for_alias("acct-00000001"), "acct-00000001");
        // no assertion after this: unset falls back to the real `$HOME` table
        std::env::remove_var(POOL_ALIAS_ENV);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn own_bars_name_the_pool_the_reset_times_matched_not_the_login_files() {
        // PM 01M9DHV1PE rule A: login file says cookys, the reset times matched personal
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            five_hour_pct: Some(0.40),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 3600),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            own_org: Some("cookys".into()),
            own_pool: Some("personal".into()),
            others: vec![quota_snap(
                "acct-other",
                0.97,
                chrono::Utc::now().timestamp() + 7 * 3600 + 24 * 60,
            )],
            ..Default::default()
        };
        let line = &compact_lines(&data, 200)[0];
        assert!(line.contains("personal 5h"), "{line:?}");
        assert!(!line.contains("cookys"), "{line:?}");
        assert!(!line.contains("池名待確認"), "{line:?}");
    }

    #[test]
    fn a_single_pool_row_still_names_its_pool_or_says_unconfirmed() {
        // PM 01M9DNGRZV: every row labels its bars; no other chip needed
        let mut data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            five_hour_pct: Some(0.40),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 3600),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            own_org: Some("cookys".into()),
            ..Default::default()
        };
        let line = &compact_lines(&data, 200)[0];
        assert!(line.contains("cookys⚠"), "{line:?}");
        assert!(
            !line.contains(POOL_UNCONFIRMED),
            "a known login org is shown with a warning, not as unconfirmed: {line:?}"
        );
        data.own_org = None;
        data.own_pool = None;
        let line = &compact_lines(&data, 200)[0];
        assert!(line.contains(POOL_UNCONFIRMED), "{line:?}");
        data.own_alias_label = Some("acct-00000001".into());
        let line = &compact_lines(&data, 200)[0];
        assert!(line.contains("acct-00000001"), "{line:?}");
        assert!(!line.contains(POOL_UNCONFIRMED), "{line:?}");
        data.own_alias_label = None;
        data.own_org = Some("cookys".into());
        data.own_pool = Some("personal".into());
        let line = &compact_lines(&data, 200)[0];
        assert!(line.contains("personal"), "{line:?}");
        // a narrow row gives up cwd and branch, never the pool name
        let line = &compact_lines(&data, 70)[0];
        assert!(line.contains("personal"), "{line:?}");
    }

    fn rd(f: f64, s: f64, at: i64) -> (Option<f64>, Option<i64>, Option<f64>, Option<i64>) {
        (Some(f), Some(at), Some(s), Some(at + 5 * 86400))
    }

    fn file_snap(f: f64, s: f64, at: i64) -> crate::usage::quota::Snapshot {
        use crate::usage::quota::{Snapshot, Window};
        let w = |pct, resets_at| {
            Some(Window {
                pct,
                resets_at,
                seen: None,
            })
        };
        Snapshot {
            alias: "acct-aaaaaaaa".into(),
            org: Some("personal".into()),
            org_id: None,
            email: None,
            root: None,
            written_at_ms: 0,
            auth_state: None,
            identity_tier: None,
            observed_at_ms: None,
            five_hour: w(f, at),
            seven_day: w(s, at + 5 * 86400),
            seen_sessions: vec![],
        }
    }

    #[test]
    fn the_bars_never_sit_below_the_same_accounts_file_in_the_same_window() {
        let at = chrono::Utc::now().timestamp() + 3600;
        let mut data = StatusInput::default();
        let file = file_snap(0.28, 0.51, at + 120);
        apply_own_reading(&mut data, rd(0.27, 0.50, at), Some(&file));
        assert_eq!(
            (data.five_hour_pct, data.seven_day_pct),
            (Some(0.28), Some(0.51))
        );
        // the process is the newer side: its higher value stays
        apply_own_reading(&mut data, rd(0.30, 0.52, at), Some(&file));
        assert_eq!(
            (data.five_hour_pct, data.seven_day_pct),
            (Some(0.30), Some(0.52))
        );
    }

    #[test]
    fn after_a_reset_the_file_s_old_high_value_does_not_hold_the_new_window_up() {
        let at = chrono::Utc::now().timestamp() + 3600;
        let mut data = StatusInput::default();
        // the file still has the old window (1.00); the process is already in the next one
        let old = file_snap(1.0, 1.0, at - 5 * 3600);
        apply_own_reading(&mut data, rd(0.03, 0.04, at), Some(&old));
        assert_eq!(
            (data.five_hour_pct, data.seven_day_pct),
            (Some(0.03), Some(0.04))
        );
    }

    #[test]
    fn no_unique_account_means_only_the_own_value() {
        let at = chrono::Utc::now().timestamp() + 3600;
        let mut data = StatusInput::default();
        apply_own_reading(&mut data, rd(0.27, 0.50, at), None);
        assert_eq!(
            (data.five_hour_pct, data.seven_day_pct),
            (Some(0.27), Some(0.50))
        );
    }

    #[test]
    fn without_stdin_limits_the_merge_render_is_left_alone() {
        let mut data = StatusInput {
            five_hour_pct: Some(0.9),
            ..Default::default()
        };
        apply_own_reading(&mut data, (None, None, None, None), None);
        assert_eq!(data.five_hour_pct, Some(0.9));
    }

    #[test]
    fn the_own_account_is_never_drawn_twice_on_one_row() {
        // operator via PM 01M8VXD1,「同一池只留一個」: the seat's own snapshot on
        // disk must not come back as an other-account chip next to the own stdin bars.
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let mut data = StatusInput {
            five_hour_pct: Some(0.40),
            five_hour_resets_at: Some(Q_NOW + 3600),
            seven_day_pct: Some(0.81),
            seven_day_resets_at: Some(Q_NOW + 10 * 3600),
            ..Default::default()
        };
        let own = ident("acct-337c", Some("me@example.com"));
        let others = record_quota(&mut data, &dir, Some(&own), "1a2b3c4d", "sess-1", now_ms);
        assert!(others.iter().all(|s| s.alias != own.alias), "{others:?}");
        let mut foreign = quota_snap("acct-9832", 0.77, Q_NOW + 4 * 3600);
        foreign.written_at_ms = now_ms;
        foreign.observed_at_ms = Some(now_ms);
        crate::usage::quota::merge_snapshot_with_warn(&dir, &foreign, None).unwrap();
        let others = record_quota(
            &mut data,
            &dir,
            Some(&own),
            "1a2b3c4d",
            "sess-1",
            now_ms + 1000,
        );
        assert_eq!(others.len(), 1, "{others:?}");
        assert_eq!(others[0].alias, "acct-9832");
    }

    #[test]
    fn version_is_the_last_segment_when_it_fits() {
        // operator via PM 01M8VVB0A9: the version chip is the rightmost segment — bars and
        // hints stay left of it; when it no longer fits it is dropped whole and the ctx bar
        // is the tail again.
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/範例專案".into()),
            version: Some("2.1.332".into()),
            context_pct: Some(0.12),
            five_hour_pct: Some(0.79),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() + 1800),
            seven_day_pct: Some(0.79),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600 + 57 * 60),
            ..Default::default()
        };
        // at the operator's own width the version is present and last (the lock, not just
        // the conditional)
        let wide = &compact_lines(&data, 209)[0];
        assert!(wide.ends_with("v2.1.332"), "{wide:?}");
        for w in [209, 160, 120, 100] {
            let line = &compact_lines(&data, w)[0];
            assert!(vis(line) <= w, "width {w}: {line:?}");
            let ctx_at = line.rfind("ctx").expect("ctx bar present");
            // when the version fits it is the tail, right of the bars; when it does not, the
            // ctx bar (or the width cut) is
            let ver_at = line.find("v2.1.332");
            if let Some(ver_at) = ver_at {
                assert!(ver_at > ctx_at, "width {w}: {line:?}");
                assert!(line.ends_with("v2.1.332"), "width {w}: {line:?}");
            }
        }
        // at a tight width the version is dropped whole and the line is still one row
        let tight = &compact_lines(&data, 80)[0];
        assert_eq!(tight.find("v2.1.332"), None, "{tight:?}");
    }

    /// (g) statusline fixture from p0/statusline.json ⇒ main file matches
    /// schema, context_window_size == 1000000.
    #[test]
    fn live_context_from_p0_fixture_matches_schema() {
        let fixture_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/statusline-p0.json"
        );
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(fixture_path).unwrap()).unwrap();

        let dir = tempfile::tempdir().unwrap();
        let context_dir = dir.path().join("context");
        write_live_context_to(&raw, &context_dir);

        let sid = crate::live::sanitize_session_id(raw["session_id"].as_str().unwrap());
        let written: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(context_dir.join(format!("{sid}.json"))).unwrap(),
        )
        .unwrap();

        assert_eq!(written["schema_version"], 1);
        assert_eq!(
            written["session_id"],
            "93196c52-25cb-47ca-821c-cec391832eed"
        );
        assert!(written["written_at"].as_str().unwrap().contains('T'));
        assert_eq!(written["cc_version"], "2.1.260");
        assert_eq!(written["model"]["id"], "claude-fable-5-1");
        assert_eq!(written["model"]["display_name"], "Fable 5.1");
        assert_eq!(written["context_window"]["context_window_size"], 1_000_000);
        assert_eq!(written["context_window"]["used_percentage"], 26);
        assert_eq!(written["context_window"]["total_input_tokens"], 262_707);
        assert_eq!(
            written["context_window"]["current_usage"]["input_tokens"],
            32
        );
    }

    /// NO_COLOR (switch off) makes tc/tc_bold emit plain text; on paints ANSI.
    /// Regression (2026-06-24): `on == true` paints even in a pipe (`cargo test`
    /// stdout is one) — color is never gated on tty detection. B46: the switch is
    /// passed in, the process env is not mutated.
    #[test]
    fn paint_follows_the_color_switch_not_a_tty() {
        assert!(paint("x", (0xFF, 0x00, 0x00), false, true).contains('\x1b'));
        assert!(paint("b", (0x00, 0xFF, 0x00), true, true).contains('\x1b'));
        assert!(!paint("hi", (0xFF, 0x00, 0x00), false, false).contains('\x1b'));
        assert!(!paint("bold", (0x00, 0xFF, 0x00), true, false).contains('\x1b'));
    }

    #[test]
    fn no_color_switch_offs_only_on_a_non_empty_value() {
        use std::ffi::OsStr;
        assert!(no_color_allows(None));
        assert!(no_color_allows(Some(OsStr::new(""))));
        assert!(!no_color_allows(Some(OsStr::new("1"))));
    }

    #[test]
    fn ansi_vis_strips_escapes() {
        // Even with colors on, ansi_vis should return visible width only.
        let colored = tc("hello", (0xFF, 0xFF, 0xFF));
        // visible width = 5 regardless of ANSI wrapping
        assert_eq!(ansi_vis(&colored), 5);
    }

    // ── Task 13: bottom_border tests ─────────────────────────────────────────

    // ── G36 per-account quota ───────────────────────────────────────────────

    /// A snapshot whose org is the alias without `acct-` (so its default name is that).
    fn quota_snap(alias: &str, pct: f64, resets_at: i64) -> crate::usage::quota::Snapshot {
        crate::usage::quota::Snapshot {
            alias: alias.into(),
            org: Some(alias.trim_start_matches("acct-").to_string()),
            org_id: None,
            email: None,
            root: None,
            auth_state: None,
            identity_tier: Some(crate::usage::alias::IdentityTier::Present),
            observed_at_ms: Some(0),
            written_at_ms: 0,
            five_hour: None,
            seven_day: Some(crate::usage::quota::Window {
                pct,
                resets_at,
                seen: None,
            }),
            seen_sessions: Vec::new(),
        }
    }

    const Q_NOW: i64 = 1_793_600_000;

    // ── the account is the one actually logged in, not the seat's env alias (fleet 01MAPKT87E) ──

    /// A sandbox on tmpfs (fake data only; the dirs are passed in, no process env is touched).
    fn shm_sandbox() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("cf-login-id-")
            .tempdir_in("/dev/shm")
            .unwrap()
    }

    const ORG_B: &str = "0f3c2a1e-aaaa-bbbb-cccc-1234567890ab";

    fn login_b() -> crate::usage::alias::Identity {
        crate::usage::alias::Identity {
            alias: "acct-bbbb2222".into(),
            org: None,
            org_id: Some(ORG_B.into()),
            email: None,
            tier: crate::usage::alias::IdentityTier::Present,
        }
    }

    fn reading() -> StatusInput {
        StatusInput {
            five_hour_pct: Some(0.4),
            five_hour_resets_at: Some(Q_NOW + 3600),
            ..Default::default()
        }
    }

    #[test]
    fn a_process_without_a_token_files_under_its_login_not_the_env_alias() {
        use crate::usage::alias::account_for_process;
        let base = shm_sandbox();
        let dir = base.path().join("codeforge/usage/quota");
        // the seat started with alias A set, but the login is account B
        let acct =
            account_for_process(Some("acct-aaaa1111"), false, None, Some(login_b())).unwrap();
        assert_eq!(acct.alias, "acct-bbbb2222");
        let mut data = reading();
        record_quota(
            &mut data,
            &dir,
            Some(&acct),
            "1a2b3c4d",
            "sess-login",
            Q_NOW * 1000,
        );
        assert!(
            dir.join("acct-bbbb2222.json").exists(),
            "login file missing"
        );
        assert!(
            !dir.join("acct-aaaa1111.json").exists(),
            "the reading went to the env alias's account"
        );
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("acct-bbbb2222.json")).unwrap())
                .unwrap();
        assert_eq!(raw["org_id"], ORG_B);
    }

    #[test]
    fn a_token_process_files_under_the_env_alias_with_org_id_unknown() {
        use crate::usage::alias::account_for_process;
        let base = shm_sandbox();
        let dir = base.path().join("codeforge/usage/quota");
        let home = std::path::Path::new("/home/t");
        // a token lane with an accepted alias is a pin
        assert!(
            crate::usage::lane_pin::lane_pin(Some("acct-aaaa1111"), true, None, home).is_some()
        );
        let acct = account_for_process(Some("acct-aaaa1111"), true, None, Some(login_b())).unwrap();
        assert_eq!(acct.alias, "acct-aaaa1111");
        assert_eq!(acct.org_id, None, "the login's org_id must not be borrowed");
        let mut data = reading();
        record_quota(
            &mut data,
            &dir,
            Some(&acct),
            "1a2b3c4d",
            "sess-token",
            Q_NOW * 1000,
        );
        assert!(
            dir.join("acct-aaaa1111.json").exists(),
            "alias file missing"
        );
        assert!(!dir.join("acct-bbbb2222.json").exists());
        // no org_id known: the key is there and says so (null), never another account's id
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("acct-aaaa1111.json")).unwrap())
                .unwrap();
        assert!(
            raw.get("org_id").is_some_and(|v| v.is_null()),
            "org_id key: {raw}"
        );
        // and it reads back as unknown
        assert_eq!(
            crate::usage::quota::read_own(&dir, "acct-aaaa1111")
                .unwrap()
                .org_id,
            None
        );
    }

    #[test]
    fn others_segment_shows_only_warned_weeks_by_name_and_fits_its_room() {
        let mut old = quota_snap("acct-ae88ee5d", 0.98, Q_NOW + 3 * 86400 + 3600);
        old.org = None; // an identity from before the login-derived alias
        let others = [
            // 97 % with 3d1h left: short
            quota_snap("acct-Stranity", 0.97, Q_NOW + 3 * 86400 + 3600),
            old,
            // 10 % with 20h left: waste
            quota_snap("acct-work", 0.10, Q_NOW + 20 * 3600),
            // 30 % mid-week: no warning, not shown
            quota_snap("acct-calm", 0.30, Q_NOW + 4 * 86400),
        ];
        let tr = crate::usage::quota_view::Tr::current();
        let wk = tr.t("quota.sl_weekly", &[]);
        let r1 = tr.t("quota.sl_resets_in", &[("t", "3d1h")]);
        let r2 = tr.t("quota.sl_resets_in", &[("t", "20h0m")]);
        let waste = tr.t("quota.fleet_waste", &[]);
        let c = Contract::default();
        let full = strip_ansi(&others_segment(
            &others,
            &Default::default(),
            Q_NOW,
            200,
            false,
            &c,
        ));
        assert_eq!(
            full,
            format!(" · ⏶ stranity {wk} 97% {r1} · work {wk} 10% {r2} {waste}")
        );
        assert!(!full.contains("acct-") && !full.contains("calm"), "{full}");
        // every room: never wider than given
        for room in 0..80 {
            let got = strip_ansi(&others_segment(
                &others,
                &Default::default(),
                Q_NOW,
                room,
                false,
                &c,
            ));
            assert!(vis(&got) <= room, "room {room}: {got:?}");
        }
        // no countdown when only the head fits; nothing when not even that
        let head = format!(" · ⏶ stranity {wk} 97%");
        assert_eq!(
            strip_ansi(&others_segment(
                &others,
                &Default::default(),
                Q_NOW,
                vis(&head),
                false,
                &c,
            )),
            head
        );
        assert_eq!(
            others_segment(
                &others,
                &Default::default(),
                Q_NOW,
                vis(&head) - 1,
                false,
                &c,
            ),
            ""
        );
        // a name the operator set wins over the org
        let names = crate::usage::names::Names(std::collections::BTreeMap::from([(
            "acct-Stranity".to_string(),
            "公司".to_string(),
        )]));
        let got = strip_ansi(&others_segment(&others, &names, Q_NOW, 200, false, &c));
        assert!(got.starts_with(&format!(" · ⏶ 公司 {wk} 97%")), "{got}");
    }

    fn mirror_entries(now: i64) -> Vec<crate::usage::quota_mirror_read::QEntry> {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("quota/claude");
        std::fs::create_dir_all(&d).unwrap();
        let rec = serde_json::json!({"schema": "fleet.quota/1", "provider": "claude", "alias": "work",
            "visibility": "L3", "host_role": "agent", "refusal": null, "token_state": "unknown",
            "token_state_at": null, "token_issued_at": null, "token_expires_at": null,
            "windows": [{"kind": "rolling_5h", "utilization": 0.62, "used": null, "limit": null, "unit": null,
                "resets_at": now + 7500, "source": "passive", "observed_at": now - 60}]});
        let row = serde_json::json!({"writer_courier": "local", "host_role": "agent",
            "observed_at_hub": null, "skewed": false, "record": rec});
        let view = serde_json::json!({"schema": "fleet.quota-view/1", "namespace": null,
            "hub_offset": 0, "rows": [row]});
        std::fs::write(d.join("work.json"), view.to_string()).unwrap();
        crate::usage::quota_mirror_read::load_from(t.path(), now).expect("quota dir exists")
    }

    /// G40 transition (design 7 rule 7): with no mirror the quota segment IS the G36 segment, byte for byte.
    #[test]
    fn quota_segment_without_mirror_is_byte_identical_to_the_g36_segment() {
        let others = vec![
            quota_snap("acct-b", 0.81, Q_NOW + 3 * 86400 + 7200),
            quota_snap("acct-c", 0.12, Q_NOW + 4 * 3600),
        ];
        let data = StatusInput {
            others: others.clone(),
            mirror: None,
            ..Default::default()
        };
        let c = Contract::default();
        for avail in [0usize, 12, 14, 31, 40, 80, 200] {
            for yellow in [false, true] {
                assert_eq!(
                    quota_segment(&data, Q_NOW, avail, yellow, &c),
                    others_segment(&others, &Default::default(), Q_NOW, avail, yellow, &c),
                    "avail {avail}"
                );
            }
        }
        // and nothing under a missing quota dir ever turns into `Some`
        let t = tempfile::tempdir().unwrap();
        assert!(crate::usage::quota_mirror_read::load_from(t.path(), Q_NOW).is_none());
    }

    #[test]
    fn quota_segment_with_mirror_draws_mirror_chips_instead_of_snapshots() {
        let data = StatusInput {
            others: vec![quota_snap("acct-b", 0.81, Q_NOW + 7200)],
            mirror: Some(mirror_entries(Q_NOW)),
            ..Default::default()
        };
        let c = Contract::default();
        let seg = strip_ansi(&quota_segment(&data, Q_NOW, 200, false, &c));
        assert!(seg.starts_with(" · "), "{seg:?}");
        assert!(
            seg.contains("claude:work") && seg.contains("62%") && seg.contains("◷ 2h5m"),
            "{seg:?}"
        );
        assert!(!seg.contains("acct-b"), "{seg:?}");
        // fits its room at every width, never panics, never a bare separator
        for avail in 0..120 {
            let s = strip_ansi(&quota_segment(&data, Q_NOW, avail, false, &c));
            assert!(s.is_empty() || vis(&s) <= avail, "avail {avail}: {s:?}");
            assert_ne!(s.trim(), "·", "avail {avail}");
        }
        // narrowest form: alias and value only
        let tight = strip_ansi(&quota_segment(&data, Q_NOW, 3 + vis("work 62%"), false, &c));
        assert_eq!(tight, " · work 62%");
    }

    #[test]
    fn mirror_band_drops_the_own_account_entry() {
        // operator via PM 01M8VVB0A9: the own 7d is already on the bars from stdin
        // `rate_limits`; the mirror hint must not repeat it. Same own-alias rule as
        // `read_others` on the G36 path.
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("quota/claude");
        std::fs::create_dir_all(&d).unwrap();
        let now = Q_NOW;
        for alias in ["personal", "work"] {
            let rec = serde_json::json!({"schema": "fleet.quota/1", "provider": "claude", "alias": alias,
                "visibility": "L3", "host_role": "agent", "refusal": null, "token_state": "unknown",
                "token_state_at": null, "token_issued_at": null, "token_expires_at": null,
                "windows": [{"kind": "weekly", "utilization": 0.77, "used": null, "limit": null, "unit": null,
                    "resets_at": now + 18000, "source": "passive", "observed_at": now - 60}]});
            let row = serde_json::json!({"writer_courier": "local", "host_role": "agent",
                "observed_at_hub": null, "skewed": false, "record": rec});
            let view = serde_json::json!({"schema": "fleet.quota-view/1", "namespace": null,
                "hub_offset": 0, "rows": [row]});
            std::fs::write(d.join(format!("{alias}.json")), view.to_string()).unwrap();
        }
        let entries =
            crate::usage::quota_mirror_read::load_from(t.path(), now).expect("quota dir exists");
        assert_eq!(entries.len(), 2, "{entries:?}");

        // no login (empty own alias): nothing is dropped
        let all = drop_own_mirror_entry(entries, &[]);
        assert_eq!(all.len(), 2, "{all:?}");

        let kept = drop_own_mirror_entry(all, &["personal"]);
        assert!(!kept.iter().any(|e| e.alias == "personal"), "{kept:?}");
        assert!(kept.iter().any(|e| e.alias == "work"), "{kept:?}");
        // several aliases at once (a confirmed pool with two aliases): both dropped
        let entries =
            crate::usage::quota_mirror_read::load_from(t.path(), now).expect("quota dir exists");
        let kept = drop_own_mirror_entry(entries, &["personal", "work"]);
        assert!(kept.is_empty(), "{kept:?}");
    }

    #[test]
    fn quota_segment_with_an_empty_mirror_says_no_data() {
        let data = StatusInput {
            others: vec![quota_snap("acct-b", 0.81, Q_NOW + 7200)],
            mirror: Some(vec![]),
            mirror_no_data: true,
            ..Default::default()
        };
        let want = crate::usage::quota_view::Tr::current().t("quota.sl_no_others", &[]);
        let got = strip_ansi(&quota_segment(
            &data,
            Q_NOW,
            200,
            false,
            &Contract::default(),
        ));
        assert_eq!(got, format!(" · {want}"));
        // too narrow: the chip is simply dropped
        assert_eq!(
            quota_segment(&data, Q_NOW, 5, false, &Contract::default()),
            ""
        );
    }

    #[test]
    fn own_only_mirror_filtered_to_empty_draws_no_others_chip() {
        let data = StatusInput {
            mirror: Some(vec![]),
            mirror_no_data: false,
            ..Default::default()
        };
        assert_eq!(
            quota_segment(&data, Q_NOW, 200, false, &Contract::default()),
            ""
        );
    }

    #[test]
    fn no_data_chip_fits_exactly_or_not_at_all() {
        let text = "ab無";
        let w = 3 + vis(text);
        assert_eq!(strip_ansi(&no_data_chip(text, w)), format!(" · {text}"));
        assert_eq!(no_data_chip(text, w - 1), "");
    }

    #[test]
    fn no_5h_chip_guards() {
        let n5 = crate::usage::quota_view::Tr::current().t("quota.sl_no_5h", &[]);
        let mk = || StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            seven_day_pct: Some(0.5),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            ..Default::default()
        };
        assert!(compact_lines(&mk(), 200)[0].contains(&n5));
        let mut d = mk();
        d.reading_unverified = true;
        assert!(compact_lines(&d, 200)[0].contains(&n5));
        d.seven_day_pct = None;
        let line = compact_lines(&d, 200)[0].clone();
        assert!(!line.contains(&n5) && line.contains(NO_READING_LABEL));
        let mut d = mk();
        d.stale_for_s = Some(600);
        assert!(!compact_lines(&d, 200)[0].contains(&n5));
        let mut d = mk();
        d.five_hour_resets_at = Some(chrono::Utc::now().timestamp() + 600);
        assert!(!compact_lines(&d, 200)[0].contains(&n5));
    }

    #[test]
    fn zh_tw_locale_keeps_one_line_within_width() {
        crate::usage::quota_view::TEST_LOCALE.with(|c| *c.borrow_mut() = Some("zh-TW".into()));
        let data = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/專案".into()),
            seven_day_pct: Some(0.5),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            mirror: Some(vec![]),
            mirror_no_data: true,
            ..Default::default()
        };
        let wide = compact_lines(&data, 200);
        let mut bad = Vec::new();
        let mut rows = vec![];
        for w in [30usize, 45, 60, 80, 100, 200] {
            rows.push((w, compact_lines(&data, w)));
        }
        crate::usage::quota_view::TEST_LOCALE.with(|c| *c.borrow_mut() = None);
        assert!(wide[0].contains("5h 未提供") && wide[0].contains("其他帳號 無資料"));
        for (w, l) in rows {
            if l.len() != 1 || ansi_vis(&l[0]) > w {
                bad.push((w, l));
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }

    #[test]
    fn no_data_chips_in_the_line_and_mirror_none_unchanged() {
        let tr = crate::usage::quota_view::Tr::current();
        let (n5, no) = (tr.t("quota.sl_no_5h", &[]), tr.t("quota.sl_no_others", &[]));
        let mk = |mirror: Option<Vec<_>>| StatusInput {
            mirror_no_data: mirror.as_ref().is_some_and(|m| m.is_empty()),
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/p".into()),
            // B92: synthetic branch, or the width budget depends on the checkout's real name
            // (short "develop" on the main clone hides the 7d chip at w=40; long feature names do not).
            branch: Some("dev".into()),
            ahead_behind: Some((5, 0)),
            seven_day_pct: Some(0.5),
            seven_day_resets_at: Some(chrono::Utc::now().timestamp() + 10 * 3600),
            mirror,
            ..Default::default()
        };
        let base = mk(None);
        // (a)+(b): no five_hour and an empty mirror
        let empty = mk(Some(vec![]));
        let lines = compact_lines(&empty, 200);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains(&n5), "{lines:?}");
        assert!(lines[0].contains(&no), "{lines:?}");
        // (c): mirror None keeps the old behaviour: no "others no data" chip
        let none = compact_lines(&base, 200);
        assert!(!none[0].contains(&no), "{none:?}");
        assert!(none[0].contains(&n5), "{none:?}");
        // (d): narrow widths stay one line and lose the chips first
        for w in [30usize, 40, 50, 60, 70, 80, 100] {
            let l = compact_lines(&empty, w);
            assert_eq!(l.len(), 1, "w={w} {l:?}");
            assert!(ansi_vis(&l[0]) <= w, "w={w} {l:?}");
            if l[0].contains(&n5) {
                // the others chip goes before the 5h one
                assert!(l[0].contains("7d"), "w={w} {l:?}");
            }
            if l[0].contains(&no) {
                assert!(l[0].contains(&n5), "w={w} {l:?}");
            }
        }
        let tight = compact_lines(&empty, 40);
        // With ahead/branch pinned (B92) the quota segment can be cut mid-chip
        // at w=40 after the pool chip; the no-data chips must still be the
        // first to go, and the loop above checks their order against "7d".
        assert!(
            !tight[0].contains(&n5) && !tight[0].contains(&no),
            "{tight:?}"
        );
    }

    #[test]
    fn others_segment_one_yellow_per_row_red_at_95() {
        // the ambient env may set NO_COLOR (no test does any more, B46)
        if !color_enabled() {
            return; // NO_COLOR set for this test run: nothing coloured to check
        }
        let esc = |(r, g, b): Rgb| format!("\x1b[38;2;{r};{g};{b}m");
        // 2 days into the week: 88 % and 84 % both project past 100 % (short)
        let left = 5 * 86400;
        let others = [
            quota_snap("acct-r", 0.97, Q_NOW + left),
            quota_snap("acct-y", 0.88, Q_NOW + left),
            quota_snap("acct-z", 0.84, Q_NOW + left),
        ];
        let seg = others_segment(
            &others,
            &Default::default(),
            Q_NOW,
            200,
            false,
            &Contract::default(),
        );
        assert_eq!(seg.matches(&esc(BAR_MID)).count(), 1, "{seg:?}");
        assert_eq!(seg.matches(&esc(BAR_HIGH)).count(), 1, "{seg:?}");
        assert!(
            seg.contains("\x1b[1m"),
            "the second short account is bold: {seg:?}"
        );
    }

    fn ident(alias: &str, email: Option<&str>) -> crate::usage::alias::Identity {
        crate::usage::alias::Identity {
            alias: alias.into(),
            org: None,
            org_id: None,
            email: email.map(str::to_string),
            tier: crate::usage::alias::IdentityTier::Present,
        }
    }

    #[test]
    fn an_overrun_past_the_cap_is_filed_as_the_cap() {
        // fleet 01M7PDG6: used_percentage 180 must not write a pct the reader refuses
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let mut data = StatusInput {
            five_hour_pct: Some(1.8),
            five_hour_resets_at: Some(Q_NOW + 3600),
            ..Default::default()
        };
        record_quota(
            &mut data,
            &dir,
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            "sess-1",
            Q_NOW * 1000,
        );
        let got = crate::usage::quota::read_own(&dir, "acct-a").unwrap();
        assert_eq!(
            got.five_hour.map(|w| w.pct),
            Some(crate::usage::quota::PCT_CAP)
        );
    }

    #[test]
    fn own_row_never_shows_a_window_past_its_reset() {
        // the file holds a 5h window that reset 30h ago; CC now sends only 7d
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let mut old = quota_snap("acct-a", 0.7, Q_NOW + 86400);
        old.five_hour = Some(crate::usage::quota::Window {
            pct: 0.99,
            resets_at: Q_NOW - 30 * 3600,
            seen: Some(crate::usage::quota::Seen {
                at_ms: now_ms - 31 * 3600 * 1000,
                session: "sess-0".into(),
            }),
        });
        crate::live::write_live_json(&dir, "acct-a.json", &old.to_json()).unwrap();
        let mut data = StatusInput {
            seven_day_pct: Some(0.77),
            seven_day_resets_at: Some(Q_NOW + 86400),
            ..Default::default()
        };
        record_quota(
            &mut data,
            &dir,
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            "sess-1",
            now_ms,
        );
        assert_eq!(data.five_hour_pct, None);
        assert_eq!(data.five_hour_resets_at, None);
        assert_eq!(data.seven_day_pct, Some(0.77));
    }

    #[test]
    fn only_a_run_with_rate_limits_registers_its_session() {
        // B125: alternating sessions of one account both stay in the file
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let run = |session: &str, pct: Option<f64>, at: i64| {
            let mut data = StatusInput {
                seven_day_pct: pct,
                seven_day_resets_at: pct.map(|_| Q_NOW + 86400),
                ..Default::default()
            };
            record_quota(
                &mut data,
                &dir,
                Some(&ident("acct-a", None)),
                "1a2b3c4d",
                session,
                at,
            );
        };
        let ids = || -> Vec<String> {
            let snap = crate::usage::quota::read_own(&dir, "acct-a").unwrap();
            let mut ids: Vec<String> = snap.seen_sessions.into_iter().map(|s| s.session).collect();
            ids.sort();
            ids
        };
        run("sess-1", Some(0.75), now_ms);
        run("sess-3", None, now_ms + 500);
        assert_eq!(ids(), ["sess-1"]);
        run("sess-2", Some(0.48), now_ms + 1000);
        run("sess-1", Some(0.75), now_ms + 2000);
        run("sess-2", Some(0.48), now_ms + 3000);
        assert_eq!(ids(), ["sess-1", "sess-2"]);
    }

    #[test]
    fn a_window_stdin_lacks_is_never_filled_from_the_file_render() {
        // the idle seat of 2026-12-09: stdin had only the week, the render spliced a 5h in
        let mut data = StatusInput {
            five_hour_pct: Some(0.07),
            five_hour_resets_at: Some(5_000),
            seven_day_pct: Some(0.77),
            seven_day_resets_at: Some(9_000),
            ..Default::default()
        };
        apply_own_reading(&mut data, (None, None, Some(0.01), Some(8_000)), None);
        assert_eq!(data.five_hour_pct, None);
        assert_eq!(data.seven_day_pct, Some(0.01));
    }

    #[test]
    fn a_carried_reading_ages_from_when_it_was_last_filed() {
        // the idle seat after a login switch: its token's value is re-sent for hours
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let t0 = Q_NOW * 1000;
        let week = Q_NOW + 6 * 86400;
        let only_week = || StatusInput {
            seven_day_pct: Some(0.01),
            seven_day_resets_at: Some(week),
            ..Default::default()
        };
        let render = |alias: &str, at: i64| {
            let mut data = only_week();
            record_quota(
                &mut data,
                &dir,
                Some(&ident(alias, None)),
                "1a2b3c4d",
                "sess-idle",
                at,
            );
            data
        };
        render("acct-aaaaaaaa", t0);
        // the login now names B, whose own file has a fresh reading of the same week window
        let mut b = quota_snap("acct-bbbbbbbb", 0.93, week);
        b.written_at_ms = t0 + 17 * 3_600_000;
        crate::live::write_live_json(&dir, "acct-bbbbbbbb.json", &b.to_json()).unwrap();
        let later = render("acct-bbbbbbbb", t0 + 17 * 3_600_000);
        assert_eq!(later.reading_at_ms, Some(t0));
    }

    #[test]
    fn an_old_reading_keeps_dim_last_known_bars_with_an_age_tag() {
        let hour = 3_600_000;
        assert_eq!(stale_for_s(Some(0), None, 2 * hour), None);
        assert_eq!(stale_for_s(Some(0), None, 17 * hour), Some(17 * 3600));
        assert_eq!(stale_for_s(None, None, 17 * hour), None);
        assert_eq!(fmt_age(1800), "30分鐘");
        assert_eq!(fmt_age(17 * 3600), "17小時");
        let far = chrono::Utc::now().timestamp() + 86_400;
        let mut out = Vec::new();
        let data = StatusInput {
            stale_for_s: Some(17 * 3600),
            five_hour_pct: Some(0.07),
            five_hour_resets_at: Some(chrono::Utc::now().timestamp() - 60),
            seven_day_pct: Some(0.41),
            seven_day_resets_at: Some(far),
            ..Default::default()
        };
        render_line(&mut out, &data, 200).unwrap();
        let line = String::from_utf8(out).unwrap();
        let plain = strip_ansi(&line);
        assert!(plain.contains("讀數過期 17小時前"), "{plain:?}");
        // 7d still drawn with its last-known value, one line only
        assert!(plain.contains("41%"), "{plain:?}");
        assert!(!plain.contains('\n') || plain.trim_end().lines().count() == 1);
        // the 5h window already reset: no percentage
        assert!(!plain.contains("7%"), "{plain:?}");
        assert!(plain.contains("5h ─"), "{plain:?}");
    }

    #[test]
    fn version_compare_is_numeric_and_the_chip_shows_running_then_latest() {
        assert!(version_newer("2.1.354", "2.1.341"));
        assert!(version_newer("2.1.100", "2.1.99"));
        assert!(!version_newer("2.1.341", "2.1.354"));
        assert!(!version_newer("2.1.354", "2.1.354"));
        let chip = |version: &str, latest: &str| {
            let d = StatusInput {
                version: Some(version.into()),
                latest_version: Some(latest.into()),
                update_available: version_newer(latest, version),
                ..Default::default()
            };
            let (s, w) = render_version(&d, DELIM, true);
            let p = strip_ansi(&s);
            assert_eq!(vis(&p), w);
            p
        };
        assert_eq!(chip("2.1.341", "2.1.354"), "v2.1.341 ⬆ v2.1.354");
        assert_eq!(chip("2.1.354", "2.1.354"), "v2.1.354");
        // running newer than the highest installed: no arrow
        assert_eq!(chip("2.1.360", "2.1.354"), "v2.1.360");
        let d = StatusInput {
            version: Some("2.1.341".into()),
            latest_version: Some("2.1.354".into()),
            update_available: true,
            ..Default::default()
        };
        assert_eq!(strip_ansi(&render_version(&d, DELIM, false).0), "v2.1.341");
        // tight width: the suffix goes first, the plain chip stays while it fits
        let mut wide = Vec::new();
        render_line(&mut wide, &d, 200).unwrap();
        assert!(strip_ansi(&String::from_utf8(wide).unwrap()).contains("v2.1.341 ⬆ v2.1.354"));
    }

    #[test]
    fn a_version_with_a_newline_space_or_escape_is_refused_and_the_line_stays_one() {
        for ok in ["2.1.354", "2.1.354-beta.1", "10.0.0+build5"] {
            assert!(valid_version(ok), "{ok}");
        }
        for bad in [
            "2.1.354\nextra",
            "2.1.354 extra",
            "2.1.354\x1b[31m",
            "2.1.354\r",
            "",
            "v2.1",
            "2..1",
            "2.1.3-\n",
        ] {
            assert!(!valid_version(bad), "{bad:?}");
        }
        // an installed dir name with a newline never wins; a bad /proc path is no version
        let t = tempfile::tempdir().unwrap();
        for v in ["2.1.9", "2.9.9\nx"] {
            std::fs::create_dir(t.path().join(v)).unwrap();
        }
        assert_eq!(
            highest_installed_version(t.path()).as_deref(),
            Some("2.1.9")
        );
        assert_eq!(extract_claude_ver("/a/versions/2.1.3\nx/claude"), None);
        // the chip rendered from a refused stdin version falls back and stays one line
        let d = StatusInput {
            version: None,
            latest_version: Some("2.1.9".into()),
            ..Default::default()
        };
        let mut out = Vec::new();
        render_line(&mut out, &d, 200).unwrap();
        let line = String::from_utf8(out).unwrap();
        assert_eq!(line.trim_end_matches('\n').matches('\n').count(), 0);
        assert!(strip_ansi(&line).contains("v2.1.9"));
    }

    #[test]
    fn the_highest_installed_dir_wins_by_number_not_by_string() {
        let t = tempfile::tempdir().unwrap();
        for v in ["2.1.99", "2.1.100", "2.1.9"] {
            std::fs::create_dir(t.path().join(v)).unwrap();
        }
        assert_eq!(
            highest_installed_version(t.path()).as_deref(),
            Some("2.1.100")
        );
        assert_eq!(highest_installed_version(&t.path().join("none")), None);
    }

    #[test]
    fn an_idle_seat_with_a_dead_window_takes_the_live_one_from_the_login_file() {
        let now = 1_000_000;
        let mut d = StatusInput {
            five_hour_pct: Some(0.90),
            five_hour_resets_at: Some(now - 100),
            seven_day_pct: Some(0.50),
            seven_day_resets_at: Some(now + 5_000),
            ..Default::default()
        };
        adopt_fresher_disk_windows(
            &mut d,
            (
                Some(0.04),
                Some(now + 18_000),
                Some(0.60),
                Some(now + 9_000),
            ),
            now,
        );
        assert_eq!(
            (d.five_hour_pct, d.five_hour_resets_at),
            (Some(0.04), Some(now + 18_000))
        );
        // the 7d window of the seat is still running: untouched
        assert_eq!(
            (d.seven_day_pct, d.seven_day_resets_at),
            (Some(0.50), Some(now + 5_000))
        );
    }

    /// PM 01MAEBTZ: the same reading arriving every time for 3 hours (every stdin carries it) is
    /// received, not stale: the clock is when the input last carried a reading, not when the value
    /// last changed.
    #[test]
    fn an_unchanged_reading_received_every_time_for_three_hours_is_never_expired() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let t0 = Q_NOW * 1000;
        let hour = 3_600_000;
        let week = Q_NOW + 3 * 86_400;
        let mut org = ident("acct-aaaaaaaa", None);
        org.org = Some("cookys".into());
        for step in 0..=12 {
            let at_ms = t0 + step * 15 * 60_000; // every 15 min, 3 h in all
            let mut d = StatusInput {
                seven_day_pct: Some(0.32),
                seven_day_resets_at: Some(week),
                ..Default::default()
            };
            record_quota(&mut d, &dir, Some(&org), "1a2b3c4d", "sess-1", at_ms);
            let snaps = crate::usage::quota::read_all(&dir);
            let matched = snaps.iter().find(|s| s.alias == "acct-aaaaaaaa");
            d.stale_for_s = stale_for_s(d.reading_at_ms, matched, at_ms);
            assert_eq!(d.stale_for_s, None, "step {step}");
            let mut out = Vec::new();
            render_line(&mut out, &d, 200).unwrap();
            let plain = strip_ansi(&String::from_utf8(out).unwrap());
            assert!(!plain.contains("過期"), "step {step}: {plain:?}");
            assert!(plain.contains("32%"), "step {step}: {plain:?}");
        }
        let _ = hour;
    }

    /// The reverse: nothing received (the file's last observation is old) is expired, and the
    /// file's `seen` being old does not matter while it keeps being observed.
    #[test]
    fn expired_only_when_nothing_was_received() {
        let hour = 3_600_000;
        let mut f = quota_snap("acct-a", 0.32, Q_NOW + 86_400);
        f.seven_day.as_mut().unwrap().seen = Some(crate::usage::quota::Seen {
            at_ms: 0,
            session: "s".into(),
        });
        f.observed_at_ms = Some(4 * hour); // observed again, value unchanged since 0
        assert_eq!(stale_for_s(None, Some(&f), 4 * hour + 1000), None);
        f.observed_at_ms = Some(0);
        assert_eq!(stale_for_s(None, Some(&f), 4 * hour), Some(4 * 3600));
    }

    /// An absent 5h window in stdin is not received: only the "no data" chip is drawn for it (not
    /// filled from a file) while the 7d one is.
    #[test]
    fn a_missing_five_hour_window_in_stdin_is_not_drawn() {
        let file = quota_snap("acct-a", 0.32, Q_NOW + 86_400);
        let mut d = StatusInput {
            five_hour_pct: Some(0.59),
            five_hour_resets_at: Some(Q_NOW + 100),
            ..Default::default()
        };
        apply_own_reading(
            &mut d,
            (None, None, Some(0.32), Some(Q_NOW + 86_400)),
            Some(&file),
        );
        assert_eq!(d.five_hour_pct, None);
        assert_eq!(d.seven_day_pct, Some(0.32));
        let mut out = Vec::new();
        render_line(&mut out, &d, 200).unwrap();
        let text = strip_ansi(&String::from_utf8(out).unwrap());
        let chip = crate::usage::quota_view::Tr::current().t("quota.sl_no_5h", &[]);
        assert!(text.contains(&chip), "{text:?}");
        assert!(!text.contains("5h ▱") && !text.contains("5h ▰"), "{text:?}");
    }

    /// Operator screen 2026-12: running 2.1.354 while `claude --version` answers 2.1.340 must
    /// never show an update arrow.
    #[test]
    fn an_older_latest_never_shows_the_update_arrow() {
        assert!(!update_available(Some("2.1.354"), Some("2.1.340")));
        assert!(update_available(Some("2.1.340"), Some("2.1.354")));
        assert!(!update_available(None, Some("2.1.354")));
        let d = StatusInput {
            version: Some("2.1.354".into()),
            latest_version: Some("2.1.340".into()),
            update_available: update_available(Some("2.1.354"), Some("2.1.340")),
            ..Default::default()
        };
        let mut out = Vec::new();
        render_line(&mut out, &d, 200).unwrap();
        let plain = strip_ansi(&String::from_utf8(out).unwrap());
        assert!(plain.contains("v2.1.354") && !plain.contains('⬆') && !plain.contains("2.1.340"));
    }

    #[test]
    fn pool_conflict_helpers_and_skip() {
        // A reading that contradicts the file is a `reading_conflict` skip instead.
        for skip in [
            SKIP_POOL_UNCONFIRMED,
            SKIP_ACCOUNT_UNVERIFIED,
            SKIP_READING_CONFLICT,
            SKIP_UNVERIFIED,
            SKIP_SESSION_CARRY,
            SKIP_NO_ORG_ID,
        ] {
            assert!(skip_is_unverified(Some(skip)), "{skip}");
        }
        assert!(!skip_is_unverified(Some(SKIP_NO_RATE_LIMITS)));
        assert!(!skip_is_unverified(None));
    }

    #[test]
    fn two_seats_of_one_account_read_the_same_seven_day_figure_inside_a_window() {
        let at = Q_NOW + 86_400;
        let file = quota_snap("acct-a", 0.96, at);
        let mine = |pct: f64, at: i64| {
            let mut d = StatusInput::default();
            apply_own_reading(&mut d, (None, None, Some(pct), Some(at)), Some(&file));
            d.seven_day_pct
        };
        // an idle seat (90 %) and the busy one (96 %) both show the file's higher value
        assert_eq!(mine(0.90, at), Some(0.96));
        assert_eq!(mine(0.96, at), Some(0.96));
        // a seat above the file keeps its own
        assert_eq!(mine(0.97, at), Some(0.97));
        // another window is not lifted by the old window's high value
        assert_eq!(mine(0.03, at + 7 * 86_400), Some(0.03));
    }

    #[test]
    fn no_rate_limits_after_a_reply_says_no_percentage_source() {
        let row = |data: StatusInput| {
            let mut out = Vec::new();
            render_line(&mut out, &data, 200).unwrap();
            String::from_utf8(out).unwrap()
        };
        let line = row(StatusInput {
            context_pct: Some(0.26),
            context_tokens: Some(262_707),
            ..Default::default()
        });
        assert!(line.contains("無百分比來源 262k tok"), "{line:?}");
        assert!(!line.contains("0%"), "{line:?}");
        // before the first reply nothing is claimed
        let fresh = row(StatusInput {
            context_pct: Some(0.0),
            ..Default::default()
        });
        assert!(!fresh.contains(NO_PCT_SOURCE), "{fresh:?}");
        // a session with a reading never says it
        let read = row(StatusInput {
            context_pct: Some(0.26),
            five_hour_pct: Some(0.10),
            ..Default::default()
        });
        assert!(!read.contains(NO_PCT_SOURCE), "{read:?}");
    }

    #[test]
    fn record_quota_diag_names_why_nothing_was_written() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let limits = || StatusInput {
            seven_day_pct: Some(0.75),
            seven_day_resets_at: Some(Q_NOW + 86400),
            ..Default::default()
        };
        let a = ident("acct-a", None);
        // stdin without rate_limits
        let (_, why) = record_quota_diag(
            &mut StatusInput::default(),
            &dir,
            Some(&a),
            "1a2b3c4d",
            "s1",
            now_ms,
        );
        assert_eq!(why, Some(SKIP_NO_RATE_LIMITS));
        // no login
        let (_, why) = record_quota_diag(&mut limits(), &dir, None, "1a2b3c4d", "s1", now_ms);
        assert_eq!(why, Some(SKIP_NO_LOGIN));
        // the first reading of a session with no file to match is held, not filed
        let (_, why) = record_quota_diag(&mut limits(), &dir, Some(&a), "1a2b3c4d", "s2", now_ms);
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert!(!dir.join("acct-a.json").exists());
        // a new response on the same account is merged: no skip reason
        let mut next = limits();
        next.seven_day_pct = Some(0.76);
        // a new response alone is no evidence; a process begun under this login is
        next.session_started_ms = Some(now_ms);
        let (_, why) = record_quota_diag(&mut next, &dir, Some(&a), "1a2b3c4d", "s2", now_ms + 500);
        assert_eq!(why, None);
        assert!(dir.join("acct-a.json").exists());
        // same session, same reading, now under another alias: the pre-switch carry-over
        let b = ident("acct-b", None);
        let (_, why) =
            record_quota_diag(&mut next, &dir, Some(&b), "1a2b3c4d", "s2", now_ms + 1000);
        assert_eq!(why, Some(SKIP_SESSION_CARRY));
        assert!(!dir.join("acct-b.json").exists());
    }

    // ── seen_at_ms follows new responses, not value changes (fleet 01MANDJ9NQG1PSYWY04RJ6BBNB) ──

    /// One statusline run of `sess` on `acct-a`: 7d window only, `api` = stdin cumulative API time.
    fn api_run(dir: &std::path::Path, sess: &str, pct: f64, api: i64, now_ms: i64, born: i64) {
        let mut d = StatusInput {
            seven_day_pct: Some(pct),
            seven_day_resets_at: Some(Q_NOW + 6 * 86400),
            session_started_ms: Some(born),
            api_ms: Some(api),
            ..Default::default()
        };
        let (_, why) = record_quota_diag(
            &mut d,
            dir,
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            sess,
            now_ms,
        );
        assert_ne!(why, Some(SKIP_UNVERIFIED), "{sess} held");
    }

    fn seven_seen(dir: &std::path::Path) -> (i64, String) {
        let s = crate::usage::quota::read_own(dir, "acct-a")
            .unwrap()
            .seven_day
            .unwrap()
            .seen
            .unwrap();
        (s.at_ms, s.session)
    }

    #[test]
    fn same_pct_with_a_new_response_refreshes_seen_at() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let t0 = Q_NOW * 1000;
        api_run(&dir, "s1", 0.75, 1_000, t0, t0);
        assert_eq!(seven_seen(&dir).0, t0);
        api_run(&dir, "s1", 0.75, 2_500, t0 + 60_000, t0);
        assert_eq!(seven_seen(&dir).0, t0 + 60_000);
    }

    /// The affected account: five_hour at 0 % with no `resets_at` (no window), only seven_day forms one.
    #[test]
    fn a_new_response_refreshes_seen_at_when_only_seven_day_forms_a_window() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let t0 = Q_NOW * 1000;
        let run = |api: i64, now_ms: i64| {
            let mut d = StatusInput {
                five_hour_pct: Some(0.0),
                five_hour_resets_at: None,
                seven_day_pct: Some(0.75),
                seven_day_resets_at: Some(Q_NOW + 6 * 86400),
                session_started_ms: Some(t0),
                api_ms: Some(api),
                ..Default::default()
            };
            let (_, why) = record_quota_diag(
                &mut d,
                &dir,
                Some(&ident("acct-a", None)),
                "1a2b3c4d",
                "s1",
                now_ms,
            );
            assert_ne!(why, Some(SKIP_UNVERIFIED));
        };
        run(1_000, t0);
        run(1_000, t0 + 30_000);
        let snap = crate::usage::quota::read_own(&dir, "acct-a").unwrap();
        assert!(snap.five_hour.is_none());
        assert_eq!(
            snap.seven_day
                .as_ref()
                .unwrap()
                .seen
                .as_ref()
                .unwrap()
                .at_ms,
            t0
        );
        run(2_000, t0 + 60_000);
        let snap = crate::usage::quota::read_own(&dir, "acct-a").unwrap();
        assert_eq!(snap.seven_day.unwrap().seen.unwrap().at_ms, t0 + 60_000);
    }

    #[test]
    fn same_pct_without_a_new_response_keeps_seen_at() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let t0 = Q_NOW * 1000;
        api_run(&dir, "s1", 0.75, 1_000, t0, t0);
        // an idle redraw: same API time
        api_run(&dir, "s1", 0.75, 1_000, t0 + 60_000, t0);
        assert_eq!(seven_seen(&dir).0, t0);
    }

    #[test]
    fn an_idle_session_rewriting_does_not_overwrite_a_busy_sessions_newer_time() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let t0 = Q_NOW * 1000;
        api_run(&dir, "s1", 0.75, 1_000, t0, t0);
        api_run(&dir, "s2", 0.75, 500, t0 + 10_000, t0);
        // busy s1: a new response, same pct
        api_run(&dir, "s1", 0.75, 2_000, t0 + 100_000, t0);
        assert_eq!(seven_seen(&dir), (t0 + 100_000, "s1".to_string()));
        // idle s2 redraws (same API time): its older time loses
        api_run(&dir, "s2", 0.75, 500, t0 + 200_000, t0);
        assert_eq!(seven_seen(&dir), (t0 + 100_000, "s1".to_string()));
    }

    // ── a process that outlives a login switch (fleet 01MAHMVW37Q0KXVBYRAZ1HJ5XE) ──
    // Raw `record_quota_diag` throughout: no seeded session entry, the real first-reading gate.

    type Win = Option<(f64, i64)>;

    fn hold_run(
        dir: &std::path::Path,
        alias: &str,
        sess: &str,
        (five, seven): (Win, Win),
        started: Option<i64>,
        now_ms: i64,
    ) -> (StatusInput, Option<&'static str>) {
        let mut d = StatusInput {
            five_hour_pct: five.map(|w| w.0),
            five_hour_resets_at: five.map(|w| w.1),
            seven_day_pct: seven.map(|w| w.0),
            seven_day_resets_at: seven.map(|w| w.1),
            session_started_ms: started,
            ..Default::default()
        };
        let stdin = own_windows(&d);
        let (_, why) = record_quota_diag(
            &mut d,
            dir,
            Some(&ident(alias, None)),
            "1a2b3c4d",
            sess,
            now_ms,
        );
        d.reading_unverified = skip_is_unverified(why);
        d.own_org = Some("login-org".into());
        let disk = own_windows(&d);
        settle_own_bars(&mut d, stdin, None, disk, now_ms / 1000);
        (d, why)
    }

    fn own_windows(d: &StatusInput) -> StdinReading {
        (
            d.five_hour_pct,
            d.five_hour_resets_at,
            d.seven_day_pct,
            d.seven_day_resets_at,
        )
    }

    /// An unverified row draws the process's own number and never the login's name.
    fn assert_own_unconfirmed(d: &StatusInput, pct: &str) {
        let line = strip_ansi(&row_of(d));
        assert!(line.contains(POOL_UNCONFIRMED), "{line:?}");
        assert!(line.contains(pct), "{line:?}");
        assert!(!line.contains("login-org"), "{line:?}");
        assert!(
            !line.contains(NO_READING_LABEL) && !line.contains(READING_EXPIRED_LABEL),
            "{line:?}"
        );
    }

    fn seven(pct: f64, at: i64) -> (Win, Win) {
        (None, Some((pct, at)))
    }

    fn file_text(dir: &std::path::Path, alias: &str) -> Option<String> {
        std::fs::read_to_string(dir.join(format!("{alias}.json"))).ok()
    }

    fn row_of(d: &StatusInput) -> String {
        let mut out = Vec::new();
        render_line(&mut out, d, 120).unwrap();
        String::from_utf8(out).unwrap()
    }

    /// The process started on A (7d 32 %, window T1); the login file now says B and the
    /// session record is gone (expired). Every A response, however its percentage moves, must
    /// stay out of B's file: B with its own record keeps it byte for byte, B with none gets no
    /// file. The row draws A's own number, unconfirmed. A process begun under B's login does file (the start).
    #[test]
    fn an_expired_session_record_after_a_login_switch_files_nothing_under_the_new_account() {
        let (t1, t_b) = (Q_NOW + 86400, Q_NOW + 6 * 86400);
        for b_has_record in [true, false] {
            let base = tempfile::tempdir().unwrap();
            let dir = base.path().join("codeforge/usage/quota");
            let now_ms = Q_NOW * 1000;
            if b_has_record {
                // B's own record, written by a process begun under B's login
                let (_, why) = hold_run(
                    &dir,
                    "acct-b",
                    "sess-y",
                    seven(0.76, t_b),
                    Some(now_ms),
                    now_ms,
                );
                assert_eq!(why, None);
            }
            let before = file_text(&dir, "acct-b");
            assert_eq!(before.is_some(), b_has_record);
            // sess-x began on A long ago (no transcript evidence); its entry expired
            let late = now_ms + crate::usage::quota::MAX_AGE_MS + 5_000;
            let old = Some(now_ms - 86_400_000);
            for (i, pct) in [0.32, 0.33, 0.35].into_iter().enumerate() {
                let at = late + 1_000 * i as i64;
                let (d, why) = hold_run(&dir, "acct-b", "sess-x", seven(pct, t1), old, at);
                assert_eq!(why, Some(SKIP_UNVERIFIED), "b={b_has_record} i={i}");
                assert_eq!(
                    file_text(&dir, "acct-b"),
                    before,
                    "B's file must not change"
                );
                assert_own_unconfirmed(&d, &format!("{:.0}%", pct * 100.0));
                assert!(!row_of(&d).contains("76%"), "B's bar on A's row");
            }
            if b_has_record {
                // B's own response in B's window fits B's file: filed
                let (_, why) = hold_run(
                    &dir,
                    "acct-b",
                    "sess-x",
                    seven(0.80, t_b),
                    old,
                    late + 9_000,
                );
                assert_eq!(why, None);
            }
            // a new process under B's login (transcript newer than the login's first sighting)
            let (_, why) = hold_run(
                &dir,
                "acct-b",
                "sess-z",
                seven(0.05, t_b),
                Some(late),
                late + 10_000,
            );
            assert_eq!(why, None);
            let v: serde_json::Value =
                serde_json::from_str(&file_text(&dir, "acct-b").unwrap()).unwrap();
            assert_eq!(v["seven_day"]["resets_at"], t_b);
        }
    }

    /// Regression and the all-windows rule: a reading whose carried windows all match the
    /// account's file is filed without evidence of a start; one matching on 5h but not on 7d is
    /// held; a window the reading lacks is no contradiction.
    #[test]
    fn a_reading_is_filed_only_when_every_window_it_carries_fits_the_accounts_file() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let (f, w) = (Q_NOW + 3600, Q_NOW + 86400);
        let old = Some(now_ms - 86_400_000);
        let (_, why) = hold_run(
            &dir,
            "acct-a",
            "sess-1",
            (Some((0.2, f)), Some((0.4, w))),
            Some(now_ms),
            now_ms,
        );
        assert_eq!(why, None);
        // both windows fit (within SAME_WINDOW_S)
        let (d, why) = hold_run(
            &dir,
            "acct-a",
            "sess-2",
            (Some((0.21, f + 30)), Some((0.45, w + 30))),
            old,
            now_ms + 1_000,
        );
        assert_eq!(why, None);
        assert!(!d.reading_unverified);
        // only the 7d window carried, and it fits
        let (_, why) = hold_run(
            &dir,
            "acct-a",
            "sess-3",
            seven(0.46, w),
            old,
            now_ms + 2_000,
        );
        assert_eq!(why, None);
        // 5h fits, 7d is another window: held, file untouched
        let before = file_text(&dir, "acct-a");
        let (d, why) = hold_run(
            &dir,
            "acct-a",
            "sess-4",
            (Some((0.99, f)), Some((0.99, w + 5 * 86400))),
            old,
            now_ms + 3_000,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_own_unconfirmed(&d, "99%");
        assert_eq!(file_text(&dir, "acct-a"), before);
    }

    /// An entry bound to A is not rebound to B on a new fingerprint alone: A's 5h window rolls
    /// while its 7d is unchanged, the reading fits neither file, and without evidence it is held
    /// with the binding and B's file untouched.
    #[test]
    fn a_session_bound_to_another_account_is_not_rebound_without_evidence() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let (f1, f2, w_a, w_b) = (
            Q_NOW + 3600,
            Q_NOW + 18000,
            Q_NOW + 86400,
            Q_NOW + 6 * 86400,
        );
        let old = Some(now_ms - 86_400_000);
        let both = |p: f64, f: i64, w: i64| (Some((p, f)), Some((p, w)));
        let (_, why) = hold_run(
            &dir,
            "acct-a",
            "sess-x",
            both(0.3, f1, w_a),
            Some(now_ms),
            now_ms,
        );
        assert_eq!(why, None);
        let (_, why) = hold_run(
            &dir,
            "acct-b",
            "sess-y",
            both(0.1, f2, w_b),
            Some(now_ms + 1_000),
            now_ms + 1_000,
        );
        assert_eq!(why, None);
        let b_before = file_text(&dir, "acct-b");
        let sessions = dir.parent().unwrap().join("sessions-1a2b3c4d.json");
        let bound_before = std::fs::read_to_string(&sessions).unwrap();
        assert!(bound_before.contains("acct-a"), "{bound_before}");
        // login is B now; sess-x (still A's token) reports a new 5h window, same 7d
        let (d, why) = hold_run(
            &dir,
            "acct-b",
            "sess-x",
            both(0.4, f2, w_a),
            old,
            now_ms + 5_000,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_own_unconfirmed(&d, "40%");
        assert_eq!(file_text(&dir, "acct-b"), b_before);
        assert_eq!(std::fs::read_to_string(&sessions).unwrap(), bound_before);
    }

    /// No grace: a process whose transcript predates the login's first sighting is held even
    /// 30 s before the switch; a process whose first screen (no rate_limits) made the sighting
    /// and whose transcript came with its first message is filed.
    #[test]
    fn only_a_transcript_not_older_than_the_logins_first_sighting_counts_as_begun_under_it() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let t = Q_NOW * 1000;
        let t_b = Q_NOW + 6 * 86400;
        let none = (None, None);
        // A was the login before
        let _ = hold_run(&dir, "acct-a", "sess-x", none, None, t - 100_000);
        // the new process's first screen sights B (no reading yet)
        let _ = hold_run(&dir, "acct-b", "sess-n", none, None, t);
        // the old process (transcript 30 s before the switch) answers with a response
        let (_, why) = hold_run(
            &dir,
            "acct-b",
            "sess-x",
            seven(0.3, t_b - 86400 * 5),
            Some(t - 30_000),
            t + 20_000,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert!(file_text(&dir, "acct-b").is_none());
        // the new process: transcript created by its first message after the first screen
        let (_, why) = hold_run(
            &dir,
            "acct-b",
            "sess-n",
            seven(0.05, t_b),
            Some(t + 5_000),
            t + 20_000,
        );
        assert_eq!(why, None);
        assert!(file_text(&dir, "acct-b").is_some());
    }

    /// A session filed under A, the login now B, the same reading redrawn: it is the old
    /// account's, so the row draws it unconfirmed and B gets no file.
    #[test]
    fn a_carried_reading_draws_its_own_number_without_the_login_name() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let at = Q_NOW + 86400;
        let _ = hold_run(
            &dir,
            "acct-a",
            "sess-x",
            seven(0.32, at),
            Some(now_ms),
            now_ms,
        );
        let (d, why) = hold_run(
            &dir,
            "acct-b",
            "sess-x",
            seven(0.32, at),
            Some(now_ms),
            now_ms + 5_000,
        );
        assert_eq!(why, Some(SKIP_SESSION_CARRY));
        assert!(d.reading_unverified);
        assert_own_unconfirmed(&d, "32%");
        assert!(file_text(&dir, "acct-b").is_none());
    }

    /// After a `/login` under a running seat, both kinds of seat keep showing what their own
    /// process was sent (PM 01MB4T9WK30N): a login seat (its reading held) and a token seat
    /// without an alias (pinned unattributed). Neither names the login nor writes a file.
    #[test]
    fn after_a_relogin_a_login_seat_and_a_token_seat_both_show_their_own_numbers() {
        let now_s = chrono::Utc::now().timestamp();
        let now_ms = now_s * 1000;
        let (f, w) = (now_s + 2 * 3600 + 30, now_s + 6 * 86400 + 30);
        for five in [Some((0.21, f)), None] {
            let base = tempfile::tempdir().unwrap();
            let dir = base.path().join("codeforge/usage/quota");
            let _ = hold_run(
                &dir,
                "acct-b",
                "sess-b",
                seven(0.76, w + 9000),
                Some(now_ms),
                now_ms,
            );
            let before = file_text(&dir, "acct-b");
            assert!(before.is_some());
            let old = Some(now_ms - 86_400_000);
            let win = (five, Some((0.32, w)));
            let (login, why) = hold_run(&dir, "acct-b", "sess-x", win, old, now_ms + 1_000);
            assert_eq!(why, Some(SKIP_UNVERIFIED));

            let mut token = StatusInput {
                five_hour_pct: five.map(|w| w.0),
                five_hour_resets_at: five.map(|w| w.1),
                seven_day_pct: Some(0.32),
                seven_day_resets_at: Some(w),
                session_started_ms: old,
                ..Default::default()
            };
            let stdin = own_windows(&token);
            let (_, why) = record_quota_diag(
                &mut token,
                &dir,
                Some(&ident("acct-c", None)),
                "1a2b3c4d",
                "sess-t",
                now_ms,
            );
            assert_eq!(why, Some(SKIP_UNVERIFIED));
            token.reading_unverified = skip_is_unverified(why);
            let disk = own_windows(&token);
            settle_own_bars(&mut token, stdin, None, disk, now_s);

            for d in [&login, &token] {
                assert_own_unconfirmed(d, "32%");
                let line = strip_ansi(&row_of(d));
                assert!(line.contains("6d"), "{line:?}");
                assert_eq!(line.contains("21%"), five.is_some(), "{line:?}");
                assert_eq!(line.contains("5h 未提供"), five.is_none(), "{line:?}");
            }
            assert_eq!(file_text(&dir, "acct-b"), before);
            assert_eq!(
                std::fs::read_dir(&dir).unwrap().count(),
                1,
                "no new quota file"
            );
        }
    }

    /// Another account's file with the same reset times, last seen over two hours ago, must not
    /// turn an unverified row into 讀數過期 and hide its live numbers.
    #[test]
    fn an_old_file_with_the_same_reset_times_does_not_hide_an_unverified_row() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_s = chrono::Utc::now().timestamp();
        let now_ms = now_s * 1000;
        let t0 = now_ms - (STALE_AFTER_S + 600) * 1000;
        let (f, w) = (now_s + 3600, now_s + 6 * 86400);
        let win = |p: f64| (Some((p, f)), Some((p, w)));
        let _ = hold_run(&dir, "acct-a", "sess-a", win(0.2), Some(t0), t0);
        let other = seven(0.76, w + 9000);
        let _ = hold_run(&dir, "acct-b", "sess-b", other, Some(now_ms), now_ms);
        let old = Some(t0 - 86_400_000);
        let (mut d, why) = hold_run(&dir, "acct-b", "sess-x", win(0.45), old, now_ms + 1_000);
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        let snaps = crate::usage::quota::read_all(&dir);
        let matched = snaps.iter().find(|s| s.alias == "acct-a");
        assert!(matched.is_some());
        d.stale_for_s = row_stale_for_s(&d, matched, now_ms);
        assert_own_unconfirmed(&d, "45%");
        // the same facts on a verified row are stale, as before
        d.reading_unverified = false;
        assert!(row_stale_for_s(&d, matched, now_ms).is_some());
    }

    /// An unverified row drops its own ended window; the login file's live one is not borrowed.
    #[test]
    fn an_unverified_row_never_borrows_the_login_files_window() {
        let mut d = StatusInput {
            reading_unverified: true,
            ..Default::default()
        };
        let stdin = (Some(0.4), Some(Q_NOW - 60), Some(0.32), Some(Q_NOW + 86400));
        let disk = (Some(0.9), Some(Q_NOW + 3600), Some(0.8), Some(Q_NOW + 9000));
        settle_own_bars(&mut d, stdin, None, disk, Q_NOW);
        assert_eq!(
            own_windows(&d),
            (None, None, Some(0.32), Some(Q_NOW + 86400))
        );
        // the same reading on a verified row does take the live window, as before
        d.reading_unverified = false;
        settle_own_bars(&mut d, stdin, None, disk, Q_NOW);
        assert_eq!(d.five_hour_pct, Some(0.9));
    }

    /// A session already bound to this account still holds a reading whose live 7d window the
    /// file dates 5 days differently; a window that has ended and rolled is filed as usual.
    #[test]
    fn a_bound_session_holds_a_reading_that_contradicts_a_live_window_but_files_a_normal_roll() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let (f, w) = (Q_NOW + 3600, Q_NOW + 86400);
        let both = |p: f64, f: i64, w: i64| (Some((p, f)), Some((p, w)));
        let (_, why) = hold_run(
            &dir,
            "acct-a",
            "sess-1",
            both(0.2, f, w),
            Some(now_ms),
            now_ms,
        );
        assert_eq!(why, None);
        // A different session (sess-2) is bound to acct-a too, but its 7d is five
        // days off the file's still-live window and it has no fresher sighting:
        // a reading_conflict, not a hold — nothing is filed.
        let (_, why) = hold_run(
            &dir,
            "acct-a",
            "sess-2",
            both(0.2, f, w),
            Some(now_ms),
            now_ms,
        );
        assert_eq!(why, None);
        let before = file_text(&dir, "acct-a");
        let (mut d, why) = hold_run(
            &dir,
            "acct-a",
            "sess-2",
            both(0.9, f, w + 5 * 86400),
            Some(now_ms),
            now_ms + 1_000,
        );
        assert_eq!(why, Some(SKIP_READING_CONFLICT));
        d.unverified_label = Some(READING_CONFLICT_LABEL);
        let line = row_of(&d);
        assert!(line.contains(READING_CONFLICT_LABEL), "{line:?}");
        assert!(line.contains("90%"), "{line:?}");
        assert!(!line.contains("login-org"), "{line:?}");
        assert_eq!(file_text(&dir, "acct-a"), before);
        // the 5h window ends and rolls: the file's old window is past, the new reset time differs
        let later = now_ms + 4_000_000;
        let (_, why) = hold_run(
            &dir,
            "acct-a",
            "sess-1",
            both(0.05, f + 18_000, w),
            None,
            later,
        );
        assert_eq!(why, None);
        let v: serde_json::Value =
            serde_json::from_str(&file_text(&dir, "acct-a").unwrap()).unwrap();
        assert_eq!(v["five_hour"]["resets_at"], f + 18_000);
    }

    /// A quota reset keeps the window's reset time and drops the percentage. The session that calls
    /// after the reset files the lower value; idle sessions re-sending their pre-reset response
    /// (same fingerprint, old time) must not lift it back, and the bars show the reset value.
    /// Fleet 01M95VDSAZW27JGD0N0BJ10C1W.
    #[test]
    fn a_reset_lowers_the_file_and_idle_sessions_cannot_lift_it_back() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let t0 = Q_NOW * 1000;
        let reading = |pct: f64| StatusInput {
            seven_day_pct: Some(pct),
            seven_day_resets_at: Some(Q_NOW + 86400),
            ..Default::default()
        };
        let run = |sess: &str, pct: f64, at_ms: i64| {
            let mut d = reading(pct);
            record_quota(
                &mut d,
                &dir,
                Some(&ident("acct-a", None)),
                "1a2b3c4d",
                sess,
                at_ms,
            );
            d.seven_day_pct
        };
        // before the reset: sess-1 at 96 %, sess-2 (idle from now on) at 90 %
        assert_eq!(run("sess-1", 0.96, t0), Some(0.96));
        assert_eq!(run("sess-2", 0.90, t0 + 1_000), Some(0.96));
        // the reset: sess-1 calls again and reports 2 % of the same window
        assert_eq!(run("sess-1", 0.02, t0 + 600_000), Some(0.02));
        // sess-2 keeps re-sending 90 % (same fingerprint, old reading): the file and its bar stay at 2 %
        assert_eq!(run("sess-2", 0.90, t0 + 601_000), Some(0.02));
        assert_eq!(run("sess-2", 0.90, t0 + 700_000), Some(0.02));
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("acct-a.json")).unwrap())
                .unwrap();
        assert_eq!(v["seven_day"]["pct"], 0.02);
    }

    #[test]
    fn record_quota_writes_this_account_and_reads_the_others() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let other = quota_snap("acct-b", 0.4, Q_NOW + 600);
        let other = crate::usage::quota::Snapshot {
            written_at_ms: now_ms - 1000,
            ..other
        };
        crate::live::write_live_json(&dir, "acct-b.json", &other.to_json()).unwrap();
        // no rate_limits: nothing written, the others still read
        let mut none = StatusInput::default();
        let got = record_quota(
            &mut none,
            &dir,
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            "sess-1",
            now_ms,
        );
        assert_eq!(
            got.iter().map(|s| s.alias.as_str()).collect::<Vec<_>>(),
            ["acct-b"]
        );
        assert!(!dir.join("acct-a.json").exists());
        // rate_limits: this account's snapshot written, not shown among the others
        let mut data = StatusInput {
            seven_day_pct: Some(0.75),
            seven_day_resets_at: Some(Q_NOW + 86400),
            ..Default::default()
        };
        let got = record_quota(
            &mut data,
            &dir,
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            "sess-1",
            now_ms,
        );
        assert_eq!(got.len(), 1);
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("acct-a.json")).unwrap())
                .unwrap();
        assert_eq!(v["seven_day"]["pct"], 0.75);
        assert_eq!(v["seven_day"]["seen_by"], "sess-1");
        assert_eq!(v["seven_day"]["seen_at_ms"], now_ms);
        assert_eq!(v["five_hour"]["pct"], 0);
        assert_eq!(v["five_hour"]["window_open"], false);
        // an idle session of the same account, still holding a lower value of the same
        // window: the file keeps 0.75 and this session's own bar shows 0.75 too
        let mut idle = StatusInput {
            seven_day_pct: Some(0.48),
            seven_day_resets_at: Some(Q_NOW + 86400),
            ..Default::default()
        };
        record_quota(
            &mut idle,
            &dir,
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            "sess-2",
            now_ms + 1000,
        );
        assert_eq!(idle.seven_day_pct, Some(0.75));
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("acct-a.json")).unwrap())
                .unwrap();
        assert_eq!(v["seven_day"]["pct"], 0.75);
        assert_eq!(v["seven_day"]["seen_by"], "sess-1");
        // the login email travels in the snapshot (0600 file), and a newer one replaces it
        let mut mail = StatusInput {
            seven_day_pct: Some(0.8),
            seven_day_resets_at: Some(Q_NOW + 86400),
            ..Default::default()
        };
        record_quota(
            &mut mail,
            &dir,
            Some(&ident("acct-a", Some("me@example.com"))),
            "1a2b3c4d",
            "sess-1",
            now_ms + 120_000,
        );
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("acct-a.json")).unwrap())
                .unwrap();
        assert_eq!(v["email"], "me@example.com");
        // no login (no account): rate_limits are not written under any key, not even a hash
        // of the config dir, and the others are still read
        let mut anon = StatusInput {
            seven_day_pct: Some(0.9),
            seven_day_resets_at: Some(Q_NOW + 86400),
            ..Default::default()
        };
        let before: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        let got = record_quota(
            &mut anon,
            &dir,
            None,
            "ae88ee5d",
            "sess-3",
            now_ms + 130_000,
        );
        let after: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(before.len(), after.len());
        assert!(!dir.join("acct-ae88ee5d.json").exists());
        assert_eq!(anon.seven_day_pct, Some(0.9));
        assert!(got.iter().any(|s| s.alias == "acct-b"));
        // a missing dir is no error
        assert!(record_quota(
            &mut none,
            &base.path().join("nope"),
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            "sess-1",
            now_ms
        )
        .is_empty());
    }

    /// PM 01M9CP30 (B124): a session that outlives a login switch keeps answering with the old
    /// account's token. Its readings change every turn, so the fingerprint gate lets them
    /// through; they carry the old account's reset times and must not reach the new account's
    /// file. A reading with the new account's own reset times (a /login inside the session) does.
    #[test]
    fn a_session_across_a_login_switch_never_files_the_old_account_under_the_new_alias() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let (r_old, r_new) = (Q_NOW + 86400, Q_NOW + 6 * 86400);
        let read = |alias: &str| -> serde_json::Value {
            serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{alias}.json"))).unwrap(),
            )
            .unwrap()
        };
        let reading = |pct: f64, at: i64| StatusInput {
            seven_day_pct: Some(pct),
            seven_day_resets_at: Some(at),
            ..Default::default()
        };
        // sess-x filed under acct-a; another session files acct-b's own, lower reading
        record_quota(
            &mut reading(0.90, r_old),
            &dir,
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            "sess-x",
            now_ms,
        );
        record_quota(
            &mut reading(0.06, r_new),
            &dir,
            Some(&ident("acct-b", None)),
            "1a2b3c4d",
            "sess-y",
            now_ms + 1_000,
        );
        // the login file now says acct-b; sess-x still holds acct-a's token and reads 93%
        let mut stale = reading(0.93, r_old);
        record_quota(
            &mut stale,
            &dir,
            Some(&ident("acct-b", None)),
            "1a2b3c4d",
            "sess-x",
            now_ms + 400_000,
        );
        assert_eq!(
            read("acct-b")["seven_day"]["pct"],
            0.06,
            "old account's reading leaked"
        );
        assert_eq!(
            stale.seven_day_pct,
            Some(0.06),
            "the bars show the new account's own reading"
        );
        // acct-a's file is not updated by this session either (it is acct-a's, filed as before)
        assert_eq!(read("acct-a")["seven_day"]["pct"], 0.90);
        // a reading with acct-b's own reset time is the new login: filed
        record_quota(
            &mut reading(0.08, r_new),
            &dir,
            Some(&ident("acct-b", None)),
            "1a2b3c4d",
            "sess-x",
            now_ms + 800_000,
        );
        assert_eq!(read("acct-b")["seven_day"]["pct"], 0.08);
    }

    /// 01M8P0E1 (capacity): the written row carries `identity_tier` (what backed the alias)
    /// and `observed_at_ms` (only when THIS turn parsed stdin rate_limits).
    #[test]
    fn a_written_row_carries_the_tier_and_only_a_reading_turn_observes() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let mut data = StatusInput {
            five_hour_pct: Some(0.42),
            five_hour_resets_at: Some(Q_NOW + 3600),
            ..Default::default()
        };
        record_quota(
            &mut data,
            &dir,
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            "sess-1",
            now_ms,
        );
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("acct-a.json")).unwrap())
                .unwrap();
        assert_eq!(v["identity_tier"], "present");
        assert_eq!(v["observed_at_ms"], now_ms);
        assert_eq!(v["written_at_ms"], now_ms);
        // a login identity with no tier backing keeps saying so explicitly
        let mut no_tier = ident("acct-p", Some("me@example.com"));
        no_tier.tier = crate::usage::alias::IdentityTier::None;
        let mut data = StatusInput {
            five_hour_pct: Some(0.5),
            five_hour_resets_at: Some(Q_NOW + 3600),
            ..Default::default()
        };
        record_quota(
            &mut data,
            &dir,
            Some(&no_tier),
            "1a2b3c4d",
            "sess-2",
            now_ms + 1000,
        );
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("acct-p.json")).unwrap())
                .unwrap();
        assert_eq!(
            v["identity_tier"], "none",
            "a no-tier login identity never claims a tier"
        );
        assert_eq!(v["observed_at_ms"], now_ms + 1000);
    }

    /// A merge from a writer that observed nothing must not move the observation (the 11-30
    /// incident: stale rewrites read as fresh). 01M8P0E1.
    #[test]
    fn a_stale_rewrite_keeps_the_row_observation_at_the_last_reading() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let mut data = StatusInput {
            five_hour_pct: Some(0.42),
            five_hour_resets_at: Some(Q_NOW + 3600),
            ..Default::default()
        };
        record_quota(
            &mut data,
            &dir,
            Some(&ident("acct-a", None)),
            "1a2b3c4d",
            "sess-1",
            now_ms,
        );
        // another writer holds a newer window but saw no rate_limits this turn
        let mut stale = quota_snap("acct-a", 0.44, Q_NOW + 7200);
        stale.written_at_ms = now_ms + 60_000;
        stale.identity_tier = None;
        stale.observed_at_ms = None;
        crate::usage::quota::merge_snapshot_with_warn(&dir, &stale, None).unwrap();
        let got = crate::usage::quota::read_own(&dir, "acct-a").unwrap();
        assert_eq!(got.written_at_ms, now_ms + 60_000);
        assert_eq!(
            got.observed_at_ms,
            Some(now_ms),
            "the rewrite carried no reading: the last real observation stands"
        );
        assert_eq!(
            got.identity_tier,
            Some(crate::usage::alias::IdentityTier::Present),
            "a writer with no tier must not erase the known one"
        );
    }

    /// cuda, re-login at 17:12: session S was on A and still holds A's window (96%, reset
    /// tomorrow). Filing that window under B showed B at 96% while every other host had B at 6%.
    #[test]
    fn a_session_from_before_a_relogin_never_files_its_window_under_the_new_account() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let tomorrow = Q_NOW + 14 * 3600;
        let week = Q_NOW + 7 * 86400;
        let root = "1a2b3c4d";
        let limits = |seven: f64, seven_at: i64| StatusInput {
            five_hour_pct: Some(0.5),
            five_hour_resets_at: Some(Q_NOW + 5 * 3600),
            seven_day_pct: Some(seven),
            seven_day_resets_at: Some(seven_at),
            ..Default::default()
        };
        // S writes A's window under A.
        record_quota(
            &mut limits(0.96, tomorrow),
            &dir,
            Some(&ident("acct-aaaaaaaa", None)),
            root,
            "sess-s",
            now_ms,
        );
        let acct_a = std::fs::read(dir.join("acct-aaaaaaaa.json")).unwrap();
        let a_json: serde_json::Value = serde_json::from_slice(&acct_a).unwrap();
        assert_eq!(a_json["seven_day"]["pct"], 0.96);
        // login switches to B; S renders again with the SAME rate_limits. B's file must not appear.
        let mut carried = limits(0.96, tomorrow);
        record_quota(
            &mut carried,
            &dir,
            Some(&ident("acct-bbbbbbbb", None)),
            root,
            "sess-s",
            now_ms + 1_000,
        );
        assert!(
            !dir.join("acct-bbbbbbbb.json").exists(),
            "a pre-switch window was filed under the new account"
        );
        assert_eq!(
            std::fs::read(dir.join("acct-aaaaaaaa.json")).unwrap(),
            acct_a
        );
        // B already has its real 6% window (what every other host shows). The same render must
        // leave that file untouched and draw it, not A's 96%.
        let mut on_disk = quota_snap("acct-bbbbbbbb", 0.06, week);
        on_disk.five_hour = Some(crate::usage::quota::Window {
            pct: 0.5,
            resets_at: Q_NOW + 3 * 3600,
            seen: None,
        });
        on_disk.written_at_ms = now_ms - 5_000;
        on_disk.root = Some(root.into());
        crate::live::write_live_json(&dir, "acct-bbbbbbbb.json", &on_disk.to_json()).unwrap();
        let before_b = std::fs::read(dir.join("acct-bbbbbbbb.json")).unwrap();
        let mut still = limits(0.96, tomorrow);
        record_quota(
            &mut still,
            &dir,
            Some(&ident("acct-bbbbbbbb", None)),
            root,
            "sess-s",
            now_ms + 2_000,
        );
        assert_eq!(
            std::fs::read(dir.join("acct-bbbbbbbb.json")).unwrap(),
            before_b
        );
        assert_eq!(still.seven_day_pct, Some(0.06));
        assert_eq!(still.five_hour_pct, Some(0.5));
        assert_eq!(still.five_hour_resets_at, Some(Q_NOW + 3 * 3600));
        // S makes a new API call after the switch: that reading is B's (its own 5h
        // anchor too) and is filed under B.
        record_quota(
            &mut StatusInput {
                five_hour_pct: Some(0.5),
                five_hour_resets_at: Some(Q_NOW + 3 * 3600),
                seven_day_pct: Some(0.07),
                seven_day_resets_at: Some(week),
                ..Default::default()
            },
            &dir,
            Some(&ident("acct-bbbbbbbb", None)),
            root,
            "sess-s",
            now_ms + 60_000,
        );
        let b_json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("acct-bbbbbbbb.json")).unwrap())
                .unwrap();
        assert_eq!(b_json["alias"], "acct-bbbbbbbb");
        assert_eq!(b_json["seven_day"]["pct"], 0.07);
        assert_eq!(b_json["seven_day"]["seen_by"], "sess-s");
        // session T, first seen after the switch, files under B.
        record_quota(
            &mut StatusInput {
                five_hour_pct: Some(0.5),
                five_hour_resets_at: Some(Q_NOW + 3 * 3600),
                seven_day_pct: Some(0.08),
                seven_day_resets_at: Some(week),
                ..Default::default()
            },
            &dir,
            Some(&ident("acct-bbbbbbbb", None)),
            root,
            "sess-t",
            now_ms + 120_000,
        );
        let b_json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("acct-bbbbbbbb.json")).unwrap())
                .unwrap();
        assert_eq!(b_json["seven_day"]["pct"], 0.08);
        assert_eq!(b_json["seven_day"]["seen_by"], "sess-t");
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        let usage = dir.parent().unwrap();
        for name in ["logins-1a2b3c4d.json", "sessions-1a2b3c4d.json"] {
            let body = std::fs::read_to_string(usage.join(name)).unwrap();
            assert!(!body.contains('@'), "{name}: {body}");
            assert!(
                !body.contains("email") && !body.contains("org"),
                "{name}: {body}"
            );
        }
    }

    #[test]
    fn an_empty_session_is_not_gated_on_relogin() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        let now_ms = Q_NOW * 1000;
        let tomorrow = Q_NOW + 14 * 3600;
        let mut data = StatusInput {
            seven_day_pct: Some(0.96),
            seven_day_resets_at: Some(tomorrow),
            ..Default::default()
        };
        record_quota(
            &mut data,
            &dir,
            Some(&ident("acct-aaaaaaaa", None)),
            "1a2b3c4d",
            "sess-s",
            now_ms,
        );
        let mut switched = StatusInput {
            seven_day_pct: Some(0.96),
            seven_day_resets_at: Some(tomorrow),
            ..Default::default()
        };
        record_quota(
            &mut switched,
            &dir,
            Some(&ident("acct-bbbbbbbb", None)),
            "1a2b3c4d",
            "",
            now_ms + 1_000,
        );
        let b: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("acct-bbbbbbbb.json")).unwrap())
                .unwrap();
        assert_eq!(b["seven_day"]["pct"], 0.96);
    }

    /// Width budget: identity (model, long cwd, branch) must not push the 7d/ctx bars out, and
    /// the quota chips must take the narrower form their drop order defines instead of being cut.
    #[test]
    fn long_identity_keeps_usage_bars_and_quota_chips_whole() {
        let now = chrono::Utc::now().timestamp();
        let entries = mirror_entries(now);
        let forms: Vec<String> = {
            use crate::usage::quota_view as qv;
            let band = qv::quota_band(&entries, now, &qv::Tr::current());
            qv::band_forms(&band)
                .iter()
                .map(|f| f.iter().map(|p| p.text.as_str()).collect::<String>())
                .collect()
        };
        let data = StatusInput {
            model: Some("Opus 5.5 (1M context)".into()),
            cwd: Some("/srv/work/projects/codeforge/.claude/worktrees/review-1118x".into()),
            ahead_behind: Some((5, 0)),
            five_hour_pct: Some(0.08),
            five_hour_resets_at: Some(now + 1800),
            seven_day_pct: Some(0.46),
            seven_day_resets_at: Some(now + 5 * 86400),
            context_pct: Some(0.31),
            mirror: Some(entries),
            ..Default::default()
        };
        for width in [100usize, 108, 116, 124, 140] {
            let lines = compact_lines(&data, width);
            assert_eq!(lines.len(), 1, "{lines:?}");
            let line = &lines[0];
            assert!(vis(line) <= width, "width {width}: {line:?}");
            assert!(
                line.contains("7d") && line.contains("ctx"),
                "width {width}: bars cut: {line:?}"
            );
            if let Some(at) = line.find(" · ") {
                let chips = line[at + 3..].trim_end();
                assert!(
                    forms.iter().any(|f| f == chips),
                    "width {width}: chip cut mid-way: {chips:?} not in {forms:?}"
                );
            }
        }
    }

    #[test]
    fn one_yellow_per_row_counts_this_sessions_own_bars() {
        // the ambient env may set NO_COLOR (no test does any more, B46)
        if !color_enabled() {
            return;
        }
        let esc = format!("\x1b[38;2;{};{};{}m", BAR_MID.0, BAR_MID.1, BAR_MID.2);
        let now = chrono::Utc::now().timestamp();
        let row1 = |own: f64| -> String {
            let data = StatusInput {
                model: Some("Opus 5.5".into()),
                // B92: synthetic identity — the real cwd/branch would eat the
                // width budget differently per checkout and drop the ⏶ segment
                cwd: Some("/srv/work/codeforge".into()),
                branch: Some("main".into()),
                seven_day_pct: Some(own),
                seven_day_resets_at: Some(now + 86400),
                // 2 days in at 85 %: short, below red
                others: vec![quota_snap("acct-b", 0.85, now + 5 * 86400)],
                ..Default::default()
            };
            let mut buf = Vec::new();
            render_line(&mut buf, &data, 100).unwrap();
            let text = String::from_utf8(buf).unwrap();
            text.lines()
                .find(|l| l.contains("⏶ b"))
                .unwrap_or_default()
                .to_string()
        };
        // from the separator before the other account (its colour escape precedes the ⏶);
        // the hint sits LEFT of the own bars now, so it ends where the own 7d label begins
        let other_part = |r: &str| {
            let at = r.find("⏶ b").unwrap();
            r[r[..at].rfind('·').unwrap()..r.rfind("7d").unwrap()].to_string()
        };
        // own 7d in the yellow band (80-100 %): the 85 % account is bold, not a second yellow
        let r = row1(0.85);
        assert!(
            r[r.rfind("7d").unwrap()..].contains(&esc),
            "own bar is yellow: {r:?}"
        );
        assert!(!other_part(&r).contains(&esc), "{r:?}");
        assert!(other_part(&r).contains("\x1b[1m"), "{r:?}");
        // own bars green: the other account takes the yellow
        let r = row1(0.2);
        assert!(other_part(&r).contains(&esc), "{r:?}");
        let def = Contract::default();
        assert!(own_bars_yellow(
            &StatusInput {
                context_pct: Some(0.85),
                ..Default::default()
            },
            &def,
        ));
        assert!(!own_bars_yellow(
            &StatusInput {
                context_pct: Some(0.70),
                ..Default::default()
            },
            &def,
        ));
        assert!(!own_bars_yellow(
            &StatusInput {
                context_pct: Some(1.0),
                ..Default::default()
            },
            &def,
        ));
    }

    // ── autopilot band-facts + unified quota styling ─────────────────────────

    fn write_band_facts(base: &std::path::Path, file_sid: &str, body: &str) {
        let dir = base.join("autopilot").join("band-facts");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{file_sid}.json")), body).unwrap();
    }

    fn sample_band_facts_json(sid: &str, written_at_ms: i64) -> String {
        serde_json::json!({
            "v": 1,
            "written_at_ms": written_at_ms,
            "session_id": sid,
            "contract": {
                "quota_warn_pct": 80,
                "quota_error_pct": 100,
                "round": "floor",
                "bar_on": "▰",
                "bar_off": "▱",
                "alert": "⏶",
                "age": "◷"
            },
            "progress": {
                "live_dispatches": 2,
                "position": "M·finish",
                "unit": "3/3",
                "review_round": 2,
                "decisions_open": 1
            },
            "spend": {
                "usd": 271.4,
                "cap_usd": 300
            }
        })
        .to_string()
    }

    #[test]
    fn band_facts_reader_validates_freshness_size_sid_nulls_cjk_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();

        // missing file -> None
        assert_eq!(read_band_facts(base, HB_SID, HB_NOW), None);

        // valid file -> Some
        write_band_facts(base, HB_SID, &sample_band_facts_json(HB_SID, HB_NOW - 1000));
        let facts = read_band_facts(base, HB_SID, HB_NOW).expect("valid band-facts");
        assert_eq!(facts.contract, Contract::default());
        assert_eq!(facts.live_dispatches, 2);
        assert_eq!(facts.position.as_deref(), Some("M·finish"));
        assert_eq!(facts.unit.as_deref(), Some("3/3"));
        assert_eq!(facts.review_round, Some(2));
        assert_eq!(facts.decisions_open, 1);
        assert_eq!(facts.usd, Some(271.4));
        assert_eq!(facts.cap_usd, Some(300.0));

        // sanitized sid maps raw "a/b:c d" to "a_b_c_d.json"
        let raw_sid = "a/b:c d";
        write_band_facts(
            base,
            "a_b_c_d",
            &sample_band_facts_json(raw_sid, HB_NOW - 500),
        );
        assert!(read_band_facts(base, raw_sid, HB_NOW).is_some());

        // stale (>= 30_000 ms, e.g. 31 s) -> None
        write_band_facts(
            base,
            HB_SID,
            &sample_band_facts_json(HB_SID, HB_NOW - 31_000),
        );
        assert_eq!(read_band_facts(base, HB_SID, HB_NOW), None);
        write_band_facts(
            base,
            HB_SID,
            &sample_band_facts_json(HB_SID, HB_NOW - 30_000),
        );
        assert_eq!(read_band_facts(base, HB_SID, HB_NOW), None);

        // future timestamp -> None
        write_band_facts(base, HB_SID, &sample_band_facts_json(HB_SID, HB_NOW + 1));
        assert_eq!(read_band_facts(base, HB_SID, HB_NOW), None);

        // wrong session_id -> None
        write_band_facts(
            base,
            HB_SID,
            &sample_band_facts_json("other-session", HB_NOW - 100),
        );
        assert_eq!(read_band_facts(base, HB_SID, HB_NOW), None);

        // v=2 -> None
        let mut v2: serde_json::Value =
            serde_json::from_str(&sample_band_facts_json(HB_SID, HB_NOW - 100)).unwrap();
        v2["v"] = serde_json::json!(2);
        write_band_facts(base, HB_SID, &v2.to_string());
        assert_eq!(read_band_facts(base, HB_SID, HB_NOW), None);

        // > 4096 bytes -> None
        let mut huge: serde_json::Value =
            serde_json::from_str(&sample_band_facts_json(HB_SID, HB_NOW - 100)).unwrap();
        huge["progress"]["position"] = serde_json::json!("x".repeat(4200));
        write_band_facts(base, HB_SID, &huge.to_string());
        assert_eq!(read_band_facts(base, HB_SID, HB_NOW), None);

        // nulls + zeros -> omitted
        let nulls = serde_json::json!({
            "v": 1,
            "written_at_ms": HB_NOW - 100,
            "session_id": HB_SID,
            "progress": {
                "live_dispatches": 0,
                "position": null,
                "unit": null,
                "review_round": null,
                "decisions_open": 0
            },
            "spend": {
                "usd": null,
                "cap_usd": null
            }
        });
        write_band_facts(base, HB_SID, &nulls.to_string());
        let f_nulls = read_band_facts(base, HB_SID, HB_NOW).expect("null fields still parse");
        assert_eq!(f_nulls.contract, Contract::default());
        assert_eq!(f_nulls.live_dispatches, 0);
        assert_eq!(f_nulls.position, None);
        assert_eq!(f_nulls.unit, None);
        assert_eq!(f_nulls.review_round, None);
        assert_eq!(f_nulls.decisions_open, 0);
        assert_eq!(f_nulls.usd, None);
        assert_eq!(f_nulls.cap_usd, None);

        // bad contract key falls back for that key only; valid sibling keys preserved
        let partial = serde_json::json!({
            "v": 1,
            "written_at_ms": HB_NOW - 100,
            "session_id": HB_SID,
            "contract": {
                "quota_warn_pct": "not-a-number",
                "quota_error_pct": 95,
                "round": "round",
                "bar_on": "",
                "bar_off": "-",
                "alert": 999
            },
            "progress": {
                "position": "\x1b[31m一二三四五六七八九十甲乙丙丁戊己庚辛壬癸\n",
                "unit": "\x07abcdefghijklmno"
            }
        });
        write_band_facts(base, HB_SID, &partial.to_string());
        let f_partial = read_band_facts(base, HB_SID, HB_NOW).expect("partial contract");
        assert_eq!(f_partial.contract.quota_warn_pct, 80.0);
        assert_eq!(f_partial.contract.quota_error_pct, 95.0);
        assert_eq!(f_partial.contract.round, RoundMode::Round);
        assert_eq!(f_partial.contract.bar_on, "▰");
        assert_eq!(f_partial.contract.bar_off, "-");
        assert_eq!(f_partial.contract.alert, "⏶");
        assert_eq!(f_partial.contract.age, "◷");
        // Control chars stripped and 20 CJK chars cut to 16 chars without panic
        assert_eq!(
            f_partial.position.as_deref(),
            Some("[31m一二三四五六七八九十甲乙")
        );
        assert_eq!(f_partial.position.as_ref().unwrap().chars().count(), 16);
        assert_eq!(f_partial.unit.as_deref(), Some("abcdefghijkl"));

        // Pure 20 CJK chars in position -> 16 chars cleanly
        let cjk20 = serde_json::json!({
            "v": 1,
            "written_at_ms": HB_NOW - 100,
            "session_id": HB_SID,
            "progress": {
                "position": "一二三四五六七八九十甲乙丙丁戊己庚辛壬癸"
            }
        });
        write_band_facts(base, HB_SID, &cjk20.to_string());
        let f_cjk = read_band_facts(base, HB_SID, HB_NOW).unwrap();
        assert_eq!(
            f_cjk.position.as_deref(),
            Some("一二三四五六七八九十甲乙丙丁戊己")
        );
        assert_eq!(f_cjk.position.as_ref().unwrap().chars().count(), 16);
    }

    #[test]
    fn quota_styling_uses_80_100_thresholds_floor_rounding_and_unified_glyphs() {
        let def = Contract::default();
        assert_eq!(bar_rgb(0.799, &def), BAR_LOW);
        assert_eq!(bar_rgb(0.85, &def), BAR_MID);
        assert_eq!(bar_rgb(0.999, &def), BAR_MID);
        assert_eq!(bar_rgb(1.0, &def), BAR_HIGH);

        let bare_floor = strip_ansi(&usage_bare("5h", 0.799, None, &def));
        assert_eq!(bare_floor, "5h ▰▰▰▰▱▱ 79%");

        let round_c = Contract {
            round: RoundMode::Round,
            ..Contract::default()
        };
        let bare_round = strip_ansi(&usage_bare("5h", 0.799, None, &round_c));
        assert_eq!(bare_round, "5h ▰▰▰▰▱▱ 80%");

        let bar_only = strip_ansi(&colored_bar(0.5, 6, &def));
        assert_eq!(bar_only, "▰▰▰▱▱▱");
        assert!(!bar_only.contains('▮') && !bar_only.contains('▯'));

        let left = 5 * 86400;
        let others = [quota_snap("acct-b", 0.85, Q_NOW + left)];
        let other_seg = strip_ansi(&others_segment(
            &others,
            &Default::default(),
            Q_NOW,
            200,
            false,
            &def,
        ));
        assert!(other_seg.contains("⏶ b 7d 85%"), "{other_seg:?}");
        assert!(!other_seg.contains('⚠'), "{other_seg:?}");

        if color_enabled() {
            let mid_esc = format!("\x1b[38;2;{};{};{}m", BAR_MID.0, BAR_MID.1, BAR_MID.2);
            let bare_85 = usage_bare("5h", 0.85, None, &def);
            assert!(
                bare_85.contains(&mid_esc),
                "85% must use BAR_MID: {bare_85:?}"
            );
        }
    }

    #[test]
    fn compact_row_with_band_facts_shows_progress_and_spend_and_drops_tail_first() {
        let facts = BandFacts {
            contract: Contract::default(),
            live_dispatches: 2,
            position: Some("M·finish".into()),
            unit: Some("3/3".into()),
            review_round: Some(2),
            decisions_open: 1,
            usd: Some(271.4),
            cap_usd: Some(300.0),
        };
        let with_facts = StatusInput {
            model: Some("Opus 5.5".into()),
            cwd: Some("/tmp/範例專案".into()),
            version: Some("2.1.318".into()),
            context_pct: Some(0.31),
            five_hour_pct: Some(0.08),
            seven_day_pct: Some(0.46),
            band_facts: Some(facts),
            ..Default::default()
        };

        // Wide enough for one line: all progress + spend pieces present
        let one_line = compact_lines(&with_facts, 240);
        assert_eq!(one_line.len(), 1, "{one_line:?}");
        for expected in ["◉ 2", "M·finish", "3/3", "↺ R2", "⬥ 1", "$271 ▰▰▰▰▱"] {
            assert!(
                one_line[0].contains(expected),
                "missing {expected} in {:?}",
                one_line[0]
            );
        }

        // Narrower: still one line; band-facts shrink to fit
        let mid = compact_lines(&with_facts, 130);
        assert_eq!(mid.len(), 1, "{mid:?}");
        assert!(vis(&mid[0]) <= 130, "{:?}", mid[0]);
        assert!(mid[0].contains("◉ 2"), "{:?}", mid[0]);

        // Narrow width: spend & open decisions drop in reverse order before model/path
        let narrow = compact_lines(&with_facts, 50);
        assert!(narrow[0].contains("Opus 5.5"), "{:?}", narrow[0]);
        assert!(narrow[0].contains("範例專案"), "{:?}", narrow[0]);
        assert!(
            !narrow[0].contains("$271"),
            "spend should drop first: {:?}",
            narrow[0]
        );
        assert!(
            !narrow[0].contains("⬥ 1"),
            "decisions should drop before model/path: {:?}",
            narrow[0]
        );

        // Absent band-facts: no progress/spend pieces emitted
        let without_facts = StatusInput {
            band_facts: None,
            ..with_facts
        };
        let baseline = compact_lines(&without_facts, 240);
        assert!(!baseline[0].contains("$271"), "{baseline:?}");
        assert!(!baseline[0].contains("M·finish"), "{baseline:?}");
        assert!(!baseline[0].contains('▮') && !baseline[0].contains('▯'));
    }

    /// G36 review ③ pin: the bar's colour thresholds read the RAW ratio, while the printed
    /// number floors — a floored display must never drag the colour down with it.
    #[test]
    fn bar_colour_uses_the_raw_ratio_while_the_display_floors() {
        let c = Contract::default(); // warn 80, error 100
        assert_eq!(
            bar_rgb(0.799, &c),
            BAR_LOW,
            "79.9 % reads 79 % and stays green"
        );
        assert_eq!(
            bar_rgb(0.80, &c),
            BAR_MID,
            "80 % is yellow, not floored to green"
        );
        assert_eq!(
            bar_rgb(0.999, &c),
            BAR_MID,
            "99.9 % reads 99 % and stays yellow"
        );
        assert_eq!(bar_rgb(1.0, &c), BAR_HIGH, "100 % is red");
        assert_eq!(fmt_pct(0.799, &c), "79%");
        assert_eq!(fmt_pct(0.999, &c), "99%");
    }

    /// G36 review ④ pin: a flagged token's `⏶` survives every drop of the band down to the
    /// single alias-only chip — a narrow room draws the warning or the whole quota segment
    /// goes, never a trimmed chip that reads clean.
    #[test]
    fn a_flagged_token_warn_survives_every_narrow_mirror_segment() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("quota/claude");
        std::fs::create_dir_all(&d).unwrap();
        let row_of = |alias: &str, expires: Option<i64>| {
            serde_json::json!({"writer_courier": "local", "host_role": "agent",
                "observed_at_hub": null, "skewed": false,
                "record": {"schema": "fleet.quota/1", "provider": "claude", "alias": alias,
                    "visibility": "L3", "host_role": "agent", "refusal": null, "token_state": "unknown",
                    "token_state_at": null, "token_issued_at": null, "token_expires_at": expires,
                    "windows": [{"kind": "rolling_5h", "utilization": 0.62, "used": null, "limit": null,
                        "unit": null, "resets_at": Q_NOW + 7500, "source": "passive",
                        "observed_at": Q_NOW - 60}]}})
        };
        // `work`'s token expired: its chip carries the warn; `home` is a plain chip that can
        // be trimmed away, so the forms genuinely narrow.
        let view = serde_json::json!({"schema": "fleet.quota-view/1", "namespace": null,
            "hub_offset": 0, "rows": [row_of("work", Some(Q_NOW - 3600)), row_of("home", None)]});
        std::fs::write(d.join("work.json"), view.to_string()).unwrap();
        let entries = crate::usage::quota_mirror_read::load_from(t.path(), Q_NOW).unwrap();
        assert!(!entries.is_empty(), "fixture loaded");
        let data = StatusInput {
            mirror: Some(entries),
            ..Default::default()
        };
        let c = Contract::default();
        for avail in [80usize, 60, 40, 20, 10, 3] {
            let seg = strip_ansi(&quota_segment(&data, Q_NOW, avail, false, &c));
            assert!(
                seg.is_empty() || vis(&seg) <= avail,
                "avail {avail}: {seg:?}"
            );
            assert!(
                seg.is_empty() || seg.contains('⏶'),
                "warn trimmed away at avail {avail}: {seg:?}"
            );
        }
        // where anything is drawn, the flagged chip — not the trimmable plain one — is what stays
        let narrow = strip_ansi(&quota_segment(&data, Q_NOW, 12, false, &c));
        assert!(narrow.is_empty() || narrow.contains("work"), "{narrow:?}");
    }

    // ── evidence for long-lived / resumed sessions (fleet 01MANMK82SVW9S469WMQ0WX97H) ──

    fn snap_with(alias: &str, five: Option<i64>, seven: i64) -> crate::usage::quota::Snapshot {
        let win = |at: i64| crate::usage::quota::Window {
            pct: 0.3,
            resets_at: at,
            seen: None,
        };
        let mut s = quota_snap(alias, 0.3, seven);
        s.five_hour = five.map(win);
        s
    }

    /// One run of session `s1` with a 5h+7d reading; `(transcript_born, process_start)` are the
    /// two start-time evidences.
    fn gate_run(
        dir: &std::path::Path,
        alias: &str,
        five_at: i64,
        seven_at: i64,
        (born, proc_start): (Option<i64>, Option<i64>),
        now_ms: i64,
    ) -> Option<&'static str> {
        let mut d = StatusInput {
            five_hour_pct: Some(0.5),
            five_hour_resets_at: Some(five_at),
            seven_day_pct: Some(0.5),
            seven_day_resets_at: Some(seven_at),
            session_started_ms: born,
            process_started_ms: proc_start,
            ..Default::default()
        };
        record_quota_diag(
            &mut d,
            dir,
            Some(&ident(alias, None)),
            "1a2b3c4d",
            "s1",
            now_ms,
        )
        .1
    }

    fn gate_setup(file: crate::usage::quota::Snapshot) -> (tempfile::TempDir, std::path::PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("codeforge/usage/quota");
        std::fs::create_dir_all(&dir).unwrap();
        crate::usage::quota::merge_snapshot_with_warn(&dir, &file, None).unwrap();
        (base, dir)
    }

    // T1: the file's old 5h window ended, the 7d window matches: the reading fits and is filed
    #[test]
    fn an_ended_five_hour_window_in_the_file_does_not_block_a_matching_seven_day() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW - 3600), Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 10_000).unwrap();
        let why = gate_run(
            &dir,
            "acct-a",
            Q_NOW + 7200,
            Q_NOW + 86_400,
            (None, None),
            now_ms,
        );
        assert_eq!(why, None);
    }

    // T2: a live 7d window dated differently is a contradiction
    #[test]
    fn a_live_seven_day_mismatch_is_not_written() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW - 3600), Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 10_000).unwrap();
        let why = gate_run(
            &dir,
            "acct-a",
            Q_NOW + 7200,
            Q_NOW + 3 * 86_400,
            (None, None),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
    }

    // T4: both windows of the file ended: nothing in common is live, no fit
    #[test]
    fn both_file_windows_ended_is_not_written() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW - 3600), Q_NOW - 60));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 10_000).unwrap();
        let why = gate_run(
            &dir,
            "acct-a",
            Q_NOW + 7200,
            Q_NOW + 86_400,
            (None, None),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
    }

    /// Session `s1` bound to acct-a (file kept), login switched to acct-b 10 s before now.
    fn switched_login() -> (tempfile::TempDir, std::path::PathBuf, Vec<u8>) {
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", None, Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        crate::usage::logins::establish_session(usage, "1a2b3c4d", "s1", "acct-a", now_ms - 50_000);
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let a_before = std::fs::read(dir.join("acct-a.json")).unwrap();
        (b, dir, a_before)
    }

    // login changed, the process is older than the login (old transcript too),
    // the new account has no file, and the reading is dated apart from acct-a
    // on both windows: dated apart is not evidence of acct-b, so it is held
    // until a process begun after the login files acct-b's first file.
    #[test]
    fn an_old_process_does_not_write_the_first_file_of_a_switched_login() {
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", None, Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 200_000).unwrap();
        // a real first run under acct-a: the session's fingerprint carries its resets
        let born = Some(now_ms - 100_000);
        assert_eq!(
            gate_run(
                &dir,
                "acct-a",
                Q_NOW + 3600,
                Q_NOW + 86_400,
                (born, born),
                now_ms
            ),
            None
        );
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms + 5_000).unwrap();
        let a_before = std::fs::read(dir.join("acct-a.json")).unwrap();
        let old = Some(now_ms - 100_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 3 * 3600,
            Q_NOW + 5 * 86_400,
            (old, old),
            now_ms + 10_000,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert!(!dir.join("acct-b.json").exists());
        assert_eq!(std::fs::read(dir.join("acct-a.json")).unwrap(), a_before);
        let _ = b;
    }

    #[test]
    fn relogin_evidence_rejects_a_non_positive_recorded_reset() {
        let (_b, dir) = gate_setup(snap_with("acct-b", Some(Q_NOW - 3600), Q_NOW - 86_400));
        // the previous account's file, on the recorded fingerprint's windows
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-a", Some(Q_NOW + 3600), Q_NOW + 86_400),
            None,
        )
        .unwrap();
        let now_ms = Q_NOW * 1000;
        let incoming = (Some(Q_NOW + 14_400), Some(Q_NOW + 518_400));
        // recorded five is 0: broken, not absent — the live 7d change alone
        // must not prove the switch
        assert!(!relogin_evidence(
            &dir,
            "acct-a",
            &format!("0.5|0|0.5|{}", Q_NOW + 86_400),
            now_ms - 100_000,
            now_ms - 10_000,
            "acct-b",
            Some("acct-a"),
            true,
            incoming,
            Q_NOW,
        ));
        // a well-formed fingerprint with both windows changed proves it
        assert!(relogin_evidence(
            &dir,
            "acct-a",
            &format!("0.5|{}|0.5|{}", Q_NOW + 3600, Q_NOW + 86_400),
            now_ms - 100_000,
            now_ms - 10_000,
            "acct-b",
            Some("acct-a"),
            true,
            incoming,
            Q_NOW,
        ));
    }

    #[test]
    fn an_intervening_login_keeps_a_pre_switch_reading_held() {
        // acct-a -> acct-b -> acct-c, the session still bound to acct-a: a
        // reading on acct-c's cadence may belong to acct-b, so it is held
        // rather than filed under acct-c
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW + 3600), Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        let born = Some(now_ms - 100_000);
        assert_eq!(
            gate_run(
                &dir,
                "acct-a",
                Q_NOW + 3600,
                Q_NOW + 86_400,
                (born, born),
                now_ms - 100_000
            ),
            None
        );
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-c", Some(Q_NOW - 3600), Q_NOW - 86_400),
            None,
        )
        .unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 50_000).unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-c", now_ms - 10_000).unwrap();
        let why = gate_run(
            &dir,
            "acct-c",
            Q_NOW + 14_400,
            Q_NOW + 518_400,
            (born, born),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(
            crate::usage::quota::read_own(&dir, "acct-c")
                .unwrap()
                .five_hour
                .as_ref()
                .unwrap()
                .resets_at,
            Q_NOW - 3600
        );
        let _ = b;
    }

    #[test]
    fn an_unknown_start_after_a_switch_does_not_ride_a_shared_window() {
        // no process or transcript start at all: the old account's reading
        // shares acct-b's live 7d window, but acct-b's 5h window has ended
        // and the reading is dated apart from it, so it stays held
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW + 3600), Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", Some(Q_NOW - 3600), Q_NOW + 86_400),
            None,
        )
        .unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let b_before = std::fs::read(dir.join("acct-b.json")).unwrap();
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 3600,
            Q_NOW + 86_400,
            (None, None),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-b.json")).unwrap(), b_before);
        let _ = b;
    }
    // window is still the old account's (Carry), and one that contradicts both accounts'
    // files is still held — an old process writes only a first file it can vouch for.
    #[test]
    fn an_expired_old_snapshot_does_not_let_its_successor_file_under_the_new_account() {
        // both of acct-a's windows have ended, so `reading_fits` sees nothing
        // live to compare; but the reading sits on acct-a's cadence as its
        // next windows, and on acct-b's too — ambiguous, so it is held
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW - 3600), Q_NOW - 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        // acct-b's live 5h window matches the reading, its 7d window ended:
        // `cadence_vs_file` accepts it, but the same reading is acct-a's
        // next windows on acct-a's cadence
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", Some(Q_NOW + 14_400), Q_NOW - 86_400),
            None,
        )
        .unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let b_before = std::fs::read(dir.join("acct-b.json")).unwrap();
        let old = Some(now_ms - 100_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 14_400,
            Q_NOW + 518_400,
            (old, old),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-b.json")).unwrap(), b_before);
        let _ = b;
    }

    #[test]
    fn a_window_just_ended_in_the_old_file_still_excludes_the_reading() {
        // acct-a's 5h window ended 5s ago; the reading carries the same
        // window 5s later (jitter across `now`), not a successor. `reading_fits`
        // no longer matches an ended window, but `on_prev_cadence` still sees
        // it as acct-a's, so it must not file under acct-b
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW - 5), Q_NOW - 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", Some(Q_NOW + 10), Q_NOW - 86_400),
            None,
        )
        .unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let b_before = std::fs::read(dir.join("acct-b.json")).unwrap();
        let old = Some(now_ms - 100_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 5,
            Q_NOW + 518_400,
            (old, old),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-b.json")).unwrap(), b_before);
        let _ = b;
    }

    #[test]
    fn a_previous_account_without_a_file_cannot_be_checked_so_the_reading_held() {
        // acct-a was logged in but never filed a snapshot: neither previous-
        // account check can see it, so a coincidental cadence match with
        // acct-b's file must not file acct-a's reading under acct-b
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-b", Some(Q_NOW + 14_400), Q_NOW + 518_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let b_before = std::fs::read(dir.join("acct-b.json")).unwrap();
        let old = Some(now_ms - 100_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 14_400,
            Q_NOW + 518_400,
            (old, old),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-b.json")).unwrap(), b_before);
        let _ = b;
    }

    #[test]
    fn an_unbound_process_from_the_first_login_does_not_file_under_the_third() {
        // acct-a -> acct-b -> acct-c, the process still serving acct-a: the
        // exclusion must cover every prior alias, not just acct-b
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW - 3600), Q_NOW - 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 200_000).unwrap();
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", Some(Q_NOW + 7200), Q_NOW + 86_400),
            None,
        )
        .unwrap();
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-c", Some(Q_NOW + 14_400), Q_NOW - 86_400),
            None,
        )
        .unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 50_000).unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-c", now_ms - 10_000).unwrap();
        let c_before = std::fs::read(dir.join("acct-c.json")).unwrap();
        let old = Some(now_ms - 150_000);
        let why = gate_run(
            &dir,
            "acct-c",
            Q_NOW + 14_400,
            Q_NOW + 518_400,
            (old, old),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-c.json")).unwrap(), c_before);
        let _ = b;
    }

    #[test]
    fn on_prev_cadence_sees_a_window_that_just_rolled_over_under_skew() {
        // the file's 5h window resets 5s from `now`: with clock skew it may
        // already have rolled over, so a reading one period later is still
        // the old account's, not a new account's coincidence
        let (_b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW + 5), Q_NOW - 86_400));
        assert_eq!(
            on_prev_cadence(&dir, "acct-a", (Some(Q_NOW + 18_005), None), Q_NOW),
            Some(true)
        );
        // off periodic cadence on an expired window: inconclusive, not a
        // conclusive ruling-out
        assert_eq!(
            on_prev_cadence(&dir, "acct-a", (Some(Q_NOW + 7_200), None), Q_NOW),
            None
        );
    }

    #[test]
    fn relogin_evidence_does_not_count_a_recorded_window_inside_skew_as_live() {
        // recorded 5h resets 5s from `now`: it may already have rolled over,
        // so its successor proves nothing; with the 7d window already
        // expired, no live recorded window remains to compare
        let (_b, dir) = gate_setup(snap_with("acct-b", Some(Q_NOW - 3600), Q_NOW - 86_400));
        // the previous account's file, comparable but not matching: the
        // skew check itself must be what rejects the reading
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-a", Some(Q_NOW + 5), Q_NOW - 2 * 86_400),
            None,
        )
        .unwrap();
        let now_ms = Q_NOW * 1000;
        assert!(!relogin_evidence(
            &dir,
            "acct-a",
            &format!("0.5|{}|0.5|{}", Q_NOW + 5, Q_NOW - 86_400),
            now_ms - 100_000,
            now_ms - 10_000,
            "acct-b",
            Some("acct-a"),
            true,
            (Some(Q_NOW + 14_400), Some(Q_NOW + 518_400)),
            Q_NOW,
        ));
        // positive control: the same shape with the recorded 5h window
        // outside skew proves the switch
        assert!(relogin_evidence(
            &dir,
            "acct-a",
            &format!("0.5|{}|0.5|{}", Q_NOW + 3600, Q_NOW - 86_400),
            now_ms - 100_000,
            now_ms - 10_000,
            "acct-b",
            Some("acct-a"),
            true,
            (Some(Q_NOW + 14_400), Some(Q_NOW + 518_400)),
            Q_NOW,
        ));
    }

    #[test]
    fn a_prior_account_with_no_comparable_window_cannot_be_ruled_out() {
        // acct-a's snapshot has only a seven-day window; the reading has
        // only a five-hour window matching acct-b's file. Nothing comparable
        // to acct-a exists, so its checks prove nothing and the reading is
        // held rather than filed under acct-b
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", None, Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", Some(Q_NOW + 14_400), Q_NOW + 86_400),
            None,
        )
        .unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let b_before = std::fs::read(dir.join("acct-b.json")).unwrap();
        let mut d = StatusInput {
            five_hour_pct: Some(0.5),
            five_hour_resets_at: Some(Q_NOW + 14_400),
            seven_day_pct: None,
            seven_day_resets_at: None,
            session_started_ms: Some(now_ms - 100_000),
            process_started_ms: Some(now_ms - 100_000),
            ..Default::default()
        };
        let why = record_quota_diag(
            &mut d,
            &dir,
            Some(&ident("acct-b", None)),
            "1a2b3c4d",
            "s1",
            now_ms,
        )
        .1;
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-b.json")).unwrap(), b_before);
        let _ = b;
    }

    #[test]
    fn a_login_back_into_the_old_alias_does_not_clear_an_intervening_one() {
        // acct-a -> acct-b -> acct-a -> acct-c, the session recorded under
        // the first acct-a: the second-newest entry is acct-a, but acct-b
        // intervened after the recorded reading, so a reading on acct-b's
        // cadence is not proved to be acct-c's
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW + 3600), Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 200_000).unwrap();
        let born = Some(now_ms - 200_000);
        assert_eq!(
            gate_run(
                &dir,
                "acct-a",
                Q_NOW + 3600,
                Q_NOW + 86_400,
                (born, born),
                now_ms - 200_000
            ),
            None
        );
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 100_000).unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 50_000).unwrap();
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-c", Some(Q_NOW - 3600), Q_NOW - 86_400),
            None,
        )
        .unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-c", now_ms - 10_000).unwrap();
        let c_before = std::fs::read(dir.join("acct-c.json")).unwrap();
        let why = gate_run(
            &dir,
            "acct-c",
            Q_NOW + 14_400,
            Q_NOW + 518_400,
            (born, born),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-c.json")).unwrap(), c_before);
        let _ = b;
    }

    #[test]
    fn an_expired_prior_window_off_cadence_is_inconclusive_not_a_ruling_out() {
        // acct-a's 5h window expired 1800s ago and the reading's 5h window
        // restarted off acct-a's recorded cadence (idle time): nothing
        // conclusively rules acct-a out, so the reading is held even though
        // it matches acct-b's live window
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW - 1800), Q_NOW - 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", Some(Q_NOW + 18_000), Q_NOW - 86_400),
            None,
        )
        .unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let b_before = std::fs::read(dir.join("acct-b.json")).unwrap();
        let mut d = StatusInput {
            five_hour_pct: Some(0.5),
            five_hour_resets_at: Some(Q_NOW + 18_000),
            seven_day_pct: None,
            seven_day_resets_at: None,
            session_started_ms: Some(now_ms - 100_000),
            process_started_ms: Some(now_ms - 100_000),
            ..Default::default()
        };
        let why = record_quota_diag(
            &mut d,
            &dir,
            Some(&ident("acct-b", None)),
            "1a2b3c4d",
            "s1",
            now_ms,
        )
        .1;
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-b.json")).unwrap(), b_before);
        let _ = b;
    }

    #[test]
    fn an_old_process_still_carries_or_holds_when_no_first_file_is_provable() {
        let now_ms = Q_NOW * 1000;
        // same live 7d window as acct-a's file, new fingerprint: carried, nothing written
        let (_b, dir, a_before) = switched_login();
        let old = Some(now_ms - 60_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 7200,
            Q_NOW + 86_400,
            (old, old),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_SESSION_CARRY));
        assert!(!dir.join("acct-b.json").exists());
        assert_eq!(std::fs::read(dir.join("acct-a.json")).unwrap(), a_before);
        // acct-b already has a file the reading disagrees with: held, the file untouched
        let (_c, dir2) = gate_setup(snap_with("acct-a", None, Q_NOW + 86_400));
        crate::usage::quota::merge_snapshot_with_warn(
            &dir2,
            &snap_with("acct-b", None, Q_NOW + 2 * 86_400),
            None,
        )
        .unwrap();
        let b_before = std::fs::read(dir2.join("acct-b.json")).unwrap();
        let usage2 = dir2.parent().unwrap();
        crate::usage::logins::observe(usage2, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        crate::usage::logins::establish_session(
            usage2,
            "1a2b3c4d",
            "s1",
            "acct-a",
            now_ms - 50_000,
        );
        crate::usage::logins::observe(usage2, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let why = gate_run(
            &dir2,
            "acct-b",
            Q_NOW + 7200,
            Q_NOW + 5 * 86_400,
            (old, old),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir2.join("acct-b.json")).unwrap(), b_before);
    }

    #[test]
    fn personal_accounts_are_told_apart_by_their_last_six() {
        assert_eq!(
            personal_label("personal", "acct-4869df20", false),
            "personal-69df20"
        );
        assert_eq!(
            personal_label("personal", "acct-5505b425", false),
            "personal-05b425"
        );
        // distinct aliases sharing the last four still differ on the last six
        assert_ne!(
            personal_label("personal", "acct-1234df20", false),
            personal_label("personal", "acct-5678df20", false)
        );
        // a last-six collision falls back to the whole alias
        assert_eq!(
            personal_label("personal", "acct-1269df20", true),
            "acct-1269df20"
        );
    }

    // fleet 01MB8Z9C: a process older than the login switch, `/login` in the same
    // conversation. The new account's file has no live window left to fit (both of its
    // windows ended while nobody used it), so the old rule held the reading forever.
    // The session's recorded fingerprint still carries the old account's resets, and the
    // new reading's resets differ from it: that is the switch, so file it.
    fn relogin_setup() -> (tempfile::TempDir, std::path::PathBuf, Vec<u8>) {
        let now_ms = Q_NOW * 1000;
        let (b, dir) = gate_setup(snap_with("acct-a", None, Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 200_000).unwrap();
        // a real first run under acct-a: files acct-a.json and records the session's
        // fingerprint with acct-a's reset times
        let born = Some(now_ms - 100_000);
        assert_eq!(
            gate_run(
                &dir,
                "acct-a",
                Q_NOW + 3600,
                Q_NOW + 86_400,
                (born, born),
                now_ms
            ),
            None
        );
        // acct-b was used before, but both of its windows have ended
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", Some(Q_NOW - 3600), Q_NOW - 60),
            None,
        )
        .unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms + 5_000).unwrap();
        let a_before = std::fs::read(dir.join("acct-a.json")).unwrap();
        (b, dir, a_before)
    }

    #[test]
    fn a_relogin_in_the_same_conversation_files_the_new_account() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, a_before) = relogin_setup();
        let old = Some(now_ms - 100_000);
        // acct-b's stale file: five Q_NOW-3600, seven Q_NOW-60 — the next windows on
        // its own cadence are Q_NOW+14400 and Q_NOW+604740
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 14_400,
            Q_NOW + 604_740,
            (old, old),
            now_ms + 10_000,
        );
        assert_eq!(why, None, "{why:?}");
        let filed = crate::usage::quota::read_own(&dir, "acct-b").unwrap();
        assert_eq!(filed.five_hour.as_ref().unwrap().resets_at, Q_NOW + 14_400);
        assert_eq!(filed.seven_day.as_ref().unwrap().resets_at, Q_NOW + 604_740);
        assert_eq!(std::fs::read(dir.join("acct-a.json")).unwrap(), a_before);
    }

    // The other shape: a login in another conversation, this process still answers
    // with the old account's windows (the recorded fingerprint's resets). Carried, and
    // nothing is filed under the new login.
    #[test]
    fn a_login_in_another_conversation_keeps_the_old_reading_carried() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, a_before) = relogin_setup();
        let b_before = std::fs::read(dir.join("acct-b.json")).unwrap();
        let old = Some(now_ms - 100_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 3600,
            Q_NOW + 86_400,
            (old, old),
            now_ms + 10_000,
        );
        assert_eq!(why, Some(SKIP_SESSION_CARRY));
        assert_eq!(std::fs::read(dir.join("acct-b.json")).unwrap(), b_before);
        assert_eq!(std::fs::read(dir.join("acct-a.json")).unwrap(), a_before);
    }

    // A carried reading first, then the new account's reading arrives late: the
    // session's recorded fingerprint is untouched by the carry, so the changed resets
    // still prove the switch and the late reading is filed.
    #[test]
    fn a_late_new_account_reading_after_a_carried_one_is_filed() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, _a_before) = relogin_setup();
        let old = Some(now_ms - 100_000);
        assert_eq!(
            gate_run(
                &dir,
                "acct-b",
                Q_NOW + 3600,
                Q_NOW + 86_400,
                (old, old),
                now_ms + 10_000
            ),
            Some(SKIP_SESSION_CARRY)
        );
        assert_eq!(
            gate_run(
                &dir,
                "acct-b",
                Q_NOW + 14_400,
                Q_NOW + 604_740,
                (old, old),
                now_ms + 20_000
            ),
            None
        );
        let filed = crate::usage::quota::read_own(&dir, "acct-b").unwrap();
        assert_eq!(filed.seven_day.as_ref().unwrap().resets_at, Q_NOW + 604_740);
    }

    // Both incoming resets sit on acct-b's cadence (five Q_NOW-14400 -> Q_NOW+3600,
    // seven Q_NOW-60 -> Q_NOW+604740), but the 5h reset is the old account's recorded
    // one: only the 7d window changed hands, so this is not proved to be a switch.
    #[test]
    fn a_rolled_over_five_hour_window_alone_does_not_file_the_new_account() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, _a_before) = relogin_setup();
        // replace the stale acct-b file outright: merging keeps the older 5h reset
        std::fs::remove_file(dir.join("acct-b.json")).unwrap();
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", Some(Q_NOW - 14_400), Q_NOW - 60),
            None,
        )
        .unwrap();
        let old = Some(now_ms - 100_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 3600,
            Q_NOW + 604_740,
            (old, old),
            now_ms + 10_000,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
    }

    // A reading carrying only one window cannot prove the switch on the other, so it
    // stays held even when that one window sits on the new account's cadence.
    #[test]
    fn a_single_window_reading_does_not_file_the_new_account() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, _a_before) = relogin_setup();
        let mut d = StatusInput {
            seven_day_pct: Some(0.5),
            seven_day_resets_at: Some(Q_NOW + 604_740),
            session_started_ms: Some(now_ms - 100_000),
            process_started_ms: Some(now_ms - 100_000),
            ..Default::default()
        };
        let why = record_quota_diag(
            &mut d,
            &dir,
            Some(&ident("acct-b", None)),
            "1a2b3c4d",
            "s1",
            now_ms + 10_000,
        )
        .1;
        assert_eq!(why, Some(SKIP_UNVERIFIED));
    }

    // One live window matching the new account's file is not enough when the other
    // window is off its cadence: a session bound to the old alias must prove the
    // switch, not ride on a single agreeing reset time.
    #[test]
    fn a_single_live_window_matching_the_new_file_does_not_file_the_reading() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, _a_before) = relogin_setup();
        std::fs::remove_file(dir.join("acct-b.json")).unwrap();
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", Some(Q_NOW - 3600), Q_NOW + 604_740),
            None,
        )
        .unwrap();
        let old = Some(now_ms - 100_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 7200,
            Q_NOW + 604_740,
            (old, old),
            now_ms + 10_000,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
    }

    // Changed resets are not enough when they contradict the new account's own live
    // window: the reading matches no account, so it is held and the file is untouched.
    #[test]
    fn a_reading_that_contradicts_the_new_accounts_file_is_still_held() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, _a_before) = relogin_setup();
        // give acct-b a live 7d window dated apart from the incoming reading
        crate::usage::quota::merge_snapshot_with_warn(
            &dir,
            &snap_with("acct-b", None, Q_NOW + 2 * 86_400),
            None,
        )
        .unwrap();
        let b_before = std::fs::read(dir.join("acct-b.json")).unwrap();
        let old = Some(now_ms - 100_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 7200,
            Q_NOW + 5 * 86_400,
            (old, old),
            now_ms + 10_000,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-b.json")).unwrap(), b_before);
    }

    // terra P1 (fleet 01MATGZHJN91GVPFBB61XX0R4Q): the old session's reading is acct-a's own
    // PREVIOUS window — another acct-a session has moved acct-a's file to the next live window,
    // so the stale reading is dated apart from it. That must not count as acct-b's first file:
    // an ended reading window is the old account's own past, not evidence of the new account.
    // Held, and acct-b stays unwritten.
    #[test]
    fn a_stale_old_account_reading_does_not_write_the_new_accounts_first_file() {
        let now_ms = Q_NOW * 1000;
        // acct-a's file was updated to a new live 5h window; the login is now acct-b (no file)
        let (_b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW + 7200), Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        crate::usage::logins::establish_session(usage, "1a2b3c4d", "s1", "acct-a", now_ms - 50_000);
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let old = Some(now_ms - 60_000);
        // the old session's reading still carries acct-a's previous, already-ended windows
        let why = gate_run(&dir, "acct-b", Q_NOW - 60, Q_NOW - 60, (old, old), now_ms);
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert!(!dir.join("acct-b.json").exists());
    }

    // review P1: a reading that partly agrees with the old account's file (one live window
    // matches, the other is dated apart) stays with that account — only a reading apart from
    // EVERY comparable live window of the old file is the new account's first.
    #[test]
    fn a_mixed_reading_that_partly_fits_the_old_account_is_still_held() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir) = gate_setup(snap_with("acct-a", Some(Q_NOW + 7200), Q_NOW + 86_400));
        let usage = dir.parent().unwrap();
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-a", now_ms - 100_000).unwrap();
        crate::usage::logins::establish_session(usage, "1a2b3c4d", "s1", "acct-a", now_ms - 50_000);
        crate::usage::logins::observe(usage, "1a2b3c4d", "acct-b", now_ms - 10_000).unwrap();
        let old = Some(now_ms - 60_000);
        // 5h dated apart, 7d the same live window as acct-a's: not provably acct-b's
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 3 * 86_400,
            Q_NOW + 86_400,
            (old, old),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert!(!dir.join("acct-b.json").exists());
    }

    // review P2: an existing but unreadable acct-b file is not "no file yet": the reading is
    // held and the file is left alone instead of being overwritten as a first file.
    #[test]
    fn a_corrupt_existing_file_is_not_treated_as_a_first_file() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, _a_before) = switched_login();
        std::fs::write(dir.join("acct-b.json"), b"{corrupt").unwrap();
        let before = std::fs::read(dir.join("acct-b.json")).unwrap();
        let old = Some(now_ms - 60_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 7200,
            Q_NOW + 5 * 86_400,
            (old, old),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(std::fs::read(dir.join("acct-b.json")).unwrap(), before);
    }

    // review P2 residual: a dangling acct-b.json symlink is a directory entry (which read_own
    // refuses via O_NOFOLLOW), not "no file yet": hold, and leave the link itself untouched.
    #[cfg(unix)]
    #[test]
    fn a_dangling_symlink_is_present_not_a_first_file() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, _a_before) = switched_login();
        std::os::unix::fs::symlink("nonexistent-target", dir.join("acct-b.json")).unwrap();
        let old = Some(now_ms - 60_000);
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 7200,
            Q_NOW + 5 * 86_400,
            (old, old),
            now_ms,
        );
        assert_eq!(why, Some(SKIP_UNVERIFIED));
        assert_eq!(
            std::fs::read_link(dir.join("acct-b.json")).unwrap(),
            std::path::Path::new("nonexistent-target")
        );
    }

    // T5: login changed, then the same session id was restarted: the transcript is old, the
    // process is newer than the login: rebinds to acct-b and writes
    #[test]
    fn a_restarted_process_of_an_old_session_rebinds_to_the_new_login() {
        let now_ms = Q_NOW * 1000;
        let (_b, dir, a_before) = switched_login();
        let (born, proc_start) = (Some(now_ms - 60_000), Some(now_ms - 5_000));
        let why = gate_run(
            &dir,
            "acct-b",
            Q_NOW + 7200,
            Q_NOW + 5 * 86_400,
            (born, proc_start),
            now_ms,
        );
        assert_eq!(why, None);
        assert!(dir.join("acct-b.json").exists());
        assert_eq!(std::fs::read(dir.join("acct-a.json")).unwrap(), a_before);
    }

    // PM 01MB5YKD: the old account's file can carry this very window (it was filed there by
    // mistake). A process known to have begun under the new login is not talked out of its own
    // reading by that; without the process time it still is.
    #[test]
    fn a_process_begun_under_the_new_login_files_a_window_dated_like_the_old_accounts() {
        let now_ms = Q_NOW * 1000;
        let run = |started: (Option<i64>, Option<i64>)| {
            let (b, dir, a_before) = switched_login();
            let (five, seven) = (Q_NOW + 7200, Q_NOW + 86_400);
            let why = gate_run(&dir, "acct-b", five, seven, started, now_ms);
            assert_eq!(std::fs::read(dir.join("acct-a.json")).unwrap(), a_before);
            (b, dir, why)
        };
        let (old, new) = (Some(now_ms - 60_000), Some(now_ms - 5_000));
        let (_b, dir, why) = run((old, new));
        assert_eq!(why, None);
        let filed = crate::usage::quota::read_own(&dir, "acct-b").unwrap();
        assert_eq!(filed.seven_day.unwrap().resets_at, Q_NOW + 86_400);
        // a transcript alone does not say when the process began
        let (_b, dir, why) = run((new, None));
        assert_eq!(why, Some(SKIP_SESSION_CARRY));
        assert!(!dir.join("acct-b.json").exists());
    }

    // review (grok 4.7): a known process older than the login is not rescued by a newer transcript
    #[test]
    fn a_known_old_process_is_not_rescued_by_a_new_transcript() {
        let since = 1_000_000;
        assert!(!started_after_login(
            Some(since + 60_000),
            Some(since - 5_000),
            Some(since)
        ));
        // process start unknown: the transcript stands in
        assert!(started_after_login(Some(since + 1), None, Some(since)));
        assert!(!started_after_login(Some(since - 1), None, Some(since)));
        assert!(!started_after_login(None, None, Some(since)));
        assert!(!started_after_login(
            Some(since + 60_000),
            Some(since + 60_000),
            None
        ));
    }

    // review (grok 4.7): a /proc start time can run ~1s late; a start inside the margin is no evidence
    #[test]
    fn a_process_start_inside_the_clock_margin_of_the_login_is_not_evidence() {
        let since = 1_000_000;
        assert!(!started_after_login(None, Some(since + 400), Some(since)));
        assert!(!started_after_login(
            None,
            Some(since + PROC_START_MARGIN_MS - 1),
            Some(since)
        ));
        assert!(started_after_login(
            None,
            Some(since + PROC_START_MARGIN_MS),
            Some(since)
        ));
    }
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    fn lum((r, g, b): Rgb) -> f64 {
        let f = |c: u8| {
            let x = c as f64 / 255.0;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
    }

    /// WCAG contrast ratio (L1 + 0.05) / (L2 + 0.05).
    pub(super) fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    const BLACK: Rgb = (0, 0, 0);
    const WHITE: Rgb = (255, 255, 255);

    fn need(bar: Bar) -> f64 {
        match bar {
            Bar::Text => 4.5,
            Bar::Dim => 3.0,
        }
    }

    /// Foregrounds of a line that fail `bar` against `bg`.
    fn failing(line: &str, bg: Rgb, bar: f64) -> Vec<Rgb> {
        let mut bad = Vec::new();
        for part in line.split("38;2;").skip(1) {
            let n: Vec<u8> = part
                .split([';', 'm'])
                .take(3)
                .filter_map(|x| x.parse().ok())
                .collect();
            if let [r, g, b] = n[..] {
                if contrast((r, g, b), bg) < bar {
                    bad.push((r, g, b));
                }
            }
        }
        bad
    }

    #[test]
    fn contrast_helper_matches_wcag() {
        assert!((contrast(BLACK, WHITE) - 21.0).abs() < 1e-9);
        assert!((contrast(WHITE, WHITE) - 1.0).abs() < 1e-9);
        assert!((contrast((0x77, 0x77, 0x77), WHITE) - 4.48).abs() < 0.01);
    }

    #[test]
    fn every_role_passes_its_bar_in_both_palettes() {
        for (name, dark, light, bar) in THEME_ROLES {
            let (d, l) = (contrast(dark, BLACK), contrast(light, WHITE));
            assert!(
                d >= need(bar),
                "{name} dark {dark:?} {d:.2} < {}",
                need(bar)
            );
            assert!(
                l >= need(bar),
                "{name} light {light:?} {l:.2} < {}",
                need(bar)
            );
        }
    }

    #[test]
    fn roles_that_share_a_dark_colour_share_the_light_one() {
        for a in THEME_ROLES {
            for b in THEME_ROLES {
                if a.1 == b.1 {
                    assert_eq!(a.2, b.2, "{} and {} share dark {:?}", a.0, b.0, a.1);
                }
            }
        }
    }

    /// The live pane's dark background is #1e1e1e, not black: every role must clear ITS bar
    /// (text 4.5, dim 3.0) against it. The black-based audit above passed #5c5c5c at 3.1:1, but a
    /// real capture measured it at 2.50:1 here (autopilot 01M8DV39 first caught this class on
    /// REMAIN; B114 caught BAR_EMPTY and DELIM_DIM the same way).
    #[test]
    fn every_role_passes_its_bar_on_pane_grey() {
        let pane = (0x1E, 0x1E, 0x1E);
        for (name, dark, _light, bar) in THEME_ROLES {
            let need = need(bar);
            let c = contrast(dark, pane);
            assert!(c >= need, "{name} dark {dark:?} on #1e1e1e {c:.2} < {need}");
        }
    }

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_string())
    }

    #[test]
    fn theme_detection_order_and_bad_values() {
        let none = serde_json::Value::Null;
        let light_in = serde_json::json!({"theme": "light-daltonized"});
        assert_eq!(detect_theme(env(&[]), &none), Theme::Dark);
        assert_eq!(
            detect_theme(env(&[("CODEFORGE_THEME", "light")]), &none),
            Theme::Light
        );
        assert_eq!(
            detect_theme(env(&[("CODEFORGE_THEME", "Dark")]), &light_in),
            Theme::Dark
        );
        // the settings switch beats COLORFGBG, which beats stdin
        assert_eq!(
            detect_theme(
                env(&[("CODEFORGE_THEME", "dark"), ("COLORFGBG", "0;15")]),
                &none
            ),
            Theme::Dark
        );
        assert_eq!(
            detect_theme(env(&[("COLORFGBG", "0;15")]), &none),
            Theme::Light
        );
        assert_eq!(
            detect_theme(env(&[("COLORFGBG", "15;default;0")]), &light_in),
            Theme::Dark
        );
        assert_eq!(
            detect_theme(env(&[("COLORFGBG", "0;7")]), &none),
            Theme::Light
        );
        assert_eq!(
            detect_theme(env(&[("COLORFGBG", "15;8")]), &none),
            Theme::Dark
        );
        assert_eq!(detect_theme(env(&[]), &light_in), Theme::Light);
        assert_eq!(
            detect_theme(
                env(&[]),
                &serde_json::json!({"output_style": {"theme": "light"}})
            ),
            Theme::Light
        );
        // ignored: an unknown switch value, an unparseable or out-of-range COLORFGBG
        assert_eq!(
            detect_theme(env(&[("CODEFORGE_THEME", "sepia")]), &light_in),
            Theme::Light
        );
        assert_eq!(
            detect_theme(env(&[("COLORFGBG", "x;y")]), &none),
            Theme::Dark
        );
        assert_eq!(
            detect_theme(env(&[("COLORFGBG", "0;200")]), &light_in),
            Theme::Light
        );
    }

    #[test]
    fn apply_theme_recolours_plain_and_bold_codes_and_keeps_text() {
        let line = format!("{}{}", tc("a", MODEL_C), tc_bold("b", DELIM));
        let light = apply_theme(&line, Theme::Light);
        // Light values are quantiser-native 51-multiples / grey-ramp steps (see THEME_ROLES):
        // CC's round(v/51) draws exactly #875F00 and #767676 from these.
        assert!(light.contains("38;2;102;51;0m"), "{light:?}");
        assert!(light.contains("38;2;118;118;118m"), "{light:?}");
        assert_eq!(strip(&light), "ab");
        assert_eq!(apply_theme(&line, Theme::Dark), line);
    }

    fn strip(s: &str) -> String {
        let mut out = String::new();
        let mut esc = false;
        for c in s.chars() {
            match (esc, c) {
                (false, '\x1b') => esc = true,
                (true, 'm') => esc = false,
                (true, _) => {}
                (false, c) => out.push(c),
            }
        }
        out
    }

    fn sample_line() -> String {
        THEME_ROLES
            .iter()
            .map(|r| tc(r.0, r.1))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn light_line_passes_on_white_and_dark_line_on_black() {
        assert_eq!(
            failing(&apply_theme(&sample_line(), Theme::Light), WHITE, 3.0),
            vec![]
        );
        assert_eq!(failing(&sample_line(), BLACK, 3.0), vec![]);
    }

    /// Reverse control (PM 01M88BD7K5): with theme detection off, a light terminal gets the dark
    /// palette, and the light contrast check must report failing colours.
    #[test]
    fn light_check_fails_when_detection_is_off() {
        let detection_off = Theme::Dark;
        let bad = failing(&apply_theme(&sample_line(), detection_off), WHITE, 3.0);
        assert!(!bad.is_empty(), "the light check found nothing to fail");
        assert!(bad.contains(&MODEL_C), "{bad:?}");
    }
}
