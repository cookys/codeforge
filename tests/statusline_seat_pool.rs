//! Fleet seat pool (fleet 01MB2TY1C052K6WVZ96CBFNZM6, 01MB5RJ22Q37Y3V624EHE4ZAMQ): a token lane
//! never writes an account quota file, only its own session view; a login seat writes its own
//! account's file and never another identity's. The compiled binary against a fake registration
//! in a sandboxed HOME / data dir / live dir.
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
const TABLE_ENV: &str = "CODEFORGE_POOL_ALIAS_FILE";
/// An environment value that stands for "not set at all".
const UNSET: &str = "\0unset";
/// Where the table is read from when [`TABLE_ENV`] is unset or empty.
const DEFAULT_TABLE: &str = "home/.config/hangar/seat-pool-alias.tsv";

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
        for (k, v) in env {
            match *v {
                UNSET => c.env_remove(k),
                v => c.env(k, v),
            };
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

    fn register(&self, pool: &str, quota_alias: Option<&str>) {
        let mut v = json!({"pool": pool, "kind": "token", "decl": "ok", "written_at_ms": 2});
        if let Some(a) = quota_alias {
            v["quota_alias"] = json!(a);
        }
        self.put("home/.local/state/fleet/seat-pool/s1.json", &v.to_string());
    }

    /// The quota directory, byte for byte.
    fn quota_bytes(&self) -> Vec<(String, Vec<u8>)> {
        let dir = self.path("live/codeforge/usage/quota");
        let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| {
                (
                    e.file_name().to_string_lossy().into_owned(),
                    std::fs::read(e.path()).unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    }

    /// One token-lane statusline run with the given extra environment.
    fn lane(&self, env: &[(&str, &str)], stdin: &Value) -> String {
        let mut all = vec![("CLAUDE_CODE_OAUTH_TOKEN", "fake-for-test")];
        all.extend_from_slice(env);
        let line = self.run_env(&["statusline"], &all, &stdin.to_string());
        assert_eq!(line.lines().count(), 1, "{line:?}");
        line
    }

    /// A login seat whose every session has evidence of being this login's: the login is
    /// observed first, then a transcript is created after it. Returns the login's alias.
    fn seat_login(&self) -> String {
        self.login_as("t@example.invalid", "org-uuid-1");
        self.statusline(false, &json!({"session_id": "observe"}));
        // Date the login back to the epoch: under Claude Code the gate takes the start time of
        // the ancestor `claude` process, which is older than a login made just now.
        for e in std::fs::read_dir(self.path("live/codeforge/usage"))
            .unwrap()
            .flatten()
        {
            if e.file_name().to_string_lossy().starts_with("logins-") {
                let mut v: Value =
                    serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
                for entry in v["entries"].as_array_mut().unwrap() {
                    entry["since_ms"] = json!(1);
                }
                std::fs::write(e.path(), v.to_string()).unwrap();
            }
        }
        self.put("transcript.jsonl", "");
        self.login_alias()
    }

    /// One login-seat statusline run (see [`Self::seat_login`]).
    fn login(&self, mut stdin: Value) -> String {
        stdin["transcript_path"] = json!(self.path("transcript.jsonl"));
        self.statusline(false, &stdin)
    }

    fn book_of(&self, alias: &str) -> Value {
        let p = self.path(&format!("live/codeforge/usage/quota/{alias}.json"));
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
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

/// The account the seat used before: the table has no row for it (as on the incident host).
const OLD: &str = "acct-99999999";
const NEW_POOL: &str = "pool-new";

/// The incident of 2026-12-31: the seat's token moved to another account, the environment
/// still names the old one, whose book reads 100 %. Returns the book directory before the run.
fn switched_seat(s: &Sandbox, pool: &str) -> Vec<(String, Vec<u8>)> {
    s.register(pool, None);
    s.put_book(OLD, &book(OLD, (100, soon(3600)), None));
    s.quota_bytes()
}

fn run_switched(s: &Sandbox, table: Option<&str>) -> String {
    let mut env = vec![("CODEFORGE_ACCOUNT_ALIAS", OLD)];
    let missing = s.path("no-such-table").to_string_lossy().into_owned();
    if table.is_none() {
        env.push(("CODEFORGE_POOL_ALIAS_FILE", missing.as_str()));
    }
    s.lane(&env, &reading("sw", Some((18, soon(3600))), None))
}

/// Every field of the interface is written on every run: a missing value is `null`.
fn assert_all_fields(q: &Value) {
    for k in [
        "lane",
        "seat",
        "registered_pool",
        "pool_check",
        "account",
        "skip_reason",
        "own",
    ] {
        assert!(q.get(k).is_some(), "{k} is absent: {q}");
    }
    for k in ["five_hour", "seven_day", "read_at_ms", "api_ms"] {
        assert!(q["own"].get(k).is_some(), "own.{k} is absent: {q}");
    }
}

fn assert_checked(s: &Sandbox, sid: &str, check: &str, pool: &str) {
    let q = s.view(sid);
    assert_all_fields(&q);
    assert_eq!(q["lane"], "token", "{q}");
    assert_eq!(q["seat"], "s1", "{q}");
    assert_eq!(q["registered_pool"], pool, "{q}");
    assert_eq!(q["pool_check"], check, "{q}");
    assert_eq!(q["account"], "unknown", "{q}");
    let skip = if check == "mismatch" {
        "pool_unconfirmed"
    } else {
        "account_unverified"
    };
    assert_eq!(q["skip_reason"], skip, "{q}");
}

#[test]
fn a_switched_seat_with_a_stale_launch_record_leaves_the_old_book_with_a_table() {
    let s = Sandbox::new();
    s.launch_pool("pool-a");
    let before = switched_seat(&s, "pool-b");
    let line = run_switched(&s, Some("table"));
    assert_eq!(s.quota_bytes(), before);
    assert!(
        line.contains(UNCONFIRMED) && line.contains("18%"),
        "{line:?}"
    );
    assert_checked(&s, "sw", "mismatch", "pool-b");
}

#[test]
fn a_switched_seat_with_a_stale_launch_record_leaves_the_old_book_without_a_table() {
    let s = Sandbox::new();
    s.launch_pool("pool-a");
    let before = switched_seat(&s, "pool-b");
    let line = run_switched(&s, None);
    assert_eq!(s.quota_bytes(), before);
    assert!(line.contains("18%"), "{line:?}");
    assert_checked(&s, "sw", "mismatch", "pool-b");
}

#[test]
fn a_registered_pool_the_table_does_not_list_leaves_the_old_book() {
    let s = Sandbox::new();
    let before = switched_seat(&s, NEW_POOL);
    let line = run_switched(&s, Some("table"));
    assert_eq!(s.quota_bytes(), before);
    assert!(
        line.contains(UNVERIFIED_ACCOUNT) && line.contains("18%"),
        "{line:?}"
    );
    assert_checked(&s, "sw", "pool_not_in_table", NEW_POOL);
}

#[test]
fn an_unreadable_table_leaves_the_old_book() {
    let s = Sandbox::new();
    let before = switched_seat(&s, NEW_POOL);
    let line = run_switched(&s, None);
    assert_eq!(s.quota_bytes(), before);
    assert!(
        line.contains(UNVERIFIED_ACCOUNT) && line.contains("18%"),
        "{line:?}"
    );
    assert_checked(&s, "sw", "no_table", NEW_POOL);
}

#[test]
fn an_ok_lane_writes_no_account_file_and_records_itself() {
    let s = Sandbox::new();
    let (f, d) = (soon(3600), soon(3 * 86400));
    let line = s.statusline(true, &reading("ok", Some((4, f)), Some((7, d))));
    assert!(s.quota_bytes().is_empty());
    assert!(line.contains("pool-a") && line.contains("4%"), "{line:?}");
    assert!(!line.contains(UNVERIFIED_ACCOUNT), "{line:?}");
    assert_checked(&s, "ok", "ok", "pool-a");
    let q = s.view("ok");
    assert_eq!(q["own"]["five_hour"], json!({"pct": 0.04, "resets_at": f}));
    assert_eq!(q["own"]["seven_day"], json!({"pct": 0.07, "resets_at": d}));
    assert!(q["own"]["read_at_ms"].is_null(), "first run: unknown");
    assert_eq!(s.pinned("ok"), ALIAS);
    s.statusline(true, &reading("ok", Some((5, f)), Some((7, d))));
    assert!(s.view("ok")["own"]["read_at_ms"].is_i64());
    assert!(s.quota_bytes().is_empty());
    // a token seat leaves the login timeline and the session gate alone
    for e in std::fs::read_dir(s.path("live/codeforge/usage"))
        .unwrap()
        .flatten()
    {
        let name = e.file_name().to_string_lossy().into_owned();
        assert!(
            !name.starts_with("logins-") && !name.starts_with("sessions-"),
            "{name}"
        );
    }
}

#[test]
fn a_pool_with_two_aliases_and_no_env_alias_is_ok() {
    let s = Sandbox::new();
    s.put(
        "pools.tsv",
        &format!("pool-a\t/never-opened\t{ALIAS}\npool-a\t/never-opened\tacct-33333333\n"),
    );
    s.put_book(ALIAS, &book(ALIAS, (90, soon(3600)), None));
    let before = s.quota_bytes();
    let line = s.statusline(true, &reading("two", Some((4, soon(3600))), None));
    assert_eq!(s.quota_bytes(), before);
    assert!(line.contains("pool-a") && line.contains("4%"), "{line:?}");
    assert_checked(&s, "two", "ok", "pool-a");
    // attribution is unchanged: no single alias, no alias pinned
    assert_eq!(s.pinned("two"), "unattributed");
    // either of the two, as env alias or quota_alias, is the pool's own
    s.lane(
        &[("CODEFORGE_ACCOUNT_ALIAS", "acct-33333333")],
        &reading("env", Some((4, soon(3600))), None),
    );
    assert_checked(&s, "env", "ok", "pool-a");
    s.register("pool-a", Some("acct-33333333"));
    s.statusline(true, &reading("qa", Some((4, soon(3600))), None));
    assert_checked(&s, "qa", "ok", "pool-a");
    s.register("pool-a", Some("acct-22222222"));
    s.statusline(true, &reading("qa-bad", Some((4, soon(3600))), None));
    assert_checked(&s, "qa-bad", "mismatch", "pool-a");
    assert_eq!(s.quota_bytes(), before);
}

#[test]
fn every_pool_check_records_the_reading_and_its_time() {
    for check in [
        "ok",
        "unregistered",
        "no_table",
        "pool_not_in_table",
        "mismatch",
    ] {
        let s = Sandbox::new();
        let missing = s.path("no-such-table").to_string_lossy().into_owned();
        let mut env: Vec<(&str, &str)> = Vec::new();
        match check {
            "unregistered" => {
                s.unregister();
                // a launch record alone is not a registration
                s.launch_pool("pool-a");
            }
            "no_table" => env.push(("CODEFORGE_POOL_ALIAS_FILE", missing.as_str())),
            "pool_not_in_table" => s.register(NEW_POOL, None),
            "mismatch" => s.launch_pool("pool-b"),
            _ => {}
        }
        let at = soon(3600);
        for (pct, api) in [(4, 10), (5, 20)] {
            let mut v = reading("t", Some((pct, at)), None);
            v["cost"] = json!({"total_api_duration_ms": api});
            s.lane(&env, &v);
        }
        let q = s.view("t");
        assert_eq!(q["pool_check"], check, "{q}");
        assert_eq!(q["own"]["five_hour"]["pct"], 0.05, "{check}");
        assert!(q["own"]["read_at_ms"].is_i64(), "{check}: {q}");
        if check == "unregistered" {
            assert!(q["registered_pool"].is_null(), "{q}");
        }
        assert!(s.quota_bytes().is_empty(), "{check}");
    }
}

#[test]
fn a_login_seat_records_its_lane_and_no_pool_check() {
    let s = Sandbox::new();
    s.seat_login();
    s.login(reading("me", Some((4, soon(3600))), None));
    let q = s.view("me");
    assert_eq!(q["lane"], "login", "{q}");
    assert_eq!(q["seat"], "s1", "{q}");
    assert!(q.get("registered_pool").is_some_and(Value::is_null), "{q}");
    assert!(q.get("pool_check").is_some_and(Value::is_null), "{q}");
    s.run_env(
        &["statusline"],
        &[("FLEET_SEAT", "")],
        &reading("noseat", None, None).to_string(),
    );
    assert!(s.view("noseat").get("seat").is_some_and(Value::is_null));
}

#[test]
fn an_ok_lane_row_hides_every_alias_of_its_own_pool() {
    let s = Sandbox::new();
    s.put(
        "pools.tsv",
        &format!("pool-a\t/never-opened\t{ALIAS}\npool-a\t/never-opened\tacct-33333333\n"),
    );
    for (alias, org) in [
        (ALIAS, "Alpha"),
        ("acct-33333333", "Bravo"),
        ("acct-44444444", "Delta"),
    ] {
        let mut b = book(alias, (10, soon(3600)), Some("org"));
        b["org"] = json!(org);
        b["seven_day"] = b["five_hour"].clone();
        b["seven_day"]["pct"] = json!(0.97);
        b["seven_day"]["resets_at"] = json!(soon(86400));
        s.put_book(alias, &b);
    }
    let line = s.statusline(true, &reading("me", Some((4, soon(3600))), None));
    assert!(line.contains("delta"), "another pool stays: {line:?}");
    assert!(
        !line.contains("alpha") && !line.contains("bravo"),
        "{line:?}"
    );
}

#[test]
fn a_token_lane_leaves_a_known_org_book_and_an_aged_book_untouched() {
    let s = Sandbox::new();
    let mut planted = book(ALIAS, (90, soon(3600)), Some("org-known"));
    planted["root"] = json!("0a1b2c3d");
    s.put_book(ALIAS, &planted);
    s.age(3600);
    let before = s.quota_bytes();
    // an early reset, and then a higher figure in the same window
    let line = s.statusline(true, &reading("new", Some((2, soon(4 * 3600))), None));
    assert!(line.contains("2%") && !line.contains(CONFLICT), "{line:?}");
    s.statusline(true, &reading("same", Some((95, soon(3600))), None));
    assert_eq!(s.quota_bytes(), before);
}

#[test]
fn a_lane_row_draws_its_own_figure_not_a_higher_file() {
    let s = Sandbox::new();
    let at = soon(3600);
    s.put_book(ALIAS, &book(ALIAS, (80, at), None));
    let before = s.quota_bytes();
    let line = s.statusline(true, &reading("low", Some((10, at)), None));
    assert_eq!(s.quota_bytes(), before);
    assert!(line.contains("10%") && !line.contains("80%"), "{line:?}");
    assert_eq!(s.view("low")["own"]["five_hour"]["pct"], 0.1);
}

#[test]
fn a_login_never_overwrites_a_book_of_another_org() {
    // a newer reading whose reset jumped forward, then a higher figure in the same window
    for (pct, later) in [(2, 4 * 3600), (95, 3600)] {
        let s = Sandbox::new();
        let alias = s.seat_login();
        let at = soon(3600);
        s.put_book(&alias, &book(&alias, (90, at), None));
        // the session is bound while the book carries no identity
        s.login(reading("me", Some((90, at)), None));
        let mut planted = book(&alias, (90, at), Some("org-other"));
        planted["root"] = json!("0a1b2c3d");
        s.put_book(&alias, &planted);
        s.age(3600);
        let before = s.quota_bytes();
        let line = s.login(reading("me", Some((pct, soon(later))), None));
        assert_eq!(s.quota_bytes(), before, "{pct}");
        assert!(line.contains(&format!("{pct}%")), "{line:?}");
        assert!(line.contains(CONFLICT), "{line:?}");
        assert_eq!(s.view("me")["skip_reason"], "reading_conflict");
    }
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
    assert_eq!(q["pool_check"], "mismatch");
    assert_eq!(s.pinned("bad"), "unattributed");
}

#[test]
fn a_running_window_dated_apart_from_the_file_is_a_conflict() {
    let s = Sandbox::new();
    let alias = s.seat_login();
    s.login(reading("first", Some((40, soon(3600))), None));
    let before = s.book_of(&alias);
    let line = s.login(reading("other", Some((5, soon(3 * 3600))), None));
    assert!(line.contains(CONFLICT), "{line:?}");
    assert_eq!(s.book_of(&alias), before);
    assert_eq!(s.view("other")["skip_reason"], "reading_conflict");
}

#[test]
fn the_book_keeps_the_higher_figure_of_one_window() {
    let s = Sandbox::new();
    let alias = s.seat_login();
    let at = soon(3600);
    s.login(reading("high", Some((80, at)), None));
    s.login(reading("low", Some((10, at)), None));
    assert_eq!(five_of(&s.book_of(&alias)), (0.8, at));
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
    assert_eq!(q["skip_reason"], "no_rate_limits");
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
    assert!(after["org_id"].is_string(), "{after}");
}

#[test]
fn a_session_that_saw_the_reset_itself_replaces_at_once() {
    let s = Sandbox::new();
    let alias = s.seat_login();
    let (old_at, new_at) = (soon(3600), soon(4 * 3600));
    // twice: the first sighting's age is unknown, the second reading is a new response
    s.login(reading("me", Some((80, old_at)), None));
    s.login(reading("me", Some((90, old_at)), None));
    s.age(2);
    s.login(reading("me", Some((2, new_at)), None));
    let q = s.view("me");
    assert!(q["skip_reason"].is_null(), "{q}");
    assert_eq!(five_of(&s.book_of(&alias)), (0.02, new_at));
}

#[test]
fn a_window_past_its_reset_gives_way() {
    let s = Sandbox::new();
    let alias = s.seat_login();
    s.put_book(&alias, &book(&alias, (90, soon(-60)), None));
    let at = soon(4 * 3600);
    s.login(reading("next", Some((3, at)), None));
    assert_eq!(five_of(&s.book_of(&alias)), (0.03, at));
}

#[test]
fn an_idle_session_resending_the_old_window_changes_nothing() {
    let s = Sandbox::new();
    let alias = s.seat_login();
    let (old_at, new_at) = (soon(3600), soon(4 * 3600));
    s.login(reading("idle", Some((80, old_at)), None));
    s.login(reading("idle", Some((90, old_at)), None));
    s.age(3600);
    s.login(reading("busy", Some((2, new_at)), None));
    let after = s.book_of(&alias);
    assert_eq!(five_of(&after), (0.02, new_at), "setup");
    let line = s.login(reading("idle", Some((90, old_at)), None));
    assert!(!line.contains(CONFLICT), "older, not a conflict: {line:?}");
    assert!(s.view("idle")["skip_reason"].is_null());
    assert_eq!(five_of(&s.book_of(&alias)), (0.02, new_at));
}

#[test]
fn an_ended_reading_window_leaves_the_book_alone() {
    let s = Sandbox::new();
    let alias = s.seat_login();
    let at = soon(3600);
    s.put_book(&alias, &book(&alias, (20, at), None));
    let line = s.login(reading("late", Some((99, soon(-60))), None));
    assert!(!line.contains(CONFLICT), "{line:?}");
    assert!(
        line.contains("讀數已過期") || line.contains("20%"),
        "{line:?}"
    );
    assert_eq!(five_of(&s.book_of(&alias)), (0.2, at));
}

#[test]
fn an_unknown_age_reading_with_an_earlier_reset_is_refused_however_old_the_book() {
    let s = Sandbox::new();
    let alias = s.seat_login();
    let at = soon(4 * 3600);
    s.put_book(&alias, &book(&alias, (20, at), None));
    s.age(3600);
    let before = s.book_of(&alias);
    // one instant for both runs: a reset time that moved is a new reading, not the same one again
    let reset = soon(3600);
    for _ in 0..2 {
        let line = s.login(reading("who", Some((70, reset)), None));
        assert!(line.contains(CONFLICT), "{line:?}");
        assert!(line.contains("70%"), "{line:?}");
    }
    assert_eq!(s.book_of(&alias), before);
    assert_eq!(s.view("who")["skip_reason"], "reading_conflict");
}

#[test]
fn two_sessions_disagreeing_within_ten_minutes_never_overwrite_by_resending() {
    for other_at in [soon(1800), soon(4 * 3600)] {
        let s = Sandbox::new();
        let alias = s.seat_login();
        s.login(reading("a", Some((40, soon(3600))), None));
        let before = s.book_of(&alias);
        let line = s.login(reading("b", Some((5, other_at)), None));
        assert!(line.contains(CONFLICT), "{line:?}");
        assert_eq!(s.book_of(&alias), before);
        s.age(11 * 60);
        let before = s.book_of(&alias);
        s.login(reading("b", Some((5, other_at)), None));
        assert_eq!(s.book_of(&alias), before, "a re-send is no newer");
        assert_eq!(s.view("b")["skip_reason"], "reading_conflict");
    }
}

#[test]
fn a_reading_idle_past_six_hours_is_still_no_newer() {
    let s = Sandbox::new();
    let alias = s.seat_login();
    let (at, other_at) = (soon(2 * 86400), soon(5 * 86400));
    s.login(reading("a", None, Some((40, at))));
    s.login(reading("b", None, Some((5, other_at))));
    assert_eq!(s.view("b")["skip_reason"], "reading_conflict");
    s.age(7 * 3600);
    // another session's write prunes the session records
    s.login(reading("a", None, Some((41, at))));
    s.age(11 * 60);
    let before = s.book_of(&alias);
    s.login(reading("b", None, Some((5, other_at))));
    assert_eq!(s.book_of(&alias), before, "a re-send is no newer");
    assert_eq!(s.view("b")["skip_reason"], "reading_conflict");
}

#[test]
fn a_new_response_after_ten_minutes_corrects_the_book_either_way() {
    let s = Sandbox::new();
    let alias = s.seat_login();
    s.login(reading("a", Some((40, soon(4 * 3600))), None));
    let at = soon(3600);
    s.login(reading("b", Some((5, at)), None));
    assert_eq!(s.view("b")["skip_reason"], "reading_conflict");
    s.age(11 * 60);
    s.login(reading("b", Some((6, at)), None));
    assert!(s.view("b")["skip_reason"].is_null());
    assert_eq!(five_of(&s.book_of(&alias)), (0.06, at));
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
        assert_eq!(q["pool_check"], "unregistered");
        assert_eq!(q["own"]["five_hour"]["pct"], 0.55);
        assert_eq!(s.pinned("u"), alias.unwrap_or("unattributed"));
    }
}

#[test]
fn an_env_alias_the_table_gives_to_no_row_of_the_registered_pool_is_a_mismatch() {
    let s = Sandbox::new();
    // pool-a is listed, but under another account than the env's
    let line = s.run_alias(
        &["statusline"],
        true,
        Some("acct-33333333"),
        &reading("t", Some((5, soon(3600))), None).to_string(),
    );
    assert!(line.contains(UNCONFIRMED), "{line:?}");
    assert!(s.quota_files().is_empty());
    assert_checked(&s, "t", "mismatch", "pool-a");
}

#[test]
fn a_registered_env_alias_is_ok_and_still_writes_no_account_file() {
    let s = Sandbox::new();
    let line = s.run_alias(
        &["statusline"],
        true,
        Some(ALIAS),
        &reading("t", Some((5, soon(3600))), None).to_string(),
    );
    assert!(line.contains("pool-a"), "{line:?}");
    assert!(s.quota_file().is_none());
    assert_checked(&s, "t", "ok", "pool-a");
    assert_eq!(s.pinned("t"), ALIAS);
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
    assert_eq!(s.view("t")["pool_check"], "ok");
    assert!(
        run(5, 30).as_i64() > first.as_i64(),
        "a new response with the same numbers is a fresh reading"
    );
}

#[test]
fn a_missing_value_is_written_as_null() {
    let s = Sandbox::new();
    s.unregister();
    s.lane(&[("FLEET_SEAT", UNSET)], &json!({"session_id": "bare"}));
    let q = s.view("bare");
    assert_all_fields(&q);
    assert_eq!(q["lane"], "token", "{q}");
    assert_eq!(q["pool_check"], "unregistered", "{q}");
    for v in [
        &q["seat"],
        &q["registered_pool"],
        &q["own"]["five_hour"],
        &q["own"]["seven_day"],
        &q["own"]["read_at_ms"],
        &q["own"]["api_ms"],
    ] {
        assert!(v.is_null(), "{q}");
    }
    s.run_env(
        &["statusline"],
        &[("FLEET_SEAT", UNSET)],
        &json!({"session_id": "login-bare"}).to_string(),
    );
    let q = s.view("login-bare");
    assert_all_fields(&q);
    assert_eq!(q["lane"], "login", "{q}");
    for k in ["seat", "registered_pool", "pool_check"] {
        assert!(q[k].is_null(), "{k}: {q}");
    }
}

#[test]
fn the_default_table_is_read_when_the_env_names_none() {
    for env in [UNSET, ""] {
        let s = Sandbox::new();
        s.put(DEFAULT_TABLE, &format!("pool-a\t/never-opened\t{ALIAS}\n"));
        let line = s.lane(
            &[(TABLE_ENV, env)],
            &reading("d", Some((4, soon(3600))), None),
        );
        assert!(line.contains("pool-a"), "{env:?} {line:?}");
        assert_checked(&s, "d", "ok", "pool-a");
        assert!(s.quota_bytes().is_empty());
        s.run_env(
            &["memory", "context", "--hook"],
            &[
                ("CLAUDE_CODE_OAUTH_TOKEN", "fake-for-test"),
                (TABLE_ENV, env),
            ],
            r#"{"session_id":"hook"}"#,
        );
        assert_eq!(s.pinned("hook"), ALIAS, "{env:?}");
        assert_eq!(s.pinned("d"), ALIAS, "{env:?}");
    }
}

#[test]
fn a_named_table_that_cannot_be_read_does_not_fall_back_to_the_default() {
    let s = Sandbox::new();
    s.put(DEFAULT_TABLE, &format!("pool-a\t/never-opened\t{ALIAS}\n"));
    let missing = s.path("no-such-table").to_string_lossy().into_owned();
    s.lane(
        &[(TABLE_ENV, &missing)],
        &reading("n", Some((4, soon(3600))), None),
    );
    assert_checked(&s, "n", "no_table", "pool-a");
    assert_eq!(s.pinned("n"), "unattributed");
}

#[test]
fn with_no_table_at_either_place_the_check_says_no_table() {
    let s = Sandbox::new();
    s.lane(
        &[(TABLE_ENV, UNSET)],
        &reading("n", Some((4, soon(3600))), None),
    );
    assert_checked(&s, "n", "no_table", "pool-a");
    assert_eq!(s.pinned("n"), "unattributed");
}

#[test]
fn an_ok_lane_draws_no_ended_window() {
    let s = Sandbox::new();
    let line = s.statusline(true, &reading("old", Some((55, soon(-60))), None));
    assert!(line.contains("pool-a"), "{line:?}");
    assert!(
        line.contains("讀數已過期") && !line.contains("55%"),
        "{line:?}"
    );
}

/// A table with these alias rows (`old = canonical`) over one account row for `pool`.
fn renamed_table(s: &Sandbox, aliases: &[(&str, &str)], pool: &str) {
    let mut text = String::new();
    for (old, canonical) in aliases {
        text.push_str(&format!("{old}\t=\t{canonical}\n"));
    }
    text.push_str(&format!("{pool}\t/never-opened\t{ALIAS}\n"));
    s.put("pools.tsv", &text);
}

#[test]
fn an_old_pool_name_is_read_as_the_canonical_one() {
    // the old name on either side: the registration, or the launch record and the table
    for (registered, launched, table_pool) in [
        ("pool-a-old", "pool-a", "pool-a"),
        ("pool-a", "pool-a-old", "pool-a-old"),
    ] {
        let s = Sandbox::new();
        renamed_table(&s, &[("pool-a-old", "pool-a")], table_pool);
        s.register(registered, None);
        s.launch_pool(launched);
        let line = s.statusline(true, &reading("r", Some((4, soon(3600))), None));
        assert_checked(&s, "r", "ok", registered);
        assert!(
            line.contains("pool-a") && !line.contains("pool-a-old"),
            "{line:?}"
        );
        assert_eq!(s.pinned("r"), ALIAS);
        assert!(s.quota_bytes().is_empty());
    }
}

#[test]
fn without_an_alias_row_an_old_name_does_not_pass() {
    let s = Sandbox::new();
    renamed_table(&s, &[], "pool-a");
    s.register("pool-a-old", None);
    s.launch_pool("pool-a");
    s.statusline(true, &reading("r", Some((4, soon(3600))), None));
    assert_checked(&s, "r", "mismatch", "pool-a-old");
    assert_eq!(s.pinned("r"), "unattributed");
}

#[test]
fn an_old_name_with_two_canonical_names_is_a_mismatch() {
    for launched in [None, Some("pool-a")] {
        let s = Sandbox::new();
        renamed_table(
            &s,
            &[("pool-a-old", "pool-a"), ("pool-a-old", "pool-b")],
            "pool-a-old",
        );
        s.register("pool-a-old", None);
        if let Some(l) = launched {
            s.launch_pool(l);
        }
        s.statusline(true, &reading("r", Some((4, soon(3600))), None));
        assert_checked(&s, "r", "mismatch", "pool-a-old");
        assert_eq!(s.pinned("r"), "unattributed", "{launched:?}");
    }
}

#[test]
fn alias_rows_are_followed_once() {
    let s = Sandbox::new();
    renamed_table(
        &s,
        &[("pool-a-older", "pool-a-old"), ("pool-a-old", "pool-a")],
        "pool-a",
    );
    s.register("pool-a-older", None);
    s.launch_pool("pool-a");
    s.statusline(true, &reading("r", Some((4, soon(3600))), None));
    assert_checked(&s, "r", "mismatch", "pool-a-older");
}

#[test]
fn an_account_the_pool_does_not_list_never_passes() {
    // an alias row is no account row, however its third column reads
    let s = Sandbox::new();
    renamed_table(&s, &[("pool-a", "acct-33333333")], "pool-a");
    s.lane(
        &[("CODEFORGE_ACCOUNT_ALIAS", "acct-33333333")],
        &reading("env", Some((4, soon(3600))), None),
    );
    assert_ne!(s.view("env")["pool_check"], "ok");
    // a quota_alias the table lists nowhere
    let s = Sandbox::new();
    s.register("pool-a", Some("acct-33333333"));
    s.statusline(true, &reading("qa", Some((4, soon(3600))), None));
    assert_checked(&s, "qa", "mismatch", "pool-a");
}

#[test]
fn a_malformed_env_alias_is_a_mismatch_not_a_missing_one() {
    for raw in ["old@example.com", "../acct-22222222", "acct-XYZ", "--"] {
        let s = Sandbox::new();
        renamed_table(&s, &[], "pool-a");
        s.register("pool-a", None);
        s.lane(
            &[("CODEFORGE_ACCOUNT_ALIAS", raw)],
            &reading("r", Some((4, soon(3600))), None),
        );
        assert_checked(&s, "r", "mismatch", "pool-a");
    }
}

// A launcher that copies an empty table column hands over a lone "-": no account was claimed, so
// the other records decide, and still have to agree.
#[test]
fn a_dash_env_alias_claims_nothing_and_the_other_records_decide() {
    for raw in ["-", " - "] {
        for (launch, check) in [("pool-a", "ok"), ("pool-b", "mismatch")] {
            let s = Sandbox::new();
            renamed_table(&s, &[], "pool-a");
            s.register("pool-a", None);
            s.launch_pool(launch);
            let env = [("CODEFORGE_ACCOUNT_ALIAS", raw)];
            s.lane(&env, &reading("r", Some((4, soon(3600))), None));
            assert_checked(&s, "r", check, "pool-a");
            assert!(s.quota_bytes().is_empty());
        }
    }
    // no table: a dash does not pass in its place
    let s = Sandbox::new();
    s.register("pool-a", None);
    let missing = s.path("missing.tsv");
    let env = [
        ("CODEFORGE_ACCOUNT_ALIAS", "-"),
        ("CODEFORGE_POOL_ALIAS_FILE", missing.to_str().unwrap()),
    ];
    s.lane(&env, &reading("r", Some((4, soon(3600))), None));
    assert_checked(&s, "r", "no_table", "pool-a");
}

#[test]
fn an_account_listed_under_two_pools_never_passes() {
    for env in [&[("CODEFORGE_ACCOUNT_ALIAS", "acct-11111111")][..], &[]] {
        let s = Sandbox::new();
        s.put(
            "pools.tsv",
            "pool-a\t-\tacct-11111111\npool-b\t-\tacct-11111111\n",
        );
        s.register("pool-a", None);
        s.lane(env, &reading("r", Some((4, soon(3600))), None));
        assert_checked(&s, "r", "mismatch", "pool-a");
    }
}
