//! Pet view snapshot — `<live_base>/codeforge/pet.json`.
//!
//! A small, display-ready JSON copy of the pet (state + village + ASCII art)
//! written next to the statusline's live context files, so UI readers
//! (e.g. a Claude Code mod pane) can draw the pet without spawning
//! `codeforge` or depending on the reader's cwd having a `.codeforge/`.
//!
//! Writers: `codeforge statusline` after every render (it runs in every
//! session, any cwd) and `codeforge adopt` right after a pet is created.
//! Readers only read; the file is replaced atomically (same-dir temp +
//! rename, mode 0600) by `crate::live::write_live_json`.
//!
//! Schema `codeforge.pet-view/1`:
//! ```json
//! {
//!   "schema": "codeforge.pet-view/1",
//!   "written_at": "<RFC3339 UTC>",
//!   "pet": null | {
//!     "name": "Ferris", "level": 1, "xp": 0, "xp_to_next": 100,
//!     "hp": 16, "atk": 19, "def": 11, "sup": 18, "ver": 13,
//!     "mood": 80 | null, "strategy": "explorer" | null, "message": "..." | null
//!   },
//!   "village": null | {
//!     "id": "rust", "display_name": "The Forge-Ruins", "language": "Rust",
//!     "tagline": "...", "rgb": [215, 95, 0],
//!     "art_small": ["..."], "art_full": ["..."]
//!   }
//! }
//! ```
//! `pet` and `village` are both `null` when no pet has been adopted yet.
//!
//! Contract: `village.art_small` is always exactly 6 lines. The row-count
//! spec is owned by `village.rs` (test `every_village_small_art_is_six_rows`);
//! the test below pins `art_small` length 6 so a village redraw cannot break
//! the contract silently.

use crate::pet::state::PetState;
use crate::pet::village::Village;
use serde_json::{json, Value};
use std::io;
use std::path::Path;

pub const SCHEMA: &str = "codeforge.pet-view/1";
/// Purpose segment under the live base (siblings: `context/`).
pub const DIR: &str = "codeforge";
pub const FILE: &str = "pet.json";

/// Optional live extras the statusline knows but `adopt` does not.
#[derive(Debug, Default, Clone, Copy)]
pub struct Extras<'a> {
    pub mood: Option<u32>,
    pub strategy: Option<&'static str>,
    pub message: Option<&'a str>,
}

/// Build the snapshot. `pet = None` ⇒ the "no pet yet" record.
pub fn build(pet: Option<(&PetState, &Village)>, extras: Extras<'_>, written_at: &str) -> Value {
    let Some((p, v)) = pet else {
        return json!({ "schema": SCHEMA, "written_at": written_at, "pet": null, "village": null });
    };
    let (r, g, b) = v.rgb();
    json!({
        "schema": SCHEMA,
        "written_at": written_at,
        "pet": {
            "name": p.name,
            "level": p.level,
            "xp": p.xp,
            "xp_to_next": p.xp_to_next,
            "hp": p.hp,
            "atk": p.atk,
            "def": p.def,
            "sup": p.sup,
            "ver": p.ver,
            "mood": extras.mood,
            "strategy": extras.strategy,
            "message": extras.message,
        },
        "village": {
            "id": v.id,
            "display_name": v.display_name,
            "language": v.language,
            "tagline": v.tagline,
            "rgb": [r, g, b],
            "art_small": v.ascii_small.lines().collect::<Vec<_>>(),
            "art_full": v.ascii_full.lines().collect::<Vec<_>>(),
            "sprite": crate::pet::sprite::to_json(crate::pet::sprite::for_village(v.id)),
            "sprite_mini": crate::pet::sprite::mini_to_json(crate::pet::sprite::mini_for_village(v.id)),
        },
    })
}

/// Write `value` to `<base>/codeforge/pet.json`.
pub fn write_to(base: &Path, value: &Value) -> io::Result<()> {
    crate::live::write_live_json(&base.join(DIR), FILE, value)
}

/// Build and write to the resolved live base. Best-effort: a failure is one
/// stderr line, never an error for the caller (statusline must still render).
pub fn publish(pet: Option<(&PetState, &Village)>, extras: Extras<'_>) {
    let (base, _source) = crate::live::resolve_live_base();
    let value = build(pet, extras, &chrono::Utc::now().to_rfc3339());
    if let Err(e) = write_to(&base, &value) {
        eprintln!("codeforge: failed to write pet view snapshot: {e}");
    }
}

/// Schema of the per-session view (`<live_base>/codeforge/session/<sid>.json`).
pub const SESSION_SCHEMA: &str = "codeforge.session-view/1";
/// Directory under [`DIR`] that holds one session view per session id.
pub const SESSION_DIR: &str = "session";

/// The per-session view: memory and brain lights for UI readers of this session only
/// (`pet.json` is shared by every session, so per-project state must not go there).
#[allow(clippy::too_many_arguments)]
pub fn build_session_view(
    raw_sid: &str,
    memory_light: &str,
    active: usize,
    brain_light: &str,
    quota_skip: Option<&str>,
    quota_duplicates: &[String],
    quota_warn: Option<&str>,
    quota_account: &str,
    stdin_reading: (Option<f64>, Option<i64>, Option<f64>, Option<i64>),
    api_ms: Option<i64>,
    lane: &str,
    seat: Option<&str>,
    registered_pool: Option<&str>,
    pool_check: Option<&str>,
    written_at: &str,
) -> Value {
    let own_window = |pct: Option<f64>, at: Option<i64>| -> Value {
        match (pct, at) {
            (Some(p), Some(at)) => json!({"pct": p, "resets_at": at}),
            _ => Value::Null,
        }
    };
    json!({
        "schema": SESSION_SCHEMA,
        "session_id": raw_sid,
        "written_at": written_at,
        "memory": { "light": memory_light, "active": active },
        "brain": { "light": brain_light },
        // Diagnostic: why this statusline run wrote no quota file (`null` = reading was merged).
        // Values: no_rate_limits, no_login, session_carry_other_alias, merge_refused_no_org_id,
        // merge_error, invalid_alias, pool_unconfirmed, account_unverified, reading_conflict,
        // session_unverified (statusline.rs `SKIP_*`).
        // `account`: the alias this run handed a reading to the quota file with (skip_reason is
        // `null`), else "unknown" (all seats, login-type too).
        // `own`: this process's stdin `rate_limits` only, saved before the quota-file merge —
        // never what is drawn, never a quota file. A window with pct or resets_at missing is null
        // (never 0); with no reading both are null and `own` is still there. Readers: a window
        // whose resets_at has passed is not a current value. `read_at_ms` is when
        // a response last brought it ([`own_read_at_ms`], filled at write; null = unknown);
        // `api_ms` is the process's cumulative API time, kept to tell the next run's response
        // from a re-send. No alias, org or email inside `own`.
        "quota": {
            "lane": lane,
            "seat": seat,
            "registered_pool": registered_pool,
            "pool_check": pool_check,
            "skip_reason": quota_skip,
            "duplicates": quota_duplicates,
            "warn": quota_warn,
            "account": quota_account,
            "own": {
                "five_hour": own_window(stdin_reading.0, stdin_reading.1),
                "seven_day": own_window(stdin_reading.2, stdin_reading.3),
                "read_at_ms": null,
                "api_ms": api_ms,
            },
        },
    })
}

/// Write the session view atomically; the file name never contains a slash.
pub fn write_session_view_to(base: &Path, value: &Value) -> io::Result<()> {
    let raw_sid = value["session_id"].as_str().unwrap_or("");
    let name = format!("{}.json", crate::live::sanitize_session_id(raw_sid));
    crate::live::write_live_json(&base.join(DIR).join(SESSION_DIR), &name, value)
}

/// When a response last brought the reading in `value`, judged against this session's previous
/// view: other numbers, or a larger cumulative API time, are a new response (now); otherwise the
/// run re-sent an old reading and it keeps its time. No previous view with `own` = unknown.
fn own_read_at_ms(prev: Option<&Value>, value: &Value, now_ms: i64) -> Option<i64> {
    let prev = prev.filter(|p| p["session_id"] == value["session_id"])?;
    let (old, new) = (&prev["quota"]["own"], &value["quota"]["own"]);
    if !old.is_object() || (new["five_hour"].is_null() && new["seven_day"].is_null()) {
        return None;
    }
    // the previous view was read back from JSON, which may move a fraction's last bit
    let same_window = |k: &str| {
        let pct = |v: &Value| v[k]["pct"].as_f64();
        old[k]["resets_at"] == new[k]["resets_at"]
            && match (pct(old), pct(new)) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                (a, b) => a == b,
            }
    };
    let same = same_window("five_hour") && same_window("seven_day");
    let answered =
        matches!((old["api_ms"].as_i64(), new["api_ms"].as_i64()), (Some(a), Some(b)) if b > a);
    if same && !answered {
        old["read_at_ms"].as_i64()
    } else {
        Some(now_ms)
    }
}

/// Best-effort: failure prints one stderr line, like [`publish`].
#[allow(clippy::too_many_arguments)]
pub fn write_session_view(
    raw_sid: &str,
    memory_light: &str,
    active: usize,
    brain_light: &str,
    quota_skip: Option<&str>,
    quota_duplicates: &[String],
    quota_warn: Option<&str>,
    quota_account: &str,
    stdin_reading: (Option<f64>, Option<i64>, Option<f64>, Option<i64>),
    api_ms: Option<i64>,
    lane: &str,
    seat: Option<&str>,
    registered_pool: Option<&str>,
    pool_check: Option<&str>,
) {
    let (base, _source) = crate::live::resolve_live_base();
    let now = chrono::Utc::now();
    let mut value = build_session_view(
        raw_sid,
        memory_light,
        active,
        brain_light,
        quota_skip,
        quota_duplicates,
        quota_warn,
        quota_account,
        stdin_reading,
        api_ms,
        lane,
        seat,
        registered_pool,
        pool_check,
        &now.to_rfc3339(),
    );
    let name = format!("{}.json", crate::live::sanitize_session_id(raw_sid));
    let prev = std::fs::read(base.join(DIR).join(SESSION_DIR).join(name))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    value["quota"]["own"]["read_at_ms"] = json!(own_read_at_ms(
        prev.as_ref(),
        &value,
        now.timestamp_millis()
    ));
    if let Err(e) = write_session_view_to(&base, &value) {
        eprintln!("codeforge: failed to write session view: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pet::village::VILLAGES;

    #[test]
    fn session_view_carries_lights_and_raw_sid() {
        let v = build_session_view(
            "a/b:c d",
            "active",
            12,
            "ok",
            Some("no_rate_limits"),
            &["acct-a>acct-b".to_string()],
            Some("alias_overridden_by_login"),
            "unknown",
            (Some(0.04), Some(1799272800), None, None),
            None,
            "login",
            None,
            None,
            None,
            "2026-10-31T00:00:00Z",
        );
        assert_eq!(v["schema"], SESSION_SCHEMA);
        assert_eq!(v["session_id"], "a/b:c d");
        assert_eq!(v["written_at"], "2026-10-31T00:00:00Z");
        assert_eq!(v["memory"]["light"], "active");
        assert_eq!(v["memory"]["active"], 12);
        assert_eq!(v["brain"]["light"], "ok");
        assert_eq!(v["quota"]["skip_reason"], "no_rate_limits");
        assert_eq!(v["quota"]["lane"], "login");
        assert!(v["quota"]["seat"].is_null());
        assert!(v["quota"]["registered_pool"].is_null());
        assert!(v["quota"]["pool_check"].is_null());
        assert_eq!(v["quota"]["duplicates"][0], "acct-a>acct-b");
        assert_eq!(v["quota"]["warn"], "alias_overridden_by_login");
        assert_eq!(v["quota"]["account"], "unknown");
        assert_eq!(v["quota"]["own"]["five_hour"]["pct"], 0.04);
        assert_eq!(v["quota"]["own"]["five_hour"]["resets_at"], 1799272800);
        assert!(v["quota"]["own"]["seven_day"].is_null());
        assert!(v["quota"]["own"]["read_at_ms"].is_null());
        let w = build_session_view(
            "s",
            "empty",
            0,
            "hidden",
            None,
            &[],
            None,
            "acct-11111111",
            (None, None, None, None),
            Some(123),
            "login",
            None,
            None,
            None,
            "2026-10-31T00:00:00Z",
        );
        assert!(w["quota"]["skip_reason"].is_null());
        assert!(w["quota"]["warn"].is_null());
        assert_eq!(w["quota"]["account"], "acct-11111111");
        assert!(w["quota"]["own"]["five_hour"].is_null());
        assert!(w["quota"]["own"]["seven_day"].is_null());
        assert_eq!(w["quota"]["own"]["api_ms"], 123);
    }

    #[test]
    fn own_only_seven_day_leaves_five_hour_null() {
        let v = build_session_view(
            "s",
            "empty",
            0,
            "hidden",
            Some("pool_unconfirmed"),
            &[],
            None,
            "unknown",
            (None, None, Some(0.5), Some(2000)),
            None,
            "login",
            None,
            None,
            None,
            "t",
        );
        assert!(v["quota"]["own"]["five_hour"].is_null());
        assert_eq!(v["quota"]["own"]["seven_day"]["pct"], 0.5);
    }

    #[test]
    fn session_view_lands_under_sanitized_name() {
        let dir = tempfile::tempdir().unwrap();
        let v = build_session_view(
            "a/b:c d",
            "empty",
            0,
            "hidden",
            None,
            &[],
            None,
            "unknown",
            (None, None, None, None),
            None,
            "login",
            None,
            None,
            None,
            "2026-10-31T00:00:00Z",
        );
        write_session_view_to(dir.path(), &v).unwrap();
        let path = dir.path().join(DIR).join(SESSION_DIR).join("a_b_c_d.json");
        let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back["memory"]["light"], "empty");
    }

    fn ferris() -> PetState {
        PetState {
            village: "rust".into(),
            name: "Ferris".into(),
            level: 3,
            xp: 25,
            xp_to_next: 100,
            atk: 19,
            hp: 16,
            def: 11,
            sup: 18,
            ver: 13,
        }
    }

    #[test]
    fn no_pet_record_has_null_pet_and_village() {
        let v = build(None, Extras::default(), "2026-10-31T00:00:00Z");
        assert_eq!(v["schema"], SCHEMA);
        assert!(v["pet"].is_null());
        assert!(v["village"].is_null());
    }

    #[test]
    fn pet_record_carries_state_village_and_indented_art() {
        let rust = VILLAGES.iter().find(|v| v.id == "rust").unwrap();
        let p = ferris();
        let extras = Extras {
            mood: Some(80),
            strategy: Some("explorer"),
            message: Some("hi"),
        };
        let v = build(Some((&p, rust)), extras, "2026-10-31T00:00:00Z");
        assert_eq!(v["pet"]["name"], "Ferris");
        assert_eq!(v["pet"]["level"], 3);
        assert_eq!(v["pet"]["xp_to_next"], 100);
        assert_eq!(v["pet"]["mood"], 80);
        assert_eq!(v["pet"]["strategy"], "explorer");
        assert_eq!(v["village"]["id"], "rust");
        assert_eq!(v["village"]["rgb"], json!([0xD7, 0x5F, 0x00]));
        assert_eq!(v["village"]["art_full"][0], "   _~^~^~_");
        assert_eq!(v["village"]["art_small"].as_array().unwrap().len(), 6);
    }

    #[test]
    fn rust_village_carries_a_valid_sprite() {
        let rust = VILLAGES.iter().find(|v| v.id == "rust").unwrap();
        let v = build(
            Some((&ferris(), rust)),
            Extras::default(),
            "2026-10-31T00:00:00Z",
        );
        let s = &v["village"]["sprite"];
        assert!(s.is_object(), "rust village should carry a sprite, got {s}");
        let m = &v["village"]["sprite_mini"];
        assert_eq!(
            m["width"], 16,
            "rust village should carry a 16x12 mini sprite, got {m}"
        );
        assert_eq!(s["width"], 24);
        assert_eq!(s["height"], 24);
        assert_eq!(s["transparent"], ".");
        assert_eq!(s["frame_ms"], 500);
        assert_eq!(s["palette"]["o"], json!([215, 95, 0]));
        let frames = s["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 2);
        for f in frames {
            let rows = f.as_array().unwrap();
            assert_eq!(rows.len(), 24);
            assert!(rows
                .iter()
                .all(|r| r.as_str().unwrap().chars().count() == 24));
        }
    }

    #[test]
    fn every_village_view_writes_both_sprite_keys() {
        for v in VILLAGES {
            let p = PetState {
                village: v.id.into(),
                ..ferris()
            };
            let view = build(Some((&p, v)), Extras::default(), "2026-10-31T00:00:00Z");
            let village = view["village"].as_object().unwrap();
            assert!(
                village.contains_key("sprite"),
                "sprite key must always be written"
            );
            assert!(
                view["village"]["sprite"].is_object(),
                "{} must carry a sprite object",
                v.id
            );
            assert!(
                village.contains_key("sprite_mini"),
                "sprite_mini key must always be written"
            );
            assert!(
                view["village"]["sprite_mini"].is_object(),
                "{} must carry a sprite_mini object",
                v.id
            );
        }
    }

    #[test]
    fn write_to_lands_under_codeforge_dir() {
        let dir = tempfile::tempdir().unwrap();
        let value = build(None, Extras::default(), "2026-10-31T00:00:00Z");
        write_to(dir.path(), &value).unwrap();
        let text = std::fs::read_to_string(dir.path().join(DIR).join(FILE)).unwrap();
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["schema"], SCHEMA);
    }
}
