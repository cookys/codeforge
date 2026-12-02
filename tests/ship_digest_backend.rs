//! B123 (PM 01M8TEABVW4X): the L2 ledger header must name its digest backend.
//! Runs `codeforge ship --dry-run` with no LLM engines on PATH and no API key,
//! so the ledger provably comes from rule-based passthrough; the envelope's
//! provenance must say `digest_backend: "passthrough"`. Sandbox HOME/CF dir
//! only — the real `~/.codeforge` and `~/.config/mnemos.env` are never touched.

use std::io::Write;
use std::process::Command;

fn today() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

#[test]
fn dry_run_envelope_names_digest_backend() {
    let tmp = tempfile::TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    let cf = tmp.path().join("cf");
    for d in [&home, &proj, &cf] {
        std::fs::create_dir_all(d).unwrap();
    }

    // One active L1 lesson created today → the digest chain actually runs
    // (every engine fails to spawn on the stripped PATH) instead of the
    // empty-store early return.
    let concepts = cf.join("store/concepts");
    std::fs::create_dir_all(&concepts).unwrap();
    let date = today();
    let mut f = std::fs::File::create(concepts.join("b123-probe.md")).unwrap();
    write!(
        f,
        "---\ntype: concept\ntopic: b123-probe\ncreated: {date}\nupdated: {date}\nsources: []\nlinks: []\nrefs: 0\nlast_ref: null\nstrength: 1.0\nstatus: active\norigin: dev\n---\n\n# probe\n\nbody\n"
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_codeforge"))
        .args(["ship", "--dry-run"])
        .current_dir(&proj)
        .env("HOME", &home)
        .env("CODEFORGE_DIR", &cf)
        .env("PATH", "/nonexistent") // no claude/agy/codex, no git
        .env_remove("ANTHROPIC_API_KEY")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "ship --dry-run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("envelope is not JSON ({e}): {stdout}"));
    assert_eq!(
        v["payload"]["provenance"]["digest_backend"], "passthrough",
        "provenance must name the digest backend"
    );
    assert!(
        !v["payload"]["lessons"]
            .as_array()
            .expect("lessons array")
            .is_empty(),
        "fixture lesson should be selected for today"
    );
}
