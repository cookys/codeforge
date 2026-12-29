//! Tests for the G36 collector (plan phase 2). Each guards a rule a negative control flips.

use super::*;
use crate::usage::{price::Tokens, quota::Snapshot, store};
use serde_json::json;
use std::io::Write;

/// 2026-11-03T12:00:00Z
const NOW: i64 = 1_793_707_200_000;
const TS: &str = "2026-11-03T10:00:00.000Z";

struct Env {
    _tmp: tempfile::TempDir,
    cfg: PathBuf,
    codex: PathBuf,
    data: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = tmp.path().join("cfg");
    let codex = tmp.path().join("codex");
    let data = tmp.path().join("data");
    std::fs::create_dir_all(cfg.join("projects")).unwrap();
    std::fs::create_dir_all(codex.join("sessions")).unwrap();
    Env {
        cfg,
        codex,
        data,
        _tmp: tmp,
    }
}

fn claude(rid: &str, input: u64, output: u64, extra: Value) -> String {
    let mut v = json!({
        "type": "assistant", "requestId": rid, "timestamp": TS, "cwd": "/srv/work/repo",
        "message": {"model": "claude-opus-5-5", "content": [{"type": "text", "text": "hello"}],
                    "usage": {"input_tokens": input, "output_tokens": output, "cache_read_input_tokens": 0,
                              "cache_creation_input_tokens": 0,
                              "cache_creation": {"ephemeral_5m_input_tokens": 0, "ephemeral_1h_input_tokens": 0}}}
    });
    merge(&mut v, extra);
    v.to_string() + "\n"
}

fn merge(a: &mut Value, b: Value) {
    if let (Value::Object(a), Value::Object(b)) = (a, b) {
        for (k, v) in b {
            match a.get_mut(&k) {
                Some(x) if x.is_object() && v.is_object() => merge(x, v),
                _ => {
                    a.insert(k, v);
                }
            }
        }
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn append(path: &Path, text: &str) {
    std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
}

fn run(e: &Env, snaps: &[Snapshot]) -> Connection {
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let rs = roots(std::slice::from_ref(&e.cfg), Some(&e.codex));
    collect(&mut conn, &rs, snaps, NOW).unwrap();
    conn
}

fn totals(conn: &Connection) -> (Tokens, u64) {
    let rows = rows_since(conn, "2000-01-01").unwrap();
    let mut t = Tokens::default();
    let mut req = 0;
    for r in rows {
        t.input += r.tokens.input;
        t.output += r.tokens.output;
        t.cache_write_5m += r.tokens.cache_write_5m;
        t.cache_write_1h += r.tokens.cache_write_1h;
        t.cache_read += r.tokens.cache_read;
        req += r.requests;
    }
    (t, req)
}

// Run the real CLI in an isolated test process: no shared HOME/config env mutation.
#[test]
fn collect_dirs_cli_child() {
    use clap::Parser;
    let Ok(args) = std::env::var("CODEFORGE_COLLECT_TEST_ARGS") else {
        return;
    };
    let args: Vec<String> = serde_json::from_str(&args).unwrap();
    let cli = crate::cli::Cli::try_parse_from(args).unwrap();
    crate::cli::run(cli).unwrap();
}

fn collect_cli(e: &Env, extra: &[&str], env_cfg: Option<&Path>) -> std::process::Output {
    let mut args = vec!["codeforge", "usage", "collect"];
    args.extend_from_slice(extra);
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "usage::collect::tests::collect_dirs_cli_child",
        "--nocapture",
    ])
    .env_clear()
    .env("HOME", e._tmp.path())
    .env("CODEFORGE_DIR", e._tmp.path().join("project"))
    .env("CODEFORGE_DATA_DIR", &e.data)
    .env("CODEX_HOME", &e.codex)
    .env("AUTOPILOT_LIVE_DIR", e._tmp.path().join("live"))
    .env(
        "CODEFORGE_ACCOUNTS_FILE",
        e._tmp.path().join("accounts.toml"),
    )
    .env(
        "CODEFORGE_COLLECT_TEST_ARGS",
        serde_json::to_string(&args).unwrap(),
    )
    .current_dir(e._tmp.path());
    if let Some(cfg) = env_cfg {
        cmd.env("CLAUDE_CONFIG_DIR", cfg);
    }
    cmd.output().unwrap()
}

// Run the real CLI in an isolated test process (the same seam as `collect_dirs_cli_child`).
// The markers bracket the CLI's own stdout: the test harness's progress lines share the
// process stdout, so without them the CLI's bytes would be mixed in.
#[test]
fn export_cli_child() {
    use clap::Parser;
    let Ok(args) = std::env::var("CODEFORGE_EXPORT_TEST_ARGS") else {
        return;
    };
    let args: Vec<String> = serde_json::from_str(&args).unwrap();
    println!("CF-EXPORT-STDOUT-BEGIN");
    let cli = crate::cli::Cli::try_parse_from(args).unwrap();
    crate::cli::run(cli).unwrap();
    println!("CF-EXPORT-STDOUT-END");
}

/// The live base the child resolves: the `AUTOPILOT_LIVE_DIR` override is only honored when
/// RAM-backed, so on a machine with `/dev/shm` the dir lives there; anywhere else the resolver
/// falls back to `<HOME>/.autopilot` (the child's HOME is the test temp dir).
fn child_live_dir(e: &Env) -> PathBuf {
    child_live_labeled(e, &format!(".codeforge-export-test-{}", std::process::id()))
}

fn child_live_labeled(e: &Env, label: &str) -> PathBuf {
    #[cfg(unix)]
    {
        let d = Path::new("/dev/shm").join(label);
        if std::fs::create_dir_all(&d).is_ok() {
            return d;
        }
    }
    e._tmp.path().join(".autopilot")
}

/// `usage export` in an isolated child: exit status, the bytes the CLI wrote to stdout
/// (between its markers), and the child's stderr.
fn export_cli(e: &Env, live: &Path) -> (std::process::ExitStatus, String, String) {
    export_cli_args(e, live, &["codeforge", "usage", "export"])
}

fn export_cli_args(
    e: &Env,
    live: &Path,
    args: &[&str],
) -> (std::process::ExitStatus, String, String) {
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "usage::collect::tests::export_cli_child",
        "--nocapture",
    ])
    .env_clear()
    .env("HOME", e._tmp.path())
    .env("CODEFORGE_DIR", e._tmp.path().join("project"))
    .env("CODEFORGE_DATA_DIR", &e.data)
    .env("CODEX_HOME", &e.codex)
    .env("AUTOPILOT_LIVE_DIR", live)
    .env(
        "CODEFORGE_ACCOUNTS_FILE",
        e._tmp.path().join("accounts.toml"),
    )
    .env(
        "CODEFORGE_EXPORT_TEST_ARGS",
        serde_json::to_string(&args).unwrap(),
    )
    .current_dir(e._tmp.path());
    let child = cmd.output().unwrap();
    let s = String::from_utf8_lossy(&child.stdout).into_owned();
    let begin = "CF-EXPORT-STDOUT-BEGIN\n";
    let end = "\nCF-EXPORT-STDOUT-END";
    let b = s.find(begin).expect("the begin marker");
    let e = s.rfind(end).expect("the end marker");
    (
        child.status,
        s[b + begin.len()..=e].to_string(),
        String::from_utf8_lossy(&child.stderr).into_owned(),
    )
}

// The `usage collect` seam for re-probe rounds (`--harness`/`--alias`): unlike
// `collect_dirs_cli_child`, a failed run is the expected outcome of a miss, so the child
// mirrors `main` — print the anyhow chain to stderr and exit 1.
#[test]
fn collect_probe_cli_child() {
    use clap::Parser;
    let Ok(args) = std::env::var("CODEFORGE_COLLECT_PROBE_TEST_ARGS") else {
        return;
    };
    let args: Vec<String> = serde_json::from_str(&args).unwrap();
    let cli = crate::cli::Cli::try_parse_from(args).unwrap();
    if let Err(e) = crate::cli::run(cli) {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}

/// `usage collect` (plus the probe args) in an isolated child: the exit status, the child's
/// stderr, and the path of the summary the child would write. No PATH in the child, so a
/// forced fetch always fails and falls back to the cache. Each test passes its own `live`
/// (a unique label), so parallel test children never share a summary dir.
fn collect_probe_cli(
    e: &Env,
    live: &Path,
    extra: &[&str],
    claude_cfg: Option<&Path>,
) -> (std::process::ExitStatus, String, PathBuf) {
    let mut args = vec!["codeforge", "usage", "collect"];
    args.extend_from_slice(extra);
    let summary_path = live.join("codeforge/usage/summary.json");
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "usage::collect::tests::collect_probe_cli_child",
        "--nocapture",
    ])
    .env_clear()
    .env("HOME", e._tmp.path())
    .env("CODEFORGE_DIR", e._tmp.path().join("project"))
    .env("CODEFORGE_DATA_DIR", &e.data)
    .env("CODEX_HOME", &e.codex)
    .env("AUTOPILOT_LIVE_DIR", live)
    // off by default; the probe round under test names grok
    .env("CODEFORGE_USAGE_GROK", "1")
    .env(
        "CODEFORGE_ACCOUNTS_FILE",
        e._tmp.path().join("accounts.toml"),
    )
    .env(
        "CODEFORGE_COLLECT_PROBE_TEST_ARGS",
        serde_json::to_string(&args).unwrap(),
    )
    .current_dir(e._tmp.path());
    if let Some(cfg) = claude_cfg {
        cmd.env("CLAUDE_CONFIG_DIR", cfg);
    }
    let out = cmd.output().unwrap();
    (
        out.status,
        String::from_utf8_lossy(&out.stderr).into_owned(),
        summary_path,
    )
}

/// A re-probe round (`--harness grok --alias …`) forces grok to fetch (no grok on the child's
/// PATH: the fetch fails and falls back to the fresh cache) and reads the other network
/// harnesses from their caches without spawning — the written summary still carries every
/// account.
#[test]
fn a_probe_round_keeps_the_other_accounts_in_the_summary() {
    let e = env();
    let live = child_live_labeled(
        &e,
        &format!(".codeforge-probe-keeps-{}", std::process::id()),
    );
    let sdir = live.join("codeforge/usage");
    let now = chrono::Utc::now().timestamp_millis();
    let resets = now.div_euclid(1000) + 7 * 86_400;
    let resets_rfc = chrono::DateTime::from_timestamp(resets, 0)
        .unwrap()
        .to_rfc3339();
    // the agy cache (fresh): the not-probed harness reads it in CacheOnly mode, no spawn
    crate::live::write_live_json(
        &sdir,
        "agy-usage.json",
        &json!({
            "observed_ms": now - 60_000,
            "text": format!("Gemini Models\tWeekly Limit Remaining\t60%\t{resets_rfc}\nClaude and GPT models\tWeekly Limit Remaining\t84%\t{resets_rfc}")
        }),
    )
    .unwrap();
    // the grok cache (fresh): the probed harness is forced to fetch; the failed fetch falls
    // back to it
    crate::live::write_live_json(
        &sdir,
        "grok-usage.json",
        &json!({ "observed_ms": now - 60_000, "pct": 0.34, "resets_at": resets }),
    )
    .unwrap();
    let home_hash = crate::usage::alias::path_hash8(e._tmp.path());
    let (status, stderr, summary) = collect_probe_cli(
        &e,
        &live,
        &["--harness", "grok", "--alias", &format!("grok-{home_hash}")],
        None,
    );
    assert!(status.success(), "stderr: {stderr}");
    let v: Value = serde_json::from_slice(&std::fs::read(&summary).unwrap()).unwrap();
    let aliases: Vec<&str> = v["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["alias"].as_str().unwrap())
        .collect();
    // the probed account and the other account's rows both stand
    assert!(
        aliases.contains(&format!("grok-{home_hash}").as_str()),
        "accounts: {aliases:?} expected grok-{home_hash} live: {} stderr: {stderr}",
        live.display()
    );
    assert!(
        aliases.contains(&format!("agy-{home_hash}").as_str()),
        "accounts: {aliases:?}"
    );
}

/// A re-probe round whose alias matches no snapshot and no root account writes nothing and
/// exits non-zero, with the one-line reason (harness and alias) on stderr.
#[test]
fn a_probe_round_without_a_match_writes_no_summary() {
    let e = env();
    let live = child_live_labeled(&e, &format!(".codeforge-probe-miss-{}", std::process::id()));
    let sdir = live.join("codeforge/usage");
    let now = chrono::Utc::now().timestamp_millis();
    let resets = now.div_euclid(1000) + 7 * 86_400;
    // a grok cache exists, but under the alias the probe does not name
    crate::live::write_live_json(
        &sdir,
        "grok-usage.json",
        &json!({ "observed_ms": now - 60_000, "pct": 0.34, "resets_at": resets }),
    )
    .unwrap();
    let (status, stderr, summary) = collect_probe_cli(
        &e,
        &live,
        &["--harness", "grok", "--alias", "grok-ffffffff"],
        None,
    );
    assert!(!status.success());
    assert!(
        stderr.contains("找不到 grok 帳號「grok-ffffffff」"),
        "stderr: {stderr}"
    );
    assert!(
        !summary.exists(),
        "summary.json must not be written on a miss"
    );
}

/// A claude account is matched on the root's login alias, not a quota snapshot: with no
/// quota file at all, the probe finds the account and the summary is written.
#[test]
fn a_probe_round_matches_a_claude_root_account_without_a_quota_snapshot() {
    let e = env();
    let live = child_live_labeled(
        &e,
        &format!(".codeforge-probe-claude-{}", std::process::id()),
    );
    // a login file (any content) plus an identity cache that matches its metadata: the
    // account comes from the cache, the login body is never read
    let login = e.cfg.join(".claude.json");
    std::fs::write(&login, "{}").unwrap();
    let meta = std::fs::metadata(&login).unwrap();
    let mtime_ns = meta
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64;
    let cfg_canon = std::fs::canonicalize(&e.cfg).unwrap_or_else(|_| e.cfg.clone());
    crate::live::write_live_json(
        &live.join("codeforge/usage"),
        &format!(
            "identity-{}.json",
            crate::usage::alias::path_hash8(&cfg_canon)
        ),
        &json!({
            "mtime_ns": mtime_ns,
            "size": meta.len(),
            "alias": "seat-a",
            "org": null,
            "org_id": "",
            "email": null,
            "tier": "present"
        }),
    )
    .unwrap();
    let (status, stderr, summary) = collect_probe_cli(
        &e,
        &live,
        &["--harness", "claude", "--alias", "seat-a"],
        Some(&e.cfg),
    );
    assert!(status.success(), "stderr: {stderr}");
    assert!(
        summary.exists(),
        "the matched root account is enough to write the summary"
    );
}

#[test]
fn usage_export_prints_the_validated_email_free_summary() {
    use crate::usage::quota::Window;
    let e = env();
    let live = child_live_dir(&e);
    // a fresh snapshot with a login email: it enters the summary and must not leave on stdout
    let quota = live.join("codeforge/usage/quota");
    std::fs::create_dir_all(&quota).unwrap();
    let now_ms = chrono::Utc::now().timestamp_millis();
    let snap = Snapshot {
        alias: "acct-1a2b3c4d".into(),
        org: None,
        org_id: None,
        email: Some("me@example.com".into()),
        root: None,
        auth_state: None,
        identity_tier: None,
        observed_at_ms: Some(now_ms),
        written_at_ms: now_ms,
        five_hour: Some(Window {
            pct: 0.3,
            resets_at: now_ms / 1000 + 3600,
            seen: None,
        }),
        seven_day: Some(Window {
            pct: 0.5,
            resets_at: now_ms / 1000 + 5 * 86_400,
            seen: None,
        }),
        seen_sessions: Vec::new(),
    };
    std::fs::write(quota.join("acct-1a2b3c4d.json"), snap.to_json().to_string()).unwrap();
    let (status, stdout, stderr) = export_cli(&e, &live);
    assert!(status.success(), "{stderr}");
    assert!(stdout.ends_with('\n'), "{stdout:?}");
    let v: Value = serde_json::from_str(stdout.trim_end()).expect("stdout is one JSON document");
    assert_eq!(v["schema"], "codeforge.usage-summary/1");
    let accounts = v["accounts"].as_array().unwrap();
    assert!(
        accounts.iter().any(|a| a["alias"] == "acct-1a2b3c4d"),
        "the snapshot's account is in the export: {accounts:?}"
    );
    for a in accounts {
        assert!(a.get("email").is_none(), "{a}");
        assert!(a.get("name").is_none(), "{a}");
    }
    assert!(!stdout.contains("me@example.com"), "{stdout}");
    // the local summary keeps the email (only the exported bytes lose it)
    let local: Value =
        serde_json::from_slice(&std::fs::read(live.join("codeforge/usage/summary.json")).unwrap())
            .unwrap();
    assert_eq!(local["accounts"][0]["email"], json!("me@example.com"));
    let _ = std::fs::remove_dir_all(&live);
}

#[test]
fn usage_export_hourly_prints_the_hourly_document_and_plain_export_stays_the_summary() {
    use crate::usage::quota::Window;
    let e = env();
    let live = child_live_labeled(
        &e,
        &format!(".codeforge-hourly-test-{}", std::process::id()),
    );
    let quota = live.join("codeforge/usage/quota");
    std::fs::create_dir_all(&quota).unwrap();
    let now_ms = chrono::Utc::now().timestamp_millis();
    let snap = Snapshot {
        alias: "acct-1a2b3c4d".into(),
        org: None,
        org_id: None,
        email: Some("me@example.com".into()),
        root: None,
        auth_state: None,
        identity_tier: None,
        observed_at_ms: Some(now_ms),
        written_at_ms: now_ms,
        five_hour: Some(Window {
            pct: 0.3,
            resets_at: now_ms / 1000 + 3600,
            seen: None,
        }),
        seven_day: Some(Window {
            pct: 0.5,
            resets_at: now_ms / 1000 + 5 * 86_400,
            seen: None,
        }),
        seen_sessions: Vec::new(),
    };
    std::fs::write(quota.join("acct-1a2b3c4d.json"), snap.to_json().to_string()).unwrap();
    // the project is the last path component; it must not appear in the hourly document
    write(
        &e._tmp.path().join(".claude/projects/p/s.jsonl"),
        &claude(
            "req_hourly",
            10,
            2,
            json!({
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "cwd": "/srv/work/user@example.com",
            }),
        ),
    );
    let (status, stdout, stderr) =
        export_cli_args(&e, &live, &["codeforge", "usage", "export", "--hourly"]);
    assert!(status.success(), "{stderr}");
    assert!(stdout.ends_with('\n'), "{stdout:?}");
    assert!(!stdout.contains('@'), "{stdout}");
    let v: Value = serde_json::from_str(stdout.trim_end()).expect("stdout is one JSON document");
    assert_eq!(v["schema"], "codeforge.usage-hourly/1");
    let rows = v["rows"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|r| r["account"].is_null() && r["input"] == 10 && r["output"] == 2),
        "{rows:?}"
    );
    let (status, stdout, stderr) = export_cli_args(&e, &live, &["codeforge", "usage", "export"]);
    assert!(status.success(), "{stderr}");
    let v: Value = serde_json::from_str(stdout.trim_end()).expect("stdout is one JSON document");
    assert_eq!(v["schema"], "codeforge.usage-summary/1");
    let _ = std::fs::remove_dir_all(&live);
}

#[test]
fn usage_export_sessions_prints_the_sessions_document_and_collect_writes_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let e = env();
    let live = child_live_labeled(
        &e,
        &format!(".codeforge-sessions-test-{}", std::process::id()),
    );
    write(
        &e._tmp.path().join(".claude/projects/p/sess-a.jsonl"),
        &claude(
            "req_sess",
            10,
            2,
            json!({
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "cwd": "/srv/work/user@example.com",
            }),
        ),
    );
    let (status, stdout, stderr) =
        export_cli_args(&e, &live, &["codeforge", "usage", "export", "--sessions"]);
    assert!(status.success(), "{stderr}");
    assert!(stdout.ends_with('\n'), "{stdout:?}");
    assert!(!stdout.contains('@'), "{stdout}");
    let v: Value = serde_json::from_str(stdout.trim_end()).expect("stdout is one JSON document");
    assert_eq!(v["schema"], "codeforge.usage-sessions/1");
    let rows = v["rows"].as_array().unwrap();
    assert!(
        rows.iter().any(|r| {
            r["session"] == "sess-a"
                && r["account"].is_null()
                && r["input"] == 10
                && r["output"] == 2
        }),
        "{rows:?}"
    );
    let path = live.join("codeforge/usage/usage-sessions.json");
    assert!(path.is_file(), "collect must write {path:?}");
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "{path:?} mode {mode:o}");
    let on_disk: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(on_disk["schema"], "codeforge.usage-sessions/1");
    crate::usage::sessions_export::validate(&on_disk).unwrap();
    let _ = std::fs::remove_dir_all(&live);
}

#[test]
fn usage_export_sessions_and_hourly_together_is_rejected() {
    use clap::Parser;
    let err =
        crate::cli::Cli::try_parse_from(["codeforge", "usage", "export", "--hourly", "--sessions"]);
    assert!(err.is_err(), "hourly and sessions must conflict");
}

/// Sessions write fails (final path is a directory) but collect still writes fleet-quota.
/// Forced via the filesystem, with no test-only seam in production code.
#[test]
fn collect_writes_fleet_quota_when_sessions_export_fails() {
    let e = env();
    let live = child_live_labeled(
        &e,
        &format!(".codeforge-sessions-fleet-{}", std::process::id()),
    );
    let usage = live.join("codeforge/usage");
    std::fs::create_dir_all(&usage).unwrap();
    std::fs::create_dir_all(usage.join(crate::usage::sessions_export::FILE)).unwrap();
    let hosts = e._tmp.path().join("fleet-hosts");
    std::fs::create_dir_all(&hosts).unwrap();
    write(
        &e._tmp.path().join(".claude/projects/p/sess-a.jsonl"),
        &claude(
            "req_fleet",
            3,
            1,
            json!({
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "cwd": "/srv/work/repo",
            }),
        ),
    );
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "usage::collect::tests::export_cli_child",
        "--nocapture",
    ])
    .env_clear()
    .env("HOME", e._tmp.path())
    .env("CODEFORGE_DIR", e._tmp.path().join("project"))
    .env("CODEFORGE_DATA_DIR", &e.data)
    .env("CODEX_HOME", &e.codex)
    .env("AUTOPILOT_LIVE_DIR", &live)
    .env("CODEFORGE_FLEET_USAGE_DIR", &hosts)
    .env(
        "CODEFORGE_ACCOUNTS_FILE",
        e._tmp.path().join("accounts.toml"),
    )
    .env(
        "CODEFORGE_EXPORT_TEST_ARGS",
        serde_json::to_string(&["codeforge", "usage", "collect"]).unwrap(),
    )
    .current_dir(e._tmp.path());
    let child = cmd.output().unwrap();
    let stderr = String::from_utf8_lossy(&child.stderr);
    assert!(child.status.success(), "{stderr}");
    assert!(
        stderr.contains("每 session 用量沒有更新"),
        "expected sessions warning, got: {stderr}"
    );
    let fleet = usage.join("fleet-quota.json");
    assert!(
        fleet.is_file(),
        "fleet-quota must still be written: {fleet:?}"
    );
    let summary = usage.join("summary.json");
    assert!(
        summary.is_file(),
        "summary must still be written: {summary:?}"
    );
    let _ = std::fs::remove_dir_all(&live);
}

fn assert_collect_ok(output: std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "{stderr}\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
    stderr
}

fn recent_claude(rid: &str, input: u64, output: u64) -> String {
    claude(
        rid,
        input,
        output,
        json!({"timestamp": chrono::Utc::now().to_rfc3339()}),
    )
}

#[test]
fn collect_dirs_same_request_across_env_and_flag_counts_once() {
    let e = env();
    let other = e._tmp.path().join("headless");
    let line = recent_claude("req_shared", 100, 20);
    write(&e.cfg.join("projects/p/s.jsonl"), &line);
    write(&other.join("projects/p/s.jsonl"), &line);
    let stderr = assert_collect_ok(collect_cli(
        &e,
        &["--claude-dir", other.to_str().unwrap()],
        Some(&e.cfg),
    ));
    assert!(stderr.contains("讀了 2 個轉錄檔"), "{stderr}");
    let (conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 100,
                output: 20,
                ..Tokens::default()
            },
            1
        )
    );
}

#[test]
fn collect_dirs_flag_is_remembered_without_flag_or_env() {
    let e = env();
    let f = e.cfg.join("projects/p/s.jsonl");
    write(&f, &recent_claude("req_first", 10, 2));
    assert_collect_ok(collect_cli(
        &e,
        &["--claude-dir", e.cfg.to_str().unwrap()],
        None,
    ));
    append(&f, &recent_claude("req_later", 30, 4));
    assert_collect_ok(collect_cli(&e, &[], None));
    let (conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 40,
                output: 6,
                ..Tokens::default()
            },
            2
        )
    );
}

#[test]
fn collect_dirs_accounts_config_is_scanned() {
    let e = env();
    write(
        &e.cfg.join("projects/p/s.jsonl"),
        &recent_claude("req_config", 50, 7),
    );
    write(
        &e._tmp.path().join("accounts.toml"),
        &format!(
            "[plans]\nclaude = 'max5x'\n[names]\nseat = '測試'\n[collect]\nclaude_dirs = [{:?}]\n",
            e.cfg.to_str().unwrap()
        ),
    );
    assert_collect_ok(collect_cli(&e, &[], None));
    let (conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 50,
                output: 7,
                ..Tokens::default()
            },
            1
        )
    );
}

#[test]
fn collect_dirs_relative_cli_and_invalid_config_are_refused() {
    let e = env();
    let output = collect_cli(&e, &["--claude-dir", "相對路徑"], None);
    assert!(!output.status.success());
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("相對路徑") && err.contains("絕對路徑"),
        "{err}"
    );
    for (config, expected) in [
        ("[collect]\nclaude_dirs = ['相對目錄']", "相對目錄"),
        ("[collect]\nclaude_dirs = [42]", "claude_dirs[0]"),
        ("[collect]\nclaude_dirs = '/tmp'", "claude_dirs"),
        ("collect = 42", "collect"),
        ("[collect", "TOML"),
    ] {
        write(&e._tmp.path().join("accounts.toml"), config);
        let output = collect_cli(&e, &[], None);
        assert!(!output.status.success(), "accepted {config}");
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(err.contains(expected), "{err}");
    }
}

#[test]
fn collect_dirs_env_is_remembered_and_spellings_scan_once() {
    let e = env();
    let f = e.cfg.join("projects/p/s.jsonl");
    write(&f, &recent_claude("req_env", 10, 1));
    let slash = format!("{}/", e.cfg.display());
    let parent = e.cfg.join("projects/..");
    let stderr = assert_collect_ok(collect_cli(
        &e,
        &[
            "--claude-dir",
            &slash,
            "--claude-dir",
            parent.to_str().unwrap(),
        ],
        Some(&e.cfg),
    ));
    assert!(stderr.contains("讀了 1 個轉錄檔"), "{stderr}");
    append(&f, &recent_claude("req_env_later", 20, 2));
    assert_collect_ok(collect_cli(&e, &[], None));
    let (conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    assert_eq!(
        remembered_claude_dirs(&conn).unwrap(),
        vec![e.cfg.canonicalize().unwrap()]
    );
    assert_eq!(totals(&conn).1, 2);

    // An env-only root is remembered too.
    let other = e._tmp.path().join("env-only");
    write(
        &other.join("projects/p/s.jsonl"),
        &recent_claude("req_env_only", 30, 3),
    );
    assert_collect_ok(collect_cli(&e, &[], Some(&other)));
    append(
        &other.join("projects/p/s.jsonl"),
        &recent_claude("req_env_only_later", 40, 4),
    );
    assert_collect_ok(collect_cli(&e, &[], None));
    assert_eq!(totals(&conn).1, 4);
    assert!(remembered_claude_dirs(&conn)
        .unwrap()
        .contains(&other.canonicalize().unwrap()));
}

fn remembered_times(conn: &Connection, path: &Path) -> (i64, i64) {
    conn.query_row(
        "SELECT first_seen_ms, last_seen_ms FROM claude_dirs WHERE path = ?1",
        [path.to_str().unwrap()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

#[test]
fn collect_dirs_removed_or_file_is_skipped_but_retained() {
    let e = env();
    write(
        &e.cfg.join("projects/p/s.jsonl"),
        &recent_claude("req_removed", 10, 1),
    );
    assert_collect_ok(collect_cli(
        &e,
        &["--claude-dir", e.cfg.to_str().unwrap()],
        None,
    ));
    let (conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let canonical = e.cfg.canonicalize().unwrap();
    let times = remembered_times(&conn, &canonical);
    std::fs::remove_dir_all(&e.cfg).unwrap();
    for replace_with_file in [false, true] {
        if replace_with_file {
            std::fs::write(&e.cfg, "not a directory").unwrap();
        }
        let stderr = assert_collect_ok(collect_cli(&e, &[], None));
        assert!(stderr.contains("讀了 0 個轉錄檔"), "{stderr}");
        assert_eq!(
            remembered_claude_dirs(&conn).unwrap(),
            vec![canonical.clone()]
        );
        assert_eq!(remembered_times(&conn, &canonical), times);
    }
}

#[test]
fn collect_dirs_migration_and_seen_times_preserve_existing_data() {
    let e = env();
    let mut conn = run(&e, &[]);
    let canonical = e.cfg.canonicalize().unwrap();
    assert_eq!(remembered_times(&conn, &canonical), (NOW, NOW));
    collect(
        &mut conn,
        &roots(std::slice::from_ref(&e.cfg), None),
        &[],
        NOW + 100,
    )
    .unwrap();
    assert_eq!(remembered_times(&conn, &canonical), (NOW, NOW + 100));
    // Simulate an existing database from before the directory table was introduced.
    conn.execute_batch("DROP TABLE claude_dirs;").unwrap();
    drop(conn);
    let (conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    assert!(remembered_claude_dirs(&conn).unwrap().is_empty());
    assert_eq!(
        conn.query_row("SELECT count(*) FROM roots", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[cfg(unix)]
#[test]
fn collect_dirs_symlink_roots_and_projects_are_skipped() {
    use std::os::unix::fs::symlink;
    let e = env();
    let other = e._tmp.path().join("other");
    write(
        &other.join("projects/p/s.jsonl"),
        &recent_claude("req_link", 90, 9),
    );
    assert_collect_ok(collect_cli(
        &e,
        &["--claude-dir", e.cfg.to_str().unwrap()],
        None,
    ));
    std::fs::remove_dir_all(&e.cfg).unwrap();
    symlink(&other, &e.cfg).unwrap();
    // the config dir itself may be a link (one level): it is followed, nothing inside is
    let slash = PathBuf::from(format!("{}/", e.cfg.display()));
    let via_parent = e.cfg.join("../other");
    assert!(real_dir_chain(&e.cfg) && real_dir_chain(&slash));
    assert!(!real_dir_chain(&via_parent));

    // Even a projects link pointing inside its real root must not be followed.
    std::fs::rename(other.join("projects"), other.join("actual")).unwrap();
    symlink(other.join("actual"), other.join("projects")).unwrap();
    let rs = roots(&[other], None);
    assert!(sources(&rs[0]).is_empty());
}

#[cfg(unix)]
#[test]
fn collect_dirs_skipped_flag_dir_is_warned() {
    use std::os::unix::fs::symlink;
    let e = env();
    let real = e._tmp.path().join("real");
    write(
        &real.join("cfg/projects/p/s.jsonl"),
        &recent_claude("req_skipwarn", 40, 4),
    );
    let link = e._tmp.path().join("link");
    symlink(&real, &link).unwrap();
    let via_link = link.join("cfg");
    let stderr = assert_collect_ok(collect_cli(
        &e,
        &["--claude-dir", via_link.to_str().unwrap()],
        None,
    ));
    assert!(stderr.contains("略過 Claude 目錄"), "{stderr}");
    assert!(stderr.contains(via_link.to_str().unwrap()), "{stderr}");
    // The dir behind the symlink is not scanned.
    assert!(stderr.contains("讀了 0 個轉錄檔"), "{stderr}");
}

#[test]
fn collect_dirs_skipped_remembered_dir_is_silent() {
    let e = env();
    let other = e._tmp.path().join("other");
    write(
        &other.join("projects/p/s.jsonl"),
        &recent_claude("req_remembered", 30, 3),
    );
    assert_collect_ok(collect_cli(
        &e,
        &["--claude-dir", other.to_str().unwrap()],
        None,
    ));
    std::fs::remove_dir_all(&other).unwrap();
    let stderr = assert_collect_ok(collect_cli(&e, &[], None));
    assert!(!stderr.contains("略過 Claude 目錄"), "{stderr}");
    assert!(stderr.contains("讀了 0 個轉錄檔"), "{stderr}");
}

#[test]
fn collect_dirs_env_dir_under_a_symlinked_parent_is_still_collected() {
    use std::os::unix::fs::symlink;
    let e = env();
    write(
        &e.cfg.join("projects/p/s.jsonl"),
        &recent_claude("req_parent", 70, 7),
    );
    let linked = e._tmp.path().join("linkhome");
    symlink(e._tmp.path(), &linked).unwrap();
    let stderr = assert_collect_ok(collect_cli(&e, &[], Some(&linked.join("cfg"))));
    assert!(stderr.contains("讀了 1 個轉錄檔"), "{stderr}");
}

#[test]
fn collect_dirs_backfill_keeps_each_roots_login_and_horizon() {
    let e = env();
    let home = e._tmp.path();
    let default = home.join(".claude");
    let now = chrono::Utc::now();
    for (i, root) in [&default, &e.cfg].into_iter().enumerate() {
        let recent = claude(
            &format!("req_backfill_{i}"),
            10 + i as u64,
            1,
            json!({
                "timestamp": (now - chrono::Duration::days(HORIZON_DAYS - 1)).to_rfc3339()
            }),
        );
        let old = claude(
            &format!("req_old_{i}"),
            999,
            99,
            json!({
                "timestamp": (now - chrono::Duration::days(HORIZON_DAYS + 1)).to_rfc3339()
            }),
        );
        write(&root.join("projects/p/s.jsonl"), &(recent + &old));
        let login = if i == 0 {
            home.join(".claude.json")
        } else {
            root.join(".claude.json")
        };
        write(
            &login,
            &json!({"oauthAccount": {
                "organizationUuid": format!("org-{i}"),
                "organizationName": "Example",
                "emailAddress": format!("seat{i}@example.com")
            }})
            .to_string(),
        );
    }
    assert_collect_ok(collect_cli(
        &e,
        &["--claude-dir", e.cfg.to_str().unwrap()],
        None,
    ));
    let (conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let rows = rows_since(&conn, "2000-01-01").unwrap();
    assert_eq!(rows.len(), 2);
    for (i, root) in [&default, &e.cfg].into_iter().enumerate() {
        let identity = alias::login_identity(
            &alias::login_path_for_root(root, home),
            &home.join(format!("identity-{i}.json")),
        )
        .unwrap();
        let row = rows.iter().find(|r| r.account == identity.alias).unwrap();
        assert_eq!(
            (row.tokens.input, row.tokens.output, row.requests),
            (10 + i as u64, 1, 1)
        );
    }
}

#[test]
fn transcript_content_and_paths_are_not_persisted() {
    let e = env();
    let slug = e.cfg.join("projects/-MARKERSLUG-home-repo");
    let line = claude(
        "req_a1",
        10,
        20,
        json!({
            "cwd": "/MARKERPARENT/secretdir/repo",
            "message": {"content": [{"type": "text", "text": "MARKERTEXT marker@example.com"},
                                    {"type": "tool_use", "input": {"command": "MARKERTOOLIN"}}]},
            "toolUseResult": {"stdout": "MARKERTOOLOUT", "file": {"content": "MARKERFILE"}},
            "transcript_path": "/MARKERTP/x.jsonl"
        }),
    );
    write(&slug.join("s1.jsonl"), &line);
    let conn = run(&e, &[]);
    conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);")
        .unwrap();
    let dir = store::usage_dir(&e.data);
    let mut bytes = Vec::new();
    for f in ["usage.db", "usage.db-wal"] {
        if let Ok(b) = std::fs::read(dir.join(f)) {
            bytes.extend(b);
        }
    }
    let hay = String::from_utf8_lossy(&bytes);
    for m in [
        "MARKER",
        "marker@example.com",
        "secretdir",
        "/srv",
        slug.to_str().unwrap(),
    ] {
        assert!(!hay.contains(m), "{m} leaked into usage.db");
    }
    assert_eq!(
        remembered_claude_dirs(&conn).unwrap(),
        vec![e.cfg.canonicalize().unwrap()]
    );
    // what is kept: counts, the model id, the cwd basename
    let rows = rows_since(&conn, "2000-01-01").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].project.as_str(), rows[0].model.as_str()),
        ("repo", "claude-opus-5-5")
    );
}

#[test]
fn one_request_counts_once_by_per_counter_max() {
    let e = env();
    let f = e.cfg.join("projects/p/s1.jsonl");
    // three lines of one response, identical usage
    write(
        &f,
        &(claude("req_1", 100, 5, json!({})).repeat(3) + &claude("req_2", 7, 1, json!({}))),
    );
    let conn = run(&e, &[]);
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 107,
                output: 6,
                ..Default::default()
            },
            2
        )
    );
    // a later line of req_1 with more output adds only the increase
    append(&f, &claude("req_1", 100, 9, json!({})));
    let conn = run(&e, &[]);
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 107,
                output: 10,
                ..Default::default()
            },
            2
        )
    );
    // collecting again changes nothing
    let conn2 = run(&e, &[]);
    assert_eq!(totals(&conn2), totals(&conn));
    // a line without a request id is skipped; no cache_creation breakdown → 5-minute writes
    append(&f, &claude("", 1000, 1000, json!({})));
    let mut v: Value = serde_json::from_str(&claude("req_3", 0, 0, json!({}))).unwrap();
    v["message"]["usage"]
        .as_object_mut()
        .unwrap()
        .remove("cache_creation");
    v["message"]["usage"]["cache_creation_input_tokens"] = json!(33);
    append(&f, &(v.to_string() + "\n"));
    let conn = run(&e, &[]);
    let (t, req) = totals(&conn);
    assert_eq!((t.input, t.cache_write_5m, req), (107, 33, 3));
}

#[test]
fn a_record_split_across_collects_counts_once_and_subagents_are_read() {
    let e = env();
    let f = e.cfg.join("projects/p/s1.jsonl");
    let line = claude("req_s", 50, 5, json!({}));
    let (a, b) = line.split_at(line.len() / 2);
    write(&f, a);
    let conn = run(&e, &[]);
    assert_eq!(totals(&conn).1, 0, "an unterminated tail waits");
    append(&f, b);
    write(
        &e.cfg.join("projects/p/s1/subagents/agent-1.jsonl"),
        &claude("req_sub", 3, 4, json!({})),
    );
    let conn = run(&e, &[]);
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 53,
                output: 9,
                ..Default::default()
            },
            2
        )
    );
}

#[test]
fn an_uncommitted_collect_leaves_no_trace() {
    let e = env();
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    {
        let tx = conn.transaction().unwrap();
        let v: Value = serde_json::from_str(&claude("req_x", 10, 10, json!({}))).unwrap();
        claude_line(&tx, &v, "acct-a", None, None, Some("sess-x"), NOW).unwrap();
        // dropped without commit: an interrupted collect
    }
    assert_eq!(totals(&conn).1, 0);
    write(
        &e.cfg.join("projects/p/s.jsonl"),
        &claude("req_x", 10, 10, json!({})),
    );
    let rs = roots(std::slice::from_ref(&e.cfg), None);
    collect(&mut conn, &rs, &[], NOW).unwrap();
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 10,
                output: 10,
                ..Default::default()
            },
            1
        )
    );
}

#[test]
fn rereads_after_a_rewrite_do_not_recount_and_growth_keeps_the_cursor() {
    let e = env();
    let f = e.cfg.join("projects/p/s.jsonl");
    write(&f, &claude("req_1", 10, 1, json!({})));
    let conn = run(&e, &[]);
    let head0: (i64, i64) = conn
        .query_row("SELECT offset, head_len FROM sources", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    // growth: the stored head still matches over its length, the cursor advances
    append(&f, &claude("req_2", 20, 2, json!({})));
    let conn = run(&e, &[]);
    let (off, hl): (i64, i64) = conn
        .query_row("SELECT offset, head_len FROM sources", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert!(off > head0.0 && hl == off.min(4096));
    assert_eq!(totals(&conn).1, 2);
    // rewritten with a different start (head changes): reread from 0, old ids not recounted
    write(
        &f,
        &(claude("req_new", 5, 5, json!({}))
            + &claude("req_1", 10, 1, json!({}))
            + &claude("req_2", 20, 2, json!({}))),
    );
    let conn = run(&e, &[]);
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 35,
                output: 8,
                ..Default::default()
            },
            3
        )
    );
    // shrunk: reread, nothing recounted
    write(&f, &claude("req_1", 10, 1, json!({})));
    let conn = run(&e, &[]);
    assert_eq!(totals(&conn).1, 3);
}

#[test]
fn records_past_the_horizon_are_not_counted() {
    let e = env();
    let old = (chrono::DateTime::from_timestamp_millis(NOW - (HORIZON_DAYS + 1) * 86_400_000)
        .unwrap())
    .to_rfc3339();
    write(
        &e.cfg.join("projects/p/s.jsonl"),
        &(claude("req_old", 99, 99, json!({"timestamp": old}))
            + &claude("req_now", 1, 1, json!({}))),
    );
    let conn = run(&e, &[]);
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 1,
                output: 1,
                ..Default::default()
            },
            1
        )
    );
}

fn codex_file(e: &Env, day: &str, uuid: &str, totals: &[(u64, u64, u64)]) -> PathBuf {
    let f = e.codex.join(format!(
        "sessions/{day}/rollout-2026-11-03T10-00-00-{uuid}.jsonl"
    ));
    let mut s = json!({"timestamp": TS, "type": "turn_context", "payload": {"model": "gpt-6.1-sol", "cwd": "/MARKERCX/proj"}}).to_string() + "\n";
    for (i, c, o) in totals {
        s += &(json!({"timestamp": TS, "type": "event_msg", "payload": {"type": "token_count", "info": {"total_token_usage": {"input_tokens": i, "cached_input_tokens": c, "cache_write_input_tokens": 0, "output_tokens": o, "reasoning_output_tokens": 0, "total_tokens": i + o}}}}).to_string() + "\n");
    }
    write(&f, &s);
    f
}

#[test]
fn codex_counts_the_cumulative_once_per_session() {
    let e = env();
    let uuid = "0199aaaa-bbbb-7ccc-8ddd-eeeeffff0001";
    codex_file(&e, "2026/11/03", uuid, &[(100, 40, 10), (250, 100, 30)]);
    let conn = run(&e, &[]);
    let rows = rows_since(&conn, "2000-01-01").unwrap();
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(
        (r.source.as_str(), r.model.as_str(), r.project.as_str()),
        ("codex", "gpt-6.1-sol", "proj")
    );
    assert!(r.account.starts_with("codex-"));
    assert_eq!(
        r.tokens,
        Tokens {
            input: 150,
            output: 30,
            cache_read: 100,
            ..Default::default()
        }
    );
    // a copy of the same session elsewhere, and a decreasing total, add nothing
    codex_file(&e, "2026/11/02", uuid, &[(250, 100, 30), (120, 10, 5)]);
    let conn = run(&e, &[]);
    assert_eq!(
        totals(&conn).0,
        Tokens {
            input: 150,
            output: 30,
            cache_read: 100,
            ..Default::default()
        }
    );
}

#[cfg(unix)]
#[test]
fn nothing_outside_the_globs_or_behind_a_link_is_read() {
    let e = env();
    let outside = e._tmp.path().join("outside");
    write(
        &outside.join("x.jsonl"),
        &claude("req_out", 1000, 1000, json!({})),
    );
    std::os::unix::fs::symlink(&outside, e.cfg.join("projects/linked")).unwrap();
    write(
        &e.cfg.join("projects/p/real.jsonl"),
        &claude("req_in", 1, 1, json!({})),
    );
    std::os::unix::fs::symlink(outside.join("x.jsonl"), e.cfg.join("projects/p/link.jsonl"))
        .unwrap();
    let fifo = std::ffi::CString::new(
        e.cfg
            .join("projects/p/fifo.jsonl")
            .as_os_str()
            .as_encoded_bytes(),
    )
    .unwrap();
    // SAFETY: a valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    write(
        &e.cfg.join("settings.json"),
        &claude("req_settings", 500, 500, json!({})),
    );
    write(
        &e.cfg.join("projects/p/notes.txt"),
        &claude("req_txt", 500, 500, json!({})),
    );
    let rs = roots(std::slice::from_ref(&e.cfg), None);
    let names: Vec<String> = sources(&rs[0])
        .iter()
        .map(|p| name_of(p).to_string())
        .collect();
    assert_eq!(names, ["real.jsonl"]);
    let conn = run(&e, &[]);
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 1,
                output: 1,
                ..Default::default()
            },
            1
        )
    );
}

#[test]
fn a_root_takes_the_alias_of_the_snapshot_naming_it() {
    let e = env();
    write(
        &e.cfg.join("projects/p/s.jsonl"),
        &claude("req_1", 1, 1, json!({})),
    );
    let rs = roots(std::slice::from_ref(&e.cfg), None);
    let hash = rs[0].hash.clone();
    let snap = |alias: &str, root: Option<&str>, at: i64| Snapshot {
        alias: alias.into(),
        org: None,
        org_id: None,
        email: None,
        root: root.map(String::from),
        auth_state: None,
        identity_tier: None,
        observed_at_ms: None,
        written_at_ms: at,
        five_hour: None,
        seven_day: None,
        seen_sessions: Vec::new(),
    };
    let (conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    // no snapshot names it, no login: unattributed, never the hash
    assert_eq!(root_alias(&conn, &rs[0], &[], NOW).unwrap(), UNATTRIBUTED);
    // the newest snapshot naming it wins; one for another root does not
    let snaps = [
        snap("acct-b", Some(&hash), 1),
        snap("acct-c", Some(&hash), 2),
        snap("acct-z", Some("00000000"), 3),
    ];
    assert_eq!(root_alias(&conn, &rs[0], &snaps, NOW).unwrap(), "acct-c");
    // the mapping is stored: without snapshots it stays
    assert_eq!(root_alias(&conn, &rs[0], &[], NOW).unwrap(), "acct-c");
}

#[test]
fn model_ids_outside_the_grammar_become_unknown() {
    assert_eq!(model_id(Some("claude-opus-5-5")), "claude-opus-5-5");
    assert_eq!(model_id(Some("gpt-5.5")), "gpt-5.5");
    for bad in [
        "<synthetic>",
        "/home/x/model",
        "me@example.com",
        "",
        &"a".repeat(65),
    ] {
        assert_eq!(model_id(Some(bad)), "unknown", "{bad}");
    }
    assert_eq!(model_id(None), "unknown");
}

#[test]
fn a_home_dir_cwd_is_stored_as_tilde_and_old_files_are_not_read() {
    let e = env();
    let home = dirs::home_dir().unwrap();
    write(
        &e.cfg.join("projects/p/s.jsonl"),
        &claude("req_h", 1, 1, json!({"cwd": home.to_str().unwrap()})),
    );
    // a file last written before the horizon is not read, even if its lines claim a recent time
    let old = e.cfg.join("projects/p/old.jsonl");
    write(&old, &claude("req_stale", 500, 500, json!({})));
    let t = std::time::SystemTime::UNIX_EPOCH
        + std::time::Duration::from_millis((NOW - (HORIZON_DAYS + 2) * 86_400_000) as u64);
    std::fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(t)
        .unwrap();
    let conn = run(&e, &[]);
    let rows = rows_since(&conn, "2000-01-01").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].project, "~");
    assert_eq!(rows[0].requests, 1);
}

#[test]
fn a_line_longer_than_the_bound_is_read_through_and_dropped() {
    // the reader: a long line is consumed whole, not kept, and the next line is intact
    let data = b"aaaaaaaaaaaaaaaaaaaa\nok\ntail";
    let mut r = std::io::BufReader::with_capacity(4, &data[..]);
    let mut buf = Vec::new();
    assert_eq!(next_line(&mut r, &mut buf, 8).unwrap(), Some((21, false)));
    assert!(buf.is_empty() && buf.capacity() <= 8);
    assert_eq!(next_line(&mut r, &mut buf, 8).unwrap(), Some((3, true)));
    assert_eq!(buf, b"ok\n");
    assert_eq!(
        next_line(&mut r, &mut buf, 8).unwrap(),
        None,
        "unterminated tail waits"
    );
    // a collect: a usage line over MAX_LINE is not counted, the next one is, the cursor passes both
    let e = env();
    let f = e.cfg.join("projects/p/s.jsonl");
    let pad = "x".repeat(MAX_LINE);
    write(
        &f,
        &(claude("req_big", 999, 999, json!({"pad": pad})) + &claude("req_ok", 1, 1, json!({}))),
    );
    let conn = run(&e, &[]);
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: 1,
                output: 1,
                ..Default::default()
            },
            1
        )
    );
    let off: i64 = conn
        .query_row("SELECT offset FROM sources", [], |r| r.get(0))
        .unwrap();
    assert_eq!(off as u64, std::fs::metadata(&f).unwrap().len());
}

fn iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap()
        .to_rfc3339()
}

fn codex_events(e: &Env, uuid: &str, events: &[(i64, u64)]) -> PathBuf {
    let f = e.codex.join(format!(
        "sessions/2026/11/03/rollout-2026-11-03T10-00-00-{uuid}.jsonl"
    ));
    let mut s = json!({"timestamp": TS, "type": "turn_context", "payload": {"model": "gpt-6.1-sol", "cwd": "/w/proj"}}).to_string() + "\n";
    for (ms, out) in events {
        s += &(json!({"timestamp": iso(*ms), "type": "event_msg", "payload": {"type": "token_count", "info": {"total_token_usage": {"input_tokens": 0, "cached_input_tokens": 0, "cache_write_input_tokens": 0, "output_tokens": out}}}}).to_string() + "\n");
    }
    write(&f, &s);
    f
}

fn run_at(e: &Env, now: i64) -> (Connection, Report) {
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let rs = roots(std::slice::from_ref(&e.cfg), Some(&e.codex));
    let rep = collect(&mut conn, &rs, &[], now).unwrap();
    (conn, rep)
}

#[test]
fn a_codex_cumulative_from_before_the_horizon_is_the_base_not_new_usage() {
    let e = env();
    let day = 86_400_000;
    codex_events(
        &e,
        "0199aaaa-bbbb-7ccc-8ddd-eeeeffff0002",
        &[(NOW - (HORIZON_DAYS + 5) * day, 1000), (NOW - day, 1100)],
    );
    let (conn, _) = run_at(&e, NOW);
    assert_eq!(totals(&conn).0.output, 100);
}

#[test]
fn a_codex_session_resumed_after_its_base_was_pruned_counts_only_the_increase() {
    let e = env();
    let day = 86_400_000;
    let t0 = NOW - 45 * day;
    let f = codex_events(&e, "0199aaaa-bbbb-7ccc-8ddd-eeeeffff0003", &[(t0, 1000)]);
    let (conn, _) = run_at(&e, t0 + day);
    assert_eq!(totals(&conn).0.output, 1000);
    drop(conn);
    // 44 days later, nothing new: the session's base is pruned
    let (conn, _) = run_at(&e, NOW);
    let n: i64 = conn
        .query_row(
            "SELECT count(*) FROM codex_sessions WHERE seen_ms > 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0, "base pruned");
    drop(conn);
    // the session goes on: only the increase is new usage
    append(&f, &(json!({"timestamp": iso(NOW - 3_600_000), "type": "event_msg", "payload": {"type": "token_count", "info": {"total_token_usage": {"input_tokens": 0, "cached_input_tokens": 0, "cache_write_input_tokens": 0, "output_tokens": 1100}}}}).to_string() + "\n"));
    let (conn, _) = run_at(&e, NOW);
    assert_eq!(totals(&conn).0.output, 1100, "1000 earlier + 100 now");
}

#[test]
fn counts_off_the_bound_are_skipped_and_an_overflowing_bucket_rolls_the_file_back() {
    let e = env();
    let big = i64::MAX as u64;
    let f = e.cfg.join("projects/p/s.jsonl");
    write(
        &f,
        &(claude("req_m1", big, big, json!({}))
            + &claude("req_m2", big, big, json!({}))
            + &claude("req_ok", MAX_COUNT, 1, json!({}))),
    );
    let (conn, rep) = run_at(&e, NOW);
    assert_eq!(rep.skipped, 0);
    assert_eq!(
        totals(&conn),
        (
            Tokens {
                input: MAX_COUNT,
                output: 1,
                ..Default::default()
            },
            1
        )
    );
    // the report still builds
    let rows = rows_since(&conn, "2000-01-01").unwrap();
    crate::usage::summary::validate(&crate::usage::summary::build(
        &rows,
        &[],
        "host-1a2b3c4d",
        NOW,
        &Default::default(),
    ))
    .unwrap();
    // a bucket one add away from i64::MAX: the add is refused, the file's whole transaction rolls back
    conn.execute("UPDATE buckets SET input = ?1", [i64::MAX - 5])
        .unwrap();
    drop(conn);
    append(&f, &claude("req_more", 10, 1, json!({})));
    let (conn, rep) = run_at(&e, NOW);
    assert_eq!(rep.skipped, 1);
    let (input, req): (i64, i64) = conn
        .query_row("SELECT input, requests FROM buckets", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(
        (input, req),
        (i64::MAX - 5, 1),
        "nothing of the file counted"
    );
    let n: i64 = conn
        .query_row(
            "SELECT count(*) FROM requests WHERE request_id LIKE 'req_more%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
    // and the sums over it saturate instead of wrapping
    let rows = rows_since(&conn, "2000-01-01").unwrap();
    let v = crate::usage::summary::build(
        &[rows[0].clone(), rows[0].clone(), rows[0].clone()],
        &[],
        "host-1a2b3c4d",
        NOW,
        &Default::default(),
    );
    assert_eq!(
        v["days"][0]["input"],
        json!(crate::usage::summary::UINT_MAX),
        "saturated, then capped at the contract bound"
    );
    crate::usage::summary::validate(&v).unwrap();
}

#[test]
fn a_root_without_a_snapshot_takes_its_login_alias_over_a_stored_one() {
    let e = env();
    write(
        &e.cfg.join("projects/p/s.jsonl"),
        &claude("req_1", 1, 1, json!({})),
    );
    let mut rs = roots(std::slice::from_ref(&e.cfg), None);
    let (conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    assert_eq!(root_alias(&conn, &rs[0], &[], NOW).unwrap(), UNATTRIBUTED);
    rs[0].account = Some("acct-1111aaaa".into());
    assert_eq!(
        root_alias(&conn, &rs[0], &[], NOW).unwrap(),
        "acct-1111aaaa"
    );
    // a re-login changes it; a lost login keeps the stored one
    rs[0].account = Some("acct-2222bbbb".into());
    assert_eq!(
        root_alias(&conn, &rs[0], &[], NOW).unwrap(),
        "acct-2222bbbb"
    );
    rs[0].account = None;
    assert_eq!(
        root_alias(&conn, &rs[0], &[], NOW).unwrap(),
        "acct-2222bbbb"
    );
}

/// A codex rollout of `token_count` lines carrying `rate_limits` (each `(timestamp or None, rl)`).
fn codex_rl_file(e: &Env, uuid: &str, lines: &[(Option<&str>, Value)]) -> PathBuf {
    let f = e.codex.join(format!(
        "sessions/2026/11/03/rollout-2026-11-03T10-00-00-{uuid}.jsonl"
    ));
    let mut s = String::new();
    for (ts, rl) in lines {
        let mut v = json!({"type": "event_msg", "payload": {"type": "token_count", "info": null, "rate_limits": rl}});
        if let Some(ts) = ts {
            v["timestamp"] = json!(ts);
        }
        s += &(v.to_string() + "\n");
    }
    write(&f, &s);
    f
}

/// One rollout window; `resets_at` = NOW + `secs`.
fn rl_win(pct: f64, minutes: u64, secs: i64) -> Value {
    json!({"used_percent": pct, "window_minutes": minutes, "resets_at": NOW / 1000 + secs})
}

fn rl(primary: Value, secondary: Value) -> Value {
    json!({"limit_id": "codex", "primary": primary, "secondary": secondary,
           "credits": {"has_credits": true, "balance": "MARKERCREDIT"}, "plan_type": "MARKERPLAN"})
}

const RL_UUID: &str = "0199aaaa-bbbb-7ccc-8ddd-eeeeffff0009";

#[test]
fn codex_rate_limits_keep_the_newest_observation_as_windows() {
    let e = env();
    codex_rl_file(
        &e,
        RL_UUID,
        &[
            (
                Some("2026-11-03T11:00:00.000Z"),
                rl(rl_win(42.0, 300, 3600), rl_win(17.5, 10_080, 86_400)),
            ),
            // older line later in the file: never replaces the newer observation
            (
                Some("2026-11-03T09:00:00.000Z"),
                rl(rl_win(90.0, 300, 600), rl_win(80.0, 10_080, 600)),
            ),
        ],
    );
    let conn = run(&e, &[]);
    let s = codex_snapshots(&conn, NOW).unwrap();
    assert_eq!(s.len(), 1);
    let s = &s[0];
    assert!(s.alias.starts_with("codex-"));
    let at = 1_793_703_600_000; // 11:00Z
    assert_eq!(s.written_at_ms, at);
    let five = s.five_hour.as_ref().unwrap();
    let week = s.seven_day.as_ref().unwrap();
    assert_eq!((five.pct, five.resets_at), (0.42, NOW / 1000 + 3600));
    assert_eq!((week.pct, week.resets_at), (0.175, NOW / 1000 + 86_400));
    assert_eq!(five.seen.as_ref().unwrap().at_ms, at);
    assert_eq!((s.org.as_deref(), s.email.as_deref()), (None, None));
}

#[test]
fn codex_rate_limits_store_only_numbers_and_survive_a_later_run() {
    let e = env();
    let f = codex_rl_file(
        &e,
        RL_UUID,
        &[(Some(TS), rl(json!(null), rl_win(30.0, 10_080, 86_400)))],
    );
    run(&e, &[]);
    // the next run reads only the appended bytes: a line without rate_limits keeps the observation
    append(
        &f,
        &(json!({"timestamp": "2026-11-03T11:30:00.000Z", "type": "event_msg", "payload": {"type": "token_count", "info": null}}).to_string() + "\n"),
    );
    let conn = run(&e, &[]);
    let s = codex_snapshots(&conn, NOW).unwrap();
    assert_eq!(s.len(), 1);
    assert!(s[0].five_hour.is_none(), "a null primary is no window");
    assert_eq!(s[0].seven_day.as_ref().unwrap().pct, 0.3);
    // the table holds the account key and numbers, nothing of credits or plan
    let cols: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('codex_limits') ORDER BY cid")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(
        cols,
        [
            "account",
            "observed_ms",
            "five_pct",
            "five_resets",
            "week_pct",
            "week_resets"
        ]
    );
    let dump: String = conn
        .query_row(
            "SELECT group_concat(quote(account) || quote(observed_ms) || quote(five_pct) || quote(five_resets) || quote(week_pct) || quote(week_resets)) FROM codex_limits",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!dump.contains("MARKER"));
}

#[test]
fn codex_rate_limits_ignore_other_windows_and_say_nothing_once_reset() {
    let e = env();
    codex_rl_file(
        &e,
        RL_UUID,
        &[(
            Some(TS),
            rl(rl_win(50.0, 60, 3600), rl_win(20.0, 10_080, 60)),
        )],
    );
    let conn = run(&e, &[]);
    let s = codex_snapshots(&conn, NOW).unwrap();
    assert!(
        s[0].five_hour.is_none(),
        "a 60-minute window is not a 5h one"
    );
    assert!(s[0].seven_day.is_some());
    // after the weekly reset nothing current is left: the account is no_window
    assert!(codex_snapshots(&conn, NOW + 61_000).unwrap().is_empty());
    // an observation with neither window is nothing too
    let e = env();
    codex_rl_file(&e, RL_UUID, &[(Some(TS), rl(json!(null), json!(null)))]);
    assert!(codex_snapshots(&run(&e, &[]), NOW).unwrap().is_empty());
}

#[test]
fn codex_rate_limits_without_a_timestamp_take_the_file_mtime() {
    let e = env();
    let f = codex_rl_file(
        &e,
        RL_UUID,
        &[(None, rl(rl_win(10.0, 300, 3600), json!(null)))],
    );
    let mtime = std::time::UNIX_EPOCH + std::time::Duration::from_millis((NOW - 60_000) as u64);
    std::fs::File::options()
        .write(true)
        .open(&f)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    let s = codex_snapshots(&run(&e, &[]), NOW).unwrap();
    assert_eq!(s[0].written_at_ms, NOW - 60_000);
}

#[test]
fn a_codex_account_with_windows_validates_in_the_summary() {
    let e = env();
    codex_rl_file(
        &e,
        RL_UUID,
        &[(
            Some(TS),
            rl(rl_win(42.0, 300, 3600), rl_win(17.5, 10_080, 86_400)),
        )],
    );
    let snaps = codex_snapshots(&run(&e, &[]), NOW).unwrap();
    let v = crate::usage::summary::build(&[], &snaps, "host-1a2b3c4d", NOW, &Default::default());
    crate::usage::summary::validate(&v).unwrap();
    let a = &v["accounts"][0];
    assert!(a["alias"].as_str().unwrap().starts_with("codex-"));
    assert_eq!(a["seven_day"]["pct"], json!(0.175));
    assert!(a["five_hour"]["seen_at_ms"].is_u64());
}

fn codex_rollout(e: &Env, uuid: &str, events: &[(u64, u64, u64, u64)]) {
    let f = e.codex.join(format!(
        "sessions/2026/11/03/rollout-2026-11-03T10-00-00-{uuid}.jsonl"
    ));
    let mut s = json!({"timestamp": TS, "type": "turn_context", "payload": {"model": "gpt-6.1-sol", "cwd": "/MARKERCX/proj"}}).to_string() + "\n";
    for (i, c, o, r) in events {
        s += &(json!({"timestamp": TS, "type": "event_msg", "payload": {"type": "token_count", "info": {"total_token_usage": {"input_tokens": i, "cached_input_tokens": c, "output_tokens": o, "reasoning_output_tokens": r, "total_tokens": i + o}}}}).to_string() + "\n");
    }
    write(&f, &s);
}

#[test]
fn a_codex_rollout_lists_its_final_cumulative_totals_by_id() {
    let e = env();
    let a = "0199aaaa-bbbb-7ccc-8ddd-eeeeffff0002";
    let b = "0199aaaa-bbbb-7ccc-8ddd-eeeeffff0001";
    codex_rollout(
        &e,
        a,
        &[(100, 40, 10, 4), (250, 100, 30, 12), (400, 160, 50, 20)],
    );
    codex_rollout(&e, b, &[(10, 0, 5, 0)]);
    let conn = run(&e, &[]);
    let got = codex_sessions_since(&conn, "2026-11-01").unwrap();
    let acct = got[0].account.clone();
    assert!(acct.starts_with("codex-"));
    // sorted by id; input = non-cached, output as reported, nothing summed twice
    let want = |id: &str, input, output, cache_read, reasoning| CodexSession {
        rollout_id: id.into(),
        account: acct.clone(),
        input,
        output,
        cache_read,
        reasoning,
    };
    assert_eq!(got, vec![want(b, 10, 5, 0, 0), want(a, 240, 50, 160, 20)]);
    // the summary carries them, nothing else of the rollout, and validates
    let v = crate::usage::summary::with_codex_sessions(
        crate::usage::summary::build(&[], &[], "host-1a2b3c4d", NOW, &Default::default()),
        &got,
    );
    crate::usage::summary::validate(&v).unwrap();
    assert_eq!(
        v["codex_sessions"][1],
        json!({"rollout_id": a, "account": acct, "input": 240, "output": 50, "cache_read": 160, "cache_write": null, "reasoning": 20})
    );
    assert!(!v.to_string().contains("MARKER"));
    // re-collecting and growing keeps one entry per rollout with the new final totals
    codex_rollout(&e, a, &[(400, 160, 50, 20), (500, 200, 70, 31)]);
    let conn = run(&e, &[]);
    let got = codex_sessions_since(&conn, "2026-11-01").unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(
        (got[1].input, got[1].output, got[1].reasoning),
        (300, 70, 31)
    );
    // outside the day window: no entry
    assert!(codex_sessions_since(&conn, "2026-11-04")
        .unwrap()
        .is_empty());
}

#[test]
fn no_codex_rollout_means_no_codex_sessions_key() {
    let e = env();
    let conn = run(&e, &[]);
    assert!(codex_sessions_since(&conn, "2000-01-01")
        .unwrap()
        .is_empty());
    let v = crate::usage::summary::with_codex_sessions(
        crate::usage::summary::build(&[], &[], "host-1a2b3c4d", NOW, &Default::default()),
        &[],
    );
    assert!(v.get("codex_sessions").is_none());
    crate::usage::summary::validate(&v).unwrap();
}

#[test]
fn a_codex_rollout_without_token_count_has_no_entry() {
    let e = env();
    codex_rollout(&e, "0199aaaa-bbbb-7ccc-8ddd-eeeeffff0003", &[]);
    let conn = run(&e, &[]);
    assert!(codex_sessions_since(&conn, "2000-01-01")
        .unwrap()
        .is_empty());
}

#[test]
fn a_codex_session_row_from_before_the_columns_existed_is_migrated_and_unlisted() {
    let e = env();
    let dir = store::usage_dir(&e.data);
    std::fs::create_dir_all(&dir).unwrap();
    {
        let c = Connection::open(dir.join("usage.db")).unwrap();
        c.execute_batch(
            "CREATE TABLE codex_sessions (
                 session_id TEXT PRIMARY KEY, input INTEGER NOT NULL, cached INTEGER NOT NULL,
                 cache_write INTEGER NOT NULL, output INTEGER NOT NULL, seen_ms INTEGER NOT NULL,
                 model TEXT NOT NULL DEFAULT 'unknown', project TEXT NOT NULL DEFAULT '');
             INSERT INTO codex_sessions VALUES ('0199aaaa-bbbb-7ccc-8ddd-eeeeffff0009', 5, 1, 0, 2, 1, 'm', '');",
        )
        .unwrap();
    }
    let (conn, _) = store::open(&dir).unwrap();
    assert!(codex_sessions_since(&conn, "2000-01-01")
        .unwrap()
        .is_empty());
}

/// PM 01M7052H79: `acct-ae88ee5d` (the hash of `/home/user/.claude`) showed on every host as
/// an account with no window. A root with no login is unattributed: new rows carry no account,
/// an old collector's `acct-<sha8>` rows of that root read the same, and the summary lists them
/// once with `account: null`, never as an account.
#[test]
fn a_root_without_a_login_is_unattributed_also_its_old_hash_keyed_rows() {
    let e = env();
    write(
        &e.cfg.join("projects/p/s.jsonl"),
        &claude("req_1", 7, 1, json!({})),
    );
    let (conn, _) = run_at(&e, NOW);
    let hash = roots(std::slice::from_ref(&e.cfg), None)[0].hash.clone();
    let accts: Vec<String> = conn
        .prepare("SELECT account FROM buckets")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(accts, [UNATTRIBUTED]);
    // the same bucket as an old collector wrote it, keyed by the root's hash
    conn.execute(
        "INSERT INTO buckets SELECT day, source, 'acct-' || ?1, model, project, speed,
                input, output, cw5m, cw1h, read, requests FROM buckets",
        [&hash],
    )
    .unwrap();
    let rows = rows_since(&conn, "2000-01-01").unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.account == UNATTRIBUTED), "{rows:?}");
    let v = crate::usage::summary::build(&rows, &[], "host-1a2b3c4d", NOW, &Default::default());
    crate::usage::summary::validate(&v).unwrap();
    let days = v["days"].as_array().unwrap();
    assert_eq!(days.len(), 1, "one unattributed line, summed");
    assert_eq!(days[0]["account"], Value::Null);
    assert_eq!(days[0]["input"], 14);
    assert!(!v.to_string().contains(&format!("acct-{hash}")));
    // an account row of another root is left as is
    conn.execute(
        "UPDATE buckets SET account = 'acct-337c98de' WHERE account = 'acct-' || ?1",
        [&hash],
    )
    .unwrap();
    let rows = rows_since(&conn, "2000-01-01").unwrap();
    assert!(rows.iter().any(|r| r.account == "acct-337c98de"));
}

fn request_accounts(conn: &Connection) -> Vec<(String, String)> {
    let mut st = conn
        .prepare("SELECT request_id, account FROM requests ORDER BY request_id")
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn bucket_accounts(conn: &Connection) -> Vec<(String, i64, i64)> {
    let mut st = conn
        .prepare("SELECT account, input, requests FROM buckets ORDER BY account")
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// Timeline says A until t1, then B. A request an hour before t1 stays on A; one an hour
/// after lands on B. The day bucket uses that same account. With no timeline both stay on
/// the account logged in at collect time, and a row already stored keeps its account.
#[test]
fn requests_follow_the_login_timeline_across_a_relogin() {
    let hour = 3_600_000;
    let t1 = NOW - 2 * hour;
    let before = t1 - hour;
    let after = t1 + hour;
    let lines = format!(
        "{}{}",
        claude("req_before", 10, 1, json!({"timestamp": iso(before)})),
        claude("req_after", 20, 1, json!({"timestamp": iso(after)})),
    );

    // no timeline: both rows take the account logged in now (the old rule)
    let e = env();
    write(&e.cfg.join("projects/p/s.jsonl"), &lines);
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let mut rs = roots(std::slice::from_ref(&e.cfg), Some(&e.codex));
    rs[0].account = Some("acct-bbbbbbbb".into());
    collect(&mut conn, &rs, &[], NOW).unwrap();
    assert_eq!(
        request_accounts(&conn),
        vec![
            ("req_after".into(), "acct-bbbbbbbb".into()),
            ("req_before".into(), "acct-bbbbbbbb".into()),
        ]
    );

    // timeline: A until t1, then B
    let e = env();
    let path = e.cfg.join("projects/p/s.jsonl");
    write(&path, &lines);
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let mut rs = roots(std::slice::from_ref(&e.cfg), Some(&e.codex));
    rs[0].account = Some("acct-bbbbbbbb".into());
    let usage = e._tmp.path().join("usage-live");
    crate::usage::logins::observe(&usage, &rs[0].hash, "acct-aaaaaaaa", t1 - 10 * hour).unwrap();
    crate::usage::logins::observe(&usage, &rs[0].hash, "acct-bbbbbbbb", t1).unwrap();
    let logins =
        std::fs::read_to_string(usage.join(format!("logins-{}.json", rs[0].hash))).unwrap();
    assert!(!logins.contains('@'), "{logins}");
    collect_with_logins(&mut conn, &rs, &[], NOW, Some(&usage)).unwrap();
    assert_eq!(
        request_accounts(&conn),
        vec![
            ("req_after".into(), "acct-bbbbbbbb".into()),
            ("req_before".into(), "acct-aaaaaaaa".into()),
        ]
    );
    assert_eq!(
        bucket_accounts(&conn),
        vec![
            ("acct-aaaaaaaa".into(), 10, 1),
            ("acct-bbbbbbbb".into(), 20, 1),
        ]
    );

    // already stored: a reread, under a timeline that would now call both A, keeps each row's
    // account. The grown tokens land on that same bucket (proves the file was read again).
    std::fs::remove_file(usage.join(format!("logins-{}.json", rs[0].hash))).unwrap();
    crate::usage::logins::observe(&usage, &rs[0].hash, "acct-aaaaaaaa", t1 - 10 * hour).unwrap();
    let rewritten = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\"input_tokens\":10", "\"input_tokens\":15");
    std::fs::write(&path, rewritten).unwrap();
    collect_with_logins(&mut conn, &rs, &[], NOW, Some(&usage)).unwrap();
    assert_eq!(
        request_accounts(&conn),
        vec![
            ("req_after".into(), "acct-bbbbbbbb".into()),
            ("req_before".into(), "acct-aaaaaaaa".into()),
        ]
    );
    assert_eq!(
        bucket_accounts(&conn),
        vec![
            ("acct-aaaaaaaa".into(), 15, 1),
            ("acct-bbbbbbbb".into(), 20, 1),
        ]
    );
}

/// Review g1 s0: right after a re-login A -> B, A's snapshot naming the root is still fresh and
/// wins `root_alias`. collect must observe the login (B), not that alias: no A entry is
/// appended after B, and a request made after the switch stays B's. Logged out: the stored
/// timeline is still applied.
#[test]
fn collect_observes_the_login_not_a_fresh_snapshot_of_the_previous_account() {
    let hour = 3_600_000;
    let t1 = NOW - 2 * hour;
    let lines = claude("req_after", 20, 1, json!({"timestamp": iso(t1 + hour)}));
    let e = env();
    write(&e.cfg.join("projects/p/s.jsonl"), &lines);
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let mut rs = roots(std::slice::from_ref(&e.cfg), Some(&e.codex));
    rs[0].account = Some("acct-bbbbbbbb".into());
    let hash = rs[0].hash.clone();
    let usage = e._tmp.path().join("usage-live");
    crate::usage::logins::observe(&usage, &hash, "acct-aaaaaaaa", t1 - 10 * hour).unwrap();
    crate::usage::logins::observe(&usage, &hash, "acct-bbbbbbbb", t1).unwrap();
    let a_snap = Snapshot {
        alias: "acct-aaaaaaaa".into(),
        org: None,
        org_id: None,
        email: None,
        root: Some(hash.clone()),
        auth_state: None,
        identity_tier: None,
        observed_at_ms: None,
        written_at_ms: NOW - 60_000,
        five_hour: None,
        seven_day: None,
        seen_sessions: Vec::new(),
    };
    collect_with_logins(
        &mut conn,
        &rs,
        std::slice::from_ref(&a_snap),
        NOW,
        Some(&usage),
    )
    .unwrap();
    let t = crate::usage::logins::read(&usage, &hash).unwrap();
    assert_eq!(t.alias_at(NOW), Some("acct-bbbbbbbb"));
    assert_eq!(
        request_accounts(&conn),
        vec![("req_after".into(), "acct-bbbbbbbb".into())]
    );

    // logged out now: the stored timeline still attributes, nothing is appended
    let e = env();
    write(&e.cfg.join("projects/p/s.jsonl"), &lines);
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let mut rs = roots(std::slice::from_ref(&e.cfg), Some(&e.codex));
    rs[0].account = None;
    let hash = rs[0].hash.clone();
    let usage = e._tmp.path().join("usage-live");
    crate::usage::logins::observe(&usage, &hash, "acct-aaaaaaaa", t1 - 10 * hour).unwrap();
    crate::usage::logins::observe(&usage, &hash, "acct-bbbbbbbb", t1).unwrap();
    let before = std::fs::read(usage.join(format!("logins-{hash}.json"))).unwrap();
    collect_with_logins(&mut conn, &rs, &[], NOW, Some(&usage)).unwrap();
    assert_eq!(
        std::fs::read(usage.join(format!("logins-{hash}.json"))).unwrap(),
        before
    );
    assert_eq!(
        request_accounts(&conn),
        vec![("req_after".into(), "acct-bbbbbbbb".into())]
    );
}

/// One root, two sessions in the same hour. Session A is pinned to B; session B is not,
/// so the login timeline (A) still owns it. A's subagent transcript is filed under the pin.
#[test]
fn a_pinned_session_and_its_subagent_split_from_the_login_timeline() {
    let hour = 3_600_000;
    let ts = NOW - hour;
    let line = |rid: &str, input: u64| claude(rid, input, 1, json!({"timestamp": iso(ts)}));
    let e = env();
    write(&e.cfg.join("projects/p/sess-a.jsonl"), &line("req_a", 10));
    write(&e.cfg.join("projects/p/sess-b.jsonl"), &line("req_b", 20));
    write(
        &e.cfg.join("projects/p/sess-a/subagents/agent-1.jsonl"),
        &line("req_sub", 7),
    );
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let mut rs = roots(std::slice::from_ref(&e.cfg), Some(&e.codex));
    rs[0].account = Some("acct-aaaaaaaa".into());
    let usage = e._tmp.path().join("usage-live");
    crate::usage::logins::observe(&usage, &rs[0].hash, "acct-aaaaaaaa", ts - 10 * hour).unwrap();
    crate::usage::logins::pin_session(&usage, &rs[0].hash, "sess-a", "acct-bbbbbbbb", ts).unwrap();
    collect_with_logins(&mut conn, &rs, &[], NOW, Some(&usage)).unwrap();
    assert_eq!(
        request_accounts(&conn),
        vec![
            ("req_a".into(), "acct-bbbbbbbb".into()),
            ("req_b".into(), "acct-aaaaaaaa".into()),
            ("req_sub".into(), "acct-bbbbbbbb".into()),
        ]
    );
    assert_eq!(
        bucket_accounts(&conn),
        vec![
            ("acct-aaaaaaaa".into(), 20, 1),
            ("acct-bbbbbbbb".into(), 17, 2),
        ]
    );
}

/// A token lane without an override alias is pinned unattributed (hangar 01M77KXH): its
/// requests carry no account, while an unpinned session on the same root keeps the login's.
#[test]
fn an_unattributed_pin_files_the_session_under_no_account() {
    let hour = 3_600_000;
    let ts = NOW - hour;
    let line = |rid: &str, input: u64| claude(rid, input, 1, json!({"timestamp": iso(ts)}));
    let e = env();
    write(
        &e.cfg.join("projects/p/sess-tok.jsonl"),
        &line("req_tok", 10),
    );
    write(
        &e.cfg.join("projects/p/sess-login.jsonl"),
        &line("req_login", 20),
    );
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let mut rs = roots(std::slice::from_ref(&e.cfg), Some(&e.codex));
    rs[0].account = Some("acct-aaaaaaaa".into());
    let usage = e._tmp.path().join("usage-live");
    crate::usage::logins::observe(&usage, &rs[0].hash, "acct-aaaaaaaa", ts - 10 * hour).unwrap();
    crate::usage::logins::pin_session(
        &usage,
        &rs[0].hash,
        "sess-tok",
        crate::usage::logins::PIN_UNATTRIBUTED,
        ts,
    )
    .unwrap();
    collect_with_logins(&mut conn, &rs, &[], NOW, Some(&usage)).unwrap();
    assert_eq!(
        request_accounts(&conn),
        vec![
            ("req_login".into(), "acct-aaaaaaaa".into()),
            ("req_tok".into(), UNATTRIBUTED.into()),
        ]
    );
}

fn request_sessions(conn: &Connection) -> Vec<(String, Option<String>)> {
    let mut st = conn
        .prepare("SELECT request_id, session FROM requests ORDER BY request_id")
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// New Claude rows store the transcript session id (subagent → parent). A row that
/// already existed with session NULL keeps NULL after a later collect / token bump.
#[test]
fn new_requests_store_session_and_old_null_rows_stay_null() {
    let ts = NOW - 3_600_000;
    let line = |rid: &str, input: u64| claude(rid, input, 1, json!({"timestamp": iso(ts)}));
    let e = env();
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    // a pre-existing row (as if collected before the session column shipped)
    conn.execute(
        "INSERT INTO requests
         (request_id, day, source, account, model, project, speed,
          input, output, cw5m, cw1h, read, seen_ms, session)
         VALUES ('req_old', '2026-11-03', 'claude', 'acct-aaaaaaaa', 'claude-opus-5-5',
                 'repo', 'standard', 5, 1, 0, 0, 0, ?1, NULL)",
        [ts],
    )
    .unwrap();
    write(&e.cfg.join("projects/p/sess-a.jsonl"), &line("req_a", 10));
    write(&e.cfg.join("projects/p/sess-b.jsonl"), &line("req_b", 20));
    write(
        &e.cfg.join("projects/p/sess-a/subagents/agent-1.jsonl"),
        &line("req_sub", 7),
    );
    // bump the old row's tokens so collect updates it in place
    append(&e.cfg.join("projects/p/sess-b.jsonl"), &line("req_old", 9));
    let rs = roots(std::slice::from_ref(&e.cfg), None);
    collect(&mut conn, &rs, &[], NOW).unwrap();
    assert_eq!(
        request_sessions(&conn),
        vec![
            ("req_a".into(), Some("sess-a".into())),
            ("req_b".into(), Some("sess-b".into())),
            ("req_old".into(), None),
            ("req_sub".into(), Some("sess-a".into())),
        ]
    );
    let input: i64 = conn
        .query_row(
            "SELECT input FROM requests WHERE request_id = 'req_old'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(input, 9, "token bump kept the same row");
}

/// A transcript stem outside the session grammar (e.g. `foo.bar`) is stored as NULL.
/// Collect still succeeds; the good session is exported; the bad stem is absent.
#[test]
fn unusable_transcript_stem_stores_null_and_is_absent_from_sessions_export() {
    let ts = NOW - 3_600_000;
    let line = |rid: &str, input: u64| claude(rid, input, 1, json!({"timestamp": iso(ts)}));
    let e = env();
    write(
        &e.cfg.join("projects/p/sess-good.jsonl"),
        &line("req_good", 10),
    );
    write(
        &e.cfg.join("projects/p/foo.bar.jsonl"),
        &line("req_bad", 20),
    );
    let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
    let rs = roots(std::slice::from_ref(&e.cfg), None);
    collect(&mut conn, &rs, &[], NOW).unwrap();
    assert_eq!(
        request_sessions(&conn),
        vec![
            ("req_bad".into(), None),
            ("req_good".into(), Some("sess-good".into())),
        ]
    );
    let host = crate::usage::summary::host_alias("test-host");
    let v = crate::usage::sessions_export::build(&conn, &host, NOW).unwrap();
    crate::usage::sessions_export::validate(&v).unwrap();
    let rows = v["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["session"], "sess-good");
    let text = v.to_string();
    assert!(!text.contains("foo.bar"), "bad stem leaked: {text}");
}

#[cfg(unix)]
#[test]
fn collect_config_dir_symlink_yields_same_rows_as_direct() {
    use std::os::unix::fs::symlink;
    let e = env();
    let real = e._tmp.path().join("real");
    write(
        &real.join("projects/p/s.jsonl"),
        &recent_claude("req_cfglink", 70, 7),
    );
    let direct = e._tmp.path().join("direct");
    write(
        &direct.join("projects/p/s.jsonl"),
        &recent_claude("req_cfglink", 70, 7),
    );
    let link = e._tmp.path().join("link");
    symlink(&real, &link).unwrap();
    assert!(real_dir_chain(&link));
    let count = |dir: &Path| {
        let rs = roots(&[dir.to_path_buf()], None);
        sources(&rs[0]).len()
    };
    assert!(count(&link) > 0);
    assert_eq!(count(&link), count(&real));
    // and the collector reads the same rows through the link as directly
    let rows = |dir: &Path| {
        let e = env();
        let (mut conn, _) = store::open(&store::usage_dir(&e.data)).unwrap();
        let rs = roots(&[dir.to_path_buf()], None);
        collect(&mut conn, &rs, &[], chrono::Utc::now().timestamp_millis()).unwrap();
        totals(&conn)
    };
    assert_eq!(rows(&link), rows(&real));
    assert!(rows(&link).1 > 0);
}

#[cfg(unix)]
#[test]
fn collect_empty_source_names_source_and_reason() {
    use std::os::unix::fs::symlink;
    let e = env();
    // projects is a link: not followed, and the note says so
    let other = e._tmp.path().join("other");
    write(
        &other.join("actual/p/s.jsonl"),
        &recent_claude("req_note", 10, 1),
    );
    let cfg = e._tmp.path().join("cfg2");
    std::fs::create_dir_all(&cfg).unwrap();
    symlink(other.join("actual"), cfg.join("projects")).unwrap();
    let rs = roots(std::slice::from_ref(&cfg), None);
    let (files, note) = sources_diag(&rs[0]);
    assert!(files.is_empty());
    let note = note.unwrap();
    assert!(
        note.contains("Claude") && note.contains("projects"),
        "{note}"
    );
    assert!(note.contains("連結"), "{note}");
    // empty projects dir: says there is no transcript
    let empty = e._tmp.path().join("cfg3");
    std::fs::create_dir_all(empty.join("projects")).unwrap();
    let rs = roots(&[empty], None);
    assert!(sources_diag(&rs[0]).1.unwrap().contains("沒有轉錄檔"));
    // CLI: printed unless --quiet, never on stdout
    let out = collect_cli(&e, &["--claude-dir", cfg.to_str().unwrap()], None);
    let stderr = assert_collect_ok(out);
    assert!(
        stderr.contains("收到 0 列") && stderr.contains("連結"),
        "{stderr}"
    );
}
