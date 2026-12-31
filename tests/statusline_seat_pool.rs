//! Token-lane quota filing by the registered fleet seat pool (fleet 01MB2TY1C052K6WVZ96CBFNZM6):
//! the compiled binary against a fake registration in a sandboxed HOME / data dir / live dir.
#![cfg(target_os = "linux")]

use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const ALIAS: &str = "acct-11111111";
const UNCONFIRMED: &str = "池名待確認";
const CONFLICT: &str = "讀數矛盾";
const UNVERIFIED_ACCOUNT: &str = "帳號未核對";

struct Sandbox {
    tmp: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let tmp = tempfile::Builder::new()
            .prefix("cf-sp-")
            .tempdir_in("/dev/shm")
            .unwrap();
        for d in ["home", "proj", "data", "live", "xdg", "cfg"] {
            std::fs::create_dir_all(tmp.path().join(d)).unwrap();
        }
        let s = Sandbox { tmp };
        std::fs::write(
            s.path("pools.tsv"),
            format!("pool-a\t/never-opened\t{ALIAS}\npool-b\t/never-opened\tacct-22222222\n"),
        )
        .unwrap();
        s.put(
            "home/.local/state/fleet/seat-pool/s1.json",
            r#"{"pool":"pool-a","kind":"token","decl":"ok","written_at_ms":1,"pool_key":"not-read"}"#,
        );
        s
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.tmp.path().join(rel)
    }

    fn put(&self, rel: &str, text: &str) {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn launch_pool(&self, pool: &str) {
        self.put(
            "home/.local/state/fleet/seat-launch-records/s1.json",
            &json!({ "pool": pool }).to_string(),
        );
    }

    fn run(&self, args: &[&str], token: bool, stdin: &str) -> String {
        self.run_alias(args, token, None, stdin)
    }

    fn run_alias(&self, args: &[&str], token: bool, alias: Option<&str>, stdin: &str) -> String {
        let mut env = Vec::new();
        if let Some(a) = alias {
            env.push(("CODEFORGE_ACCOUNT_ALIAS", a));
        }
        if token {
            // presence only is read; this is not a credential
            env.push(("CLAUDE_CODE_OAUTH_TOKEN", "fake-for-test"));
        }
        self.run_env(args, &env, stdin)
    }

    fn run_env(&self, args: &[&str], env: &[(&str, &str)], stdin: &str) -> String {
        let mut c = Command::new(env!("CARGO_BIN_EXE_codeforge"));
        c.args(args)
            .current_dir(self.path("proj"))
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("CODEFORGE_DIR")
            .env_remove("CODEFORGE_ACCOUNT_ALIAS")
            .env_remove("CLAUDE_CODE_OAUTH_TOKEN")
            .env_remove("AUTOPILOT_ACCOUNT")
            .env("HOME", self.path("home"))
            .env("XDG_RUNTIME_DIR", self.path("xdg"))
            .env("CLAUDE_CONFIG_DIR", self.path("cfg"))
            .env("CODEFORGE_DATA_DIR", self.path("data"))
            .env("AUTOPILOT_LIVE_DIR", self.path("live"))
            .env("CODEFORGE_USAGE_AUTOCOLLECT", "0")
            .env("CODEFORGE_LOCALE", "zh-TW")
            .env("CODEFORGE_WIDTH", "240")
            .env("FLEET_SEAT", "s1")
            .env("CODEFORGE_POOL_ALIAS_FILE", self.path("pools.tsv"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c.envs(env.iter().copied());
        let mut child = c.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn statusline(&self, token: bool, stdin: &Value) -> String {
        let line = self.run(&["statusline"], token, &stdin.to_string());
        assert_eq!(line.lines().count(), 1, "{line:?}");
        line
    }

    fn quota_file(&self) -> Option<Value> {
        let p = self.path(&format!("live/codeforge/usage/quota/{ALIAS}.json"));
        std::fs::read_to_string(p)
            .ok()
            .map(|t| serde_json::from_str(&t).unwrap())
    }

    fn view(&self, sid: &str) -> Value {
        let p = self.path(&format!("live/codeforge/session/{sid}.json"));
        serde_json::from_str::<Value>(&std::fs::read_to_string(p).unwrap()).unwrap()["quota"]
            .clone()
    }

    /// Move every recorded time `secs` into the past, in the quota files and the session
    /// gate alike: as if that long had passed.
    fn age(&self, secs: i64) {
        fn shift(v: &mut Value, ms: i64) {
            match v {
                Value::Object(o) => {
                    for (k, x) in o.iter_mut() {
                        let timed = matches!(
                            k.as_str(),
                            "at_ms" | "seen_at_ms" | "written_at_ms" | "observed_at_ms"
                        );
                        match x.as_i64() {
                            // the sign of a time carries meaning: keep it
                            Some(t) if timed => *x = json!(t - ms * t.signum()),
                            _ => shift(x, ms),
                        }
                    }
                }
                Value::Array(a) => a.iter_mut().for_each(|x| shift(x, ms)),
                _ => {}
            }
        }
        let usage = self.path("live/codeforge/usage");
        for dir in [usage.clone(), usage.join("quota")] {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let ours = e.path().parent() == Some(usage.join("quota").as_path())
                    || name.starts_with("sessions-");
                if !ours || !name.ends_with(".json") {
                    continue;
                }
                let mut v: Value =
                    serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
                shift(&mut v, secs * 1000);
                std::fs::write(e.path(), v.to_string()).unwrap();
            }
        }
    }

    fn quota_files(&self) -> Vec<(String, Value)> {
        let dir = self.path("live/codeforge/usage/quota");
        let mut out: Vec<(String, Value)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
            .map(|e| {
                let text = std::fs::read_to_string(e.path()).unwrap();
                (
                    e.file_name().to_string_lossy().into_owned(),
                    serde_json::from_str(&text).unwrap(),
                )
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    fn put_book(&self, alias: &str, book: &Value) {
        self.put(
            &format!("live/codeforge/usage/quota/{alias}.json"),
            &book.to_string(),
        );
    }

    /// No registration and no launch record for this seat.
    fn unregister(&self) {
        std::fs::rename(
            self.path("home/.local/state/fleet/seat-pool/s1.json"),
            self.path("registration.off"),
        )
        .unwrap();
    }

    fn login_as(&self, email: &str, org_uuid: &str) {
        let a = json!({
            "accountUuid": format!("account-of-{email}"),
            "emailAddress": email,
            "organizationName": "Test Org",
            "organizationUuid": org_uuid,
        });
        self.put(
            "cfg/.claude.json",
            &json!({ "oauthAccount": a }).to_string(),
        );
    }

    /// The alias the statusline derived for the current login (from its login timeline).
    fn login_alias(&self) -> String {
        for e in std::fs::read_dir(self.path("live/codeforge/usage"))
            .unwrap()
            .flatten()
        {
            if e.file_name().to_string_lossy().starts_with("logins-") {
                let v: Value =
                    serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
                let last = v["entries"].as_array().unwrap().last().unwrap();
                return last["alias"].as_str().unwrap().to_string();
            }
        }
        panic!("no login timeline");
    }

    /// A login seat whose session `sid` is bound to its account, with a book holding `five`.
    fn bound_login(&self, sid: &str, five: (u32, i64)) -> String {
        self.login_as("t@example.invalid", "org-uuid-1");
        self.statusline(false, &reading(sid, Some(five), None));
        let alias = self.login_alias();
        self.put_book(&alias, &book(&alias, five, None));
        self.statusline(false, &reading(sid, Some(five), None));
        assert!(self.view(sid)["skip_reason"].is_null(), "setup");
        alias
    }

    fn pinned(&self, sid: &str) -> String {
        let dir = self.path("live/codeforge/usage");
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with("pins-") {
                let v: Value =
                    serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
                if let Some(a) = v[sid]["alias"].as_str() {
                    return a.to_string();
                }
            }
        }
        String::new()
    }
}

fn book(alias: &str, five: (u32, i64), org_id: Option<&str>) -> Value {
    let now_ms = soon(0) * 1000;
    json!({
        "schema": "codeforge.quota/1",
        "alias": alias,
        "org": null,
        "org_id": org_id,
        "email": null,
        "root": null,
        "written_at_ms": now_ms,
        "five_hour": {
            "pct": f64::from(five.0) / 100.0,
            "resets_at": five.1,
            "seen_at_ms": now_ms,
            "seen_by": "planted",
        },
        "seven_day": null,
    })
}

/// (pct, resets_at) of the five hour window on disk.
fn five_of(book: &Value) -> (f64, i64) {
    (
        book["five_hour"]["pct"].as_f64().unwrap(),
        book["five_hour"]["resets_at"].as_i64().unwrap(),
    )
}

fn soon(secs: i64) -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + secs
}

fn reading(sid: &str, five: Option<(u32, i64)>, seven: Option<(u32, i64)>) -> Value {
    let mut limits = serde_json::Map::new();
    for (key, w) in [("five_hour", five), ("seven_day", seven)] {
        if let Some((pct, at)) = w {
            limits.insert(key.into(), json!({"used_percentage": pct, "resets_at": at}));
        }
    }
    json!({"session_id": sid, "rate_limits": limits})
}

#[test]
fn matching_registration_files_under_the_table_alias() {
    let s = Sandbox::new();
    let (f, d) = (soon(3600), soon(3 * 86400));
    let input = reading("ok", Some((4, f)), Some((7, d)));
    let line = s.statusline(true, &input);
    assert!(!line.contains(UNCONFIRMED), "{line:?}");
    assert_eq!(s.quota_file().unwrap()["five_hour"]["pct"], 0.04);
    let q = s.view("ok");
    assert_eq!(q["account"], ALIAS);
    assert_eq!(q["own"]["five_hour"], json!({"pct": 0.04, "resets_at": f}));
    assert_eq!(q["own"]["seven_day"], json!({"pct": 0.07, "resets_at": d}));
    assert!(q["own"]["read_at_ms"].is_null(), "first run: unknown");
    assert_eq!(s.pinned("ok"), ALIAS);
}

#[test]
fn contradicting_launch_record_writes_nothing() {
    let s = Sandbox::new();
    s.launch_pool("pool-b");
    let line = s.statusline(true, &reading("bad", Some((4, soon(3600))), None));
    assert!(line.contains(UNCONFIRMED), "{line:?}");
    assert!(line.contains("4%"), "{line:?}");
    assert!(s.quota_file().is_none());
    let q = s.view("bad");
    assert_eq!(q["skip_reason"], "pool_unconfirmed");
    assert_eq!(q["account"], "unknown");
    assert_eq!(q["own"]["five_hour"]["pct"], 0.04);
    assert!(q["own"]["seven_day"].is_null());
    assert_eq!(s.pinned("bad"), "unattributed");
}

#[test]
fn a_running_window_dated_apart_from_the_file_is_a_conflict() {
    let s = Sandbox::new();
    s.statusline(true, &reading("first", Some((40, soon(3600))), None));
    let before = s.quota_file().unwrap();
    let line = s.statusline(true, &reading("other", Some((5, soon(3 * 3600))), None));
    assert!(line.contains(CONFLICT), "{line:?}");
    assert_eq!(s.quota_file().unwrap(), before);
    assert_eq!(s.view("other")["skip_reason"], "reading_conflict");
    assert_eq!(s.pinned("other"), "unattributed");
}

#[test]
fn own_stays_the_stdin_value_when_the_file_is_higher() {
    let s = Sandbox::new();
    let at = soon(3600);
    s.statusline(true, &reading("high", Some((80, at)), None));
    let line = s.statusline(true, &reading("low", Some((10, at)), None));
    // the book keeps the higher figure; a lane's row draws its own
    assert_eq!(s.quota_file().unwrap()["five_hour"]["pct"], 0.8);
    assert!(line.contains("10%"), "{line:?}");
    assert_eq!(s.view("low")["own"]["five_hour"]["pct"], 0.1);
}

#[test]
fn only_seven_day_and_no_rate_limits() {
    let s = Sandbox::new();
    s.statusline(true, &reading("seven", None, Some((7, soon(86400)))));
    let q = s.view("seven");
    assert!(q["own"]["five_hour"].is_null());
    assert_eq!(q["own"]["seven_day"]["pct"], 0.07);
    s.statusline(true, &json!({"session_id": "none"}));
    let q = s.view("none");
    assert_eq!(
        q["own"],
        json!({"five_hour": null, "seven_day": null, "read_at_ms": null, "api_ms": null})
    );
    assert_eq!(q["account"], "unknown");
}

#[test]
fn a_verified_lane_files_into_a_book_with_a_known_org() {
    let s = Sandbox::new();
    let at = soon(3600);
    s.statusline(true, &reading("seed", Some((40, at)), None));
    let mut planted = s.quota_file().unwrap();
    planted["org_id"] = json!("org-known");
    planted["org"] = json!("Known Org");
    planted["email"] = json!("k@example.invalid");
    planted["root"] = json!("0a1b2c3d");
    planted["identity_tier"] = json!("present");
    s.put_book(ALIAS, &planted);
    s.statusline(true, &reading("lane", Some((50, at)), None));
    let q = s.view("lane");
    assert!(q["skip_reason"].is_null(), "{q}");
    assert_eq!(q["account"], ALIAS);
    let after = s.quota_file().unwrap();
    assert_eq!(five_of(&after), (0.5, at));
    for k in ["org_id", "org", "email", "root", "identity_tier"] {
        assert_eq!(after[k], planted[k], "{k}");
    }
}

#[test]
fn an_early_reset_replaces_an_aged_book_for_a_verified_lane() {
    let s = Sandbox::new();
    let (old_at, new_at) = (soon(3600), soon(4 * 3600));
    let mut planted = book(ALIAS, (90, old_at), Some("org-known"));
    planted["root"] = json!("0a1b2c3d");
    s.put_book(ALIAS, &planted);
    s.age(3600);
    let line = s.statusline(true, &reading("new", Some((2, new_at)), None));
    assert!(!line.contains(CONFLICT), "{line:?}");
    let after = s.quota_file().unwrap();
    assert_eq!(five_of(&after), (0.02, new_at));
    assert_eq!(after["org_id"], "org-known");
    assert_eq!(after["root"], "0a1b2c3d");
    assert_eq!(s.pinned("new"), ALIAS);
}

#[test]
fn an_early_reset_replaces_an_aged_book_for_a_bound_login() {
    let s = Sandbox::new();
    let (old_at, new_at) = (soon(3600), soon(4 * 3600));
    let alias = s.bound_login("me", (90, old_at));
    s.age(3600);
    let line = s.statusline(false, &reading("me", Some((2, new_at)), None));
    assert!(!line.contains(CONFLICT), "{line:?}");
    let q = s.view("me");
    assert!(q["skip_reason"].is_null(), "{q}");
    let files = s.quota_files();
    let after = &files.iter().find(|f| f.0.starts_with(&alias)).unwrap().1;
    assert_eq!(five_of(after), (0.02, new_at));
}

#[test]
fn a_session_that_saw_the_reset_itself_replaces_at_once() {
    let s = Sandbox::new();
    let (old_at, new_at) = (soon(3600), soon(4 * 3600));
    // twice: the first sighting's age is unknown, the second reading is a new response
    s.statusline(true, &reading("me", Some((80, old_at)), None));
    s.statusline(true, &reading("me", Some((90, old_at)), None));
    s.age(2);
    s.statusline(true, &reading("me", Some((2, new_at)), None));
    let q = s.view("me");
    assert!(q["skip_reason"].is_null(), "{q}");
    assert_eq!(five_of(&s.quota_file().unwrap()), (0.02, new_at));
}

#[test]
fn a_window_past_its_reset_gives_way() {
    let s = Sandbox::new();
    s.put_book(ALIAS, &book(ALIAS, (90, soon(-60)), None));
    let at = soon(4 * 3600);
    s.statusline(true, &reading("next", Some((3, at)), None));
    assert_eq!(five_of(&s.quota_file().unwrap()), (0.03, at));
}

#[test]
fn an_idle_session_resending_the_old_window_changes_nothing() {
    let s = Sandbox::new();
    let (old_at, new_at) = (soon(3600), soon(4 * 3600));
    s.statusline(true, &reading("idle", Some((80, old_at)), None));
    s.statusline(true, &reading("idle", Some((90, old_at)), None));
    s.age(3600);
    s.statusline(true, &reading("busy", Some((2, new_at)), None));
    let after = s.quota_file().unwrap();
    assert_eq!(five_of(&after), (0.02, new_at), "setup");
    let line = s.statusline(true, &reading("idle", Some((90, old_at)), None));
    assert!(!line.contains(CONFLICT), "older, not a conflict: {line:?}");
    assert!(s.view("idle")["skip_reason"].is_null());
    assert_eq!(five_of(&s.quota_file().unwrap()), (0.02, new_at));
}

#[test]
fn an_ended_reading_window_leaves_the_book_alone() {
    let s = Sandbox::new();
    let at = soon(3600);
    s.put_book(ALIAS, &book(ALIAS, (20, at), None));
    let line = s.statusline(true, &reading("late", Some((99, soon(-60))), None));
    assert!(!line.contains(CONFLICT), "{line:?}");
    assert!(
        line.contains("讀數已過期") || line.contains("20%"),
        "{line:?}"
    );
    assert_eq!(five_of(&s.quota_file().unwrap()), (0.2, at));
}

#[test]
fn an_unknown_age_reading_with_an_earlier_reset_is_refused_however_old_the_book() {
    let s = Sandbox::new();
    let at = soon(4 * 3600);
    s.put_book(ALIAS, &book(ALIAS, (20, at), None));
    s.age(3600);
    let before = s.quota_file().unwrap();
    for _ in 0..2 {
        let line = s.statusline(true, &reading("who", Some((70, soon(3600))), None));
        assert!(line.contains(CONFLICT), "{line:?}");
        assert!(line.contains("70%"), "{line:?}");
    }
    assert_eq!(s.quota_file().unwrap(), before);
    assert_eq!(s.view("who")["skip_reason"], "reading_conflict");
    assert_eq!(s.pinned("who"), "unattributed");
}

#[test]
fn two_sessions_disagreeing_within_ten_minutes_never_overwrite_by_resending() {
    for other_at in [soon(1800), soon(4 * 3600)] {
        let s = Sandbox::new();
        s.statusline(true, &reading("a", Some((40, soon(3600))), None));
        let before = s.quota_file().unwrap();
        let line = s.statusline(true, &reading("b", Some((5, other_at)), None));
        assert!(line.contains(CONFLICT), "{line:?}");
        assert_eq!(s.quota_file().unwrap(), before);
        s.age(11 * 60);
        let before = s.quota_file().unwrap();
        s.statusline(true, &reading("b", Some((5, other_at)), None));
        assert_eq!(s.quota_file().unwrap(), before, "a re-send is no newer");
        assert_eq!(s.view("b")["skip_reason"], "reading_conflict");
    }
}

#[test]
fn a_reading_idle_past_six_hours_is_still_no_newer() {
    let s = Sandbox::new();
    let (at, other_at) = (soon(2 * 86400), soon(5 * 86400));
    s.statusline(true, &reading("a", None, Some((40, at))));
    s.statusline(true, &reading("b", None, Some((5, other_at))));
    assert_eq!(s.view("b")["skip_reason"], "reading_conflict");
    s.age(7 * 3600);
    // another session's write prunes the session records
    s.statusline(true, &reading("a", None, Some((41, at))));
    s.age(11 * 60);
    let before = s.quota_file().unwrap();
    s.statusline(true, &reading("b", None, Some((5, other_at))));
    assert_eq!(s.quota_file().unwrap(), before, "a re-send is no newer");
    assert_eq!(s.view("b")["skip_reason"], "reading_conflict");
}

#[test]
fn a_new_response_after_ten_minutes_corrects_the_book_either_way() {
    let s = Sandbox::new();
    s.statusline(true, &reading("a", Some((40, soon(4 * 3600))), None));
    let at = soon(3600);
    s.statusline(true, &reading("b", Some((5, at)), None));
    assert_eq!(s.view("b")["skip_reason"], "reading_conflict");
    s.age(11 * 60);
    s.statusline(true, &reading("b", Some((6, at)), None));
    assert!(s.view("b")["skip_reason"].is_null());
    assert_eq!(five_of(&s.quota_file().unwrap()), (0.06, at));
}

#[test]
fn an_unregistered_lane_writes_no_account_file() {
    for alias in [Some(ALIAS), None] {
        let s = Sandbox::new();
        s.unregister();
        s.put_book(ALIAS, &book(ALIAS, (20, soon(3600)), None));
        let before = s.quota_files();
        let line = s.run_alias(
            &["statusline"],
            true,
            alias,
            &reading("u", Some((55, soon(3600))), Some((7, soon(86400)))).to_string(),
        );
        assert!(line.contains(UNVERIFIED_ACCOUNT), "{alias:?} {line:?}");
        assert!(line.contains("55%"), "{line:?}");
        assert_eq!(s.quota_files(), before, "{alias:?}");
        let q = s.view("u");
        assert_eq!(q["skip_reason"], "account_unverified");
        assert_eq!(q["account"], "unknown");
        assert_eq!(q["own"]["five_hour"]["pct"], 0.55);
        assert_eq!(s.pinned("u"), alias.unwrap_or("unattributed"));
    }
}

#[test]
fn an_env_alias_the_table_gives_to_no_row_of_the_registered_pool_is_unverified() {
    let s = Sandbox::new();
    // pool-a is listed, but under another account than the env's
    let line = s.run_alias(
        &["statusline"],
        true,
        Some("acct-33333333"),
        &reading("t", Some((5, soon(3600))), None).to_string(),
    );
    assert!(line.contains(UNVERIFIED_ACCOUNT), "{line:?}");
    assert!(s.quota_files().is_empty());
}

#[test]
fn a_registered_env_alias_is_verified() {
    let s = Sandbox::new();
    s.run_alias(
        &["statusline"],
        true,
        Some(ALIAS),
        &reading("t", Some((5, soon(3600))), None).to_string(),
    );
    assert_eq!(s.view("t")["account"], ALIAS);
    assert!(s.quota_file().is_some());
}

#[test]
fn a_login_without_an_org_id_is_refused_by_name() {
    let s = Sandbox::new();
    // a seat named by AUTOPILOT_ACCOUNT with no login file has no org id
    let alias = "named-seat";
    let run = |pct: u32, at: i64| {
        let input = reading("me", Some((pct, at)), None).to_string();
        s.run_env(&["statusline"], &[("AUTOPILOT_ACCOUNT", alias)], &input)
    };
    let at = soon(3600);
    s.put_book(alias, &book(alias, (5, at), Some("org-known")));
    let line = run(9, at);
    assert!(line.contains("缺組織碼"), "{line:?}");
    assert!(line.contains("9%"), "{line:?}");
    assert_eq!(s.view("me")["skip_reason"], "merge_refused_no_org_id");
    assert_eq!(s.quota_files()[0].1["five_hour"]["pct"], 0.05);
}

#[test]
fn an_unknown_or_switched_login_says_the_login_needs_checking() {
    let s = Sandbox::new();
    s.login_as("t@example.invalid", "org-uuid-1");
    let input = reading("me", Some((5, soon(3600))), None);
    let line = s.statusline(false, &input);
    assert_eq!(s.view("me")["skip_reason"], "session_unverified");
    assert!(line.contains("登入待核對"), "{line:?}");

    let s = Sandbox::new();
    let at = soon(3600);
    s.bound_login("me", (5, at));
    s.login_as("other@example.invalid", "org-uuid-2");
    let line = s.statusline(false, &reading("me", Some((5, at)), None));
    assert_eq!(s.view("me")["skip_reason"], "session_carry_other_alias");
    assert!(line.contains("登入待核對"), "{line:?}");
}

#[test]
fn with_no_live_window_the_row_says_why() {
    let s = Sandbox::new();
    s.unregister();
    let line = s.statusline(true, &reading("old", Some((5, soon(-60))), None));
    assert!(line.contains("讀數已過期"), "{line:?}");
    let line = s.statusline(true, &json!({"session_id": "none"}));
    assert!(line.contains("未收到讀數"), "{line:?}");
    assert!(line.contains(UNVERIFIED_ACCOUNT), "{line:?}");
}

#[test]
fn a_login_seat_does_not_take_the_registration() {
    let s = Sandbox::new();
    s.launch_pool("pool-b");
    s.statusline(false, &reading("login", Some((4, soon(3600))), None));
    assert!(s.quota_file().is_none());
    assert_eq!(s.view("login")["skip_reason"], "no_login");
    assert_eq!(s.pinned("login"), "");
}

#[test]
fn session_start_pins_what_the_statusline_would() {
    let s = Sandbox::new();
    s.run(
        &["memory", "context", "--hook"],
        true,
        r#"{"session_id":"hook-ok"}"#,
    );
    assert_eq!(s.pinned("hook-ok"), ALIAS);
    s.launch_pool("pool-b");
    s.run(
        &["memory", "context", "--hook"],
        true,
        r#"{"session_id":"hook-bad"}"#,
    );
    assert_eq!(s.pinned("hook-bad"), "unattributed");
}

#[test]
fn a_reading_is_dated_by_the_response_that_brought_it() {
    let s = Sandbox::new();
    s.launch_pool("pool-b");
    let (five, seven) = (soon(3600), soon(3 * 86_400));
    // `pct` and the process's cumulative API time
    let run = |pct: u32, api: i64| {
        let mut v = reading("t", Some((pct, five)), Some((7, seven)));
        v["cost"] = json!({"total_api_duration_ms": api});
        s.statusline(true, &v);
        s.view("t")["own"]["read_at_ms"].clone()
    };
    assert!(run(4, 10).is_null(), "a first reading has an unknown age");
    assert!(run(4, 10).is_null(), "re-sent: still unknown");
    let first = run(5, 20);
    assert!(first.is_i64(), "{first}");
    assert_eq!(run(5, 20), first, "re-sent: keeps its time");
    assert_eq!(s.view("t")["account"], "unknown");
    // a fraction that does not survive the JSON round trip bit for bit is still the same number
    let mut v = reading("frac", None, Some((0, seven)));
    v["rate_limits"]["seven_day"]["used_percentage"] = json!(10.0);
    s.statusline(true, &v);
    v["rate_limits"]["seven_day"]["used_percentage"] = json!(19.9);
    s.statusline(true, &v);
    let at = s.view("frac")["own"]["read_at_ms"].clone();
    assert!(at.is_i64(), "{at}");
    s.statusline(true, &v);
    assert_eq!(s.view("frac")["own"]["read_at_ms"], at);
    // the registration is corrected: a re-sent reading does not turn new
    s.launch_pool("pool-a");
    assert_eq!(run(5, 20), first);
    assert_eq!(run(5, 20), first);
    assert_eq!(s.view("t")["account"], ALIAS);
    assert!(
        run(5, 30).as_i64() > first.as_i64(),
        "a new response with the same numbers is a fresh reading"
    );
}
