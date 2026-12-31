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
        if token {
            // presence only is read; this is not a credential
            c.env("CLAUDE_CODE_OAUTH_TOKEN", "fake-for-test");
        }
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
    assert!(line.contains(UNCONFIRMED), "{line:?}");
    assert_eq!(s.quota_file().unwrap(), before);
    assert_eq!(s.view("other")["skip_reason"], "pool_unconfirmed");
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
fn a_book_with_a_known_org_still_refuses_the_lane_reading() {
    let s = Sandbox::new();
    let at = soon(3600);
    s.statusline(true, &reading("seed", Some((40, at)), None));
    let mut book = s.quota_file().unwrap();
    book["org_id"] = json!("org-known");
    book["root"] = json!("0a1b2c3d");
    s.put(
        &format!("live/codeforge/usage/quota/{ALIAS}.json"),
        &book.to_string(),
    );
    s.statusline(true, &reading("lane", Some((50, at)), None));
    assert_eq!(s.quota_file().unwrap(), book);
    let q = s.view("lane");
    assert_eq!(q["skip_reason"], "merge_refused_no_org_id");
    assert_eq!(q["account"], "unknown");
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
