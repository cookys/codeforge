//! Registered fleet seat pool: decide whether a token lane's reading may be
//! filed under an alias, from the seat's registration, launch record and the
//! pool/alias table. Never reads a token file (table column 2) and never
//! deserializes `pool_key` (the typed structs below do not declare it).

use serde::Deserialize;
use serde_json::Value;
use std::io::Read as _;
use std::path::Path;

const RECORD_CAP: u64 = 64 * 1024;
const TABLE_CAP: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registration {
    pub pool: Option<String>,
    pub quota_alias: Option<String>,
    pub kind: Option<String>,
    pub decl: Option<String>,
    pub written_at_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Adopt { alias: String, verified: bool },
    Conflict,
    Unregistered,
}

fn valid_seat(seat: &str) -> bool {
    !seat.is_empty() && !seat.contains('/') && !seat.contains('\\') && !seat.contains("..")
}

fn vstr(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

#[derive(Deserialize)]
struct RawRegistration {
    #[serde(default)]
    pool: Option<Value>,
    #[serde(default)]
    quota_alias: Option<Value>,
    #[serde(default)]
    kind: Option<Value>,
    #[serde(default)]
    decl: Option<Value>,
    #[serde(default)]
    written_at_ms: Option<Value>,
    #[serde(default)]
    registered_by: Option<Value>,
}

#[derive(Deserialize)]
struct RawLaunch {
    #[serde(default)]
    pool: Option<Value>,
}

fn read_capped(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let file = crate::usage::quota::open_no_follow(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() || meta.len() > cap {
        return None;
    }
    let mut buf = Vec::new();
    file.take(cap + 1).read_to_end(&mut buf).ok()?;
    (buf.len() as u64 <= cap).then_some(buf)
}

fn parse_registration(bytes: &[u8]) -> Option<Registration> {
    let raw: RawRegistration = serde_json::from_slice(bytes).ok()?;
    if vstr(raw.registered_by.as_ref()).as_deref() == Some("courier-derived") {
        return None;
    }
    Some(Registration {
        pool: vstr(raw.pool.as_ref()),
        quota_alias: vstr(raw.quota_alias.as_ref()),
        kind: vstr(raw.kind.as_ref()),
        decl: vstr(raw.decl.as_ref()),
        written_at_ms: raw.written_at_ms.as_ref().and_then(Value::as_i64),
    })
}

fn load_registration(home: &Path, seat: &str) -> Option<Registration> {
    if !valid_seat(seat) {
        return None;
    }
    let base = home.join(".local/state/fleet");
    let courier = read_capped(
        &base.join("seat-pool-courier").join(format!("{seat}.json")),
        RECORD_CAP,
    )
    .and_then(|b| parse_registration(&b));
    let plain = read_capped(
        &base.join("seat-pool").join(format!("{seat}.json")),
        RECORD_CAP,
    )
    .and_then(|b| parse_registration(&b));
    match (courier, plain) {
        (Some(c), Some(p)) => {
            // larger written_at_ms wins; missing sorts below any value; tie -> courier
            let newer = match (c.written_at_ms, p.written_at_ms) {
                (Some(a), Some(b)) => a >= b,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => true,
            };
            if newer {
                Some(c)
            } else {
                Some(p)
            }
        }
        (Some(c), None) => Some(c),
        (None, Some(p)) => Some(p),
        (None, None) => None,
    }
}

fn load_launch_pool(home: &Path, seat: &str) -> Option<String> {
    if !valid_seat(seat) {
        return None;
    }
    let path = home
        .join(".local/state/fleet/seat-launch-records")
        .join(format!("{seat}.json"));
    let raw: RawLaunch = serde_json::from_slice(&read_capped(&path, RECORD_CAP)?).ok()?;
    vstr(raw.pool.as_ref())
}

fn is_acct_alias(s: &str) -> bool {
    let Some(hex) = s.strip_prefix("acct-") else {
        return false;
    };
    hex.len() == 8 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Distinct aliases the table maps `pool` to, in first-seen order. Column 2 is
/// never looked at (not even read as a path). Rows need >= 3 TSV columns.
fn table_aliases_for_pool(table: &str, pool: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in table.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let (Some(p), _, Some(alias)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        let (p, alias) = (p.trim(), alias.trim());
        if p == pool && !alias.is_empty() && !out.iter().any(|a| a == alias) {
            out.push(alias.to_string());
        }
    }
    out
}

/// Distinct pool names the table maps `alias` to.
fn table_pools_for_alias(table: &str, alias: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in table.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let (Some(p), _, Some(a)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        let (p, a) = (p.trim(), a.trim());
        if a == alias && !p.is_empty() && !out.iter().any(|x| x == p) {
            out.push(p.to_string());
        }
    }
    out
}

pub fn decide(
    env_alias: Option<&str>,
    reg: Option<&Registration>,
    launch_pool: Option<&str>,
    table: Option<&str>,
) -> Decision {
    if let Some(alias) = env_alias {
        let mut known: Vec<&str> = Vec::new();
        if let Some(r) = reg.and_then(|r| r.pool.as_deref()) {
            known.push(r);
        }
        if let Some(l) = launch_pool {
            known.push(l);
        }
        let table_pools: Vec<String> = table
            .map(|t| table_pools_for_alias(t, alias))
            .unwrap_or_default();
        for p in &table_pools {
            known.push(p);
        }
        if (reg.and_then(|r| r.pool.as_deref()).is_some() || launch_pool.is_some())
            && known.iter().any(|k| known.iter().any(|o| o != k))
        {
            return Decision::Conflict;
        }
        let verified = {
            let has_reg_pool = reg.is_some_and(|r| {
                r.kind.as_deref() == Some("token")
                    && r.decl.as_deref() == Some("ok")
                    && r.pool.is_some()
            });
            has_reg_pool || launch_pool.is_some()
        } && {
            // A table that lists a pool but never maps it to this alias does not verify it.
            let mut pools: Vec<&str> = Vec::new();
            if let Some(p) = reg.and_then(|r| r.pool.as_deref()) {
                pools.push(p);
            }
            if let Some(p) = launch_pool {
                if !pools.contains(&p) {
                    pools.push(p);
                }
            }
            pools.iter().all(|p| match table {
                Some(t) => {
                    let mapped = table_aliases_for_pool(t, p);
                    mapped.is_empty() || mapped.iter().any(|a| a == alias)
                }
                None => true,
            })
        };
        return Decision::Adopt {
            alias: alias.to_string(),
            verified,
        };
    }
    // Rule A
    let Some(reg) = reg else {
        return Decision::Unregistered;
    };
    if reg.kind.as_deref() != Some("token") || reg.decl.as_deref() != Some("ok") {
        return Decision::Unregistered;
    }
    let Some(pool) = reg.pool.as_deref() else {
        return Decision::Unregistered;
    };
    if let Some(l) = launch_pool {
        if l != pool {
            return Decision::Conflict;
        }
    }
    let Some(table) = table else {
        return Decision::Unregistered;
    };
    let aliases: Vec<String> = table_aliases_for_pool(table, pool)
        .into_iter()
        .filter(|a| is_acct_alias(a))
        .collect();
    if aliases.len() >= 2 {
        return Decision::Conflict;
    }
    let Some(alias) = aliases.into_iter().next() else {
        return Decision::Unregistered;
    };
    if let Some(qa) = reg.quota_alias.as_deref() {
        if qa != alias {
            return Decision::Conflict;
        }
    }
    Decision::Adopt {
        alias,
        verified: true,
    }
}

pub fn decide_from_disk(
    env_alias: Option<&str>,
    home: &Path,
    seat: Option<&str>,
    table_path: Option<&Path>,
) -> Decision {
    let (reg, launch) = match seat {
        Some(s) if valid_seat(s) => (load_registration(home, s), load_launch_pool(home, s)),
        _ => (None, None),
    };
    // the table may be a symlink (the label lookup follows it too); records may not
    let table_text: Option<String> = table_path
        .and_then(|p| std::fs::canonicalize(p).ok())
        .and_then(|p| read_capped(&p, TABLE_CAP))
        .and_then(|b| String::from_utf8(b).ok());
    decide(
        env_alias,
        reg.as_ref(),
        launch.as_deref(),
        table_text.as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg(
        pool: Option<&str>,
        kind: Option<&str>,
        decl: Option<&str>,
        qa: Option<&str>,
    ) -> Registration {
        Registration {
            pool: pool.map(str::to_string),
            quota_alias: qa.map(str::to_string),
            kind: kind.map(str::to_string),
            decl: decl.map(str::to_string),
            written_at_ms: Some(100),
        }
    }
    const TABLE: &str = "# comment\n\npool-a\tSECRET_TOKEN_PATH\tacct-11111111\npool-a\t/other\tacct-11111111\npool-b\tx\tacct-22222222\n";
    fn write(home: &Path, rel: &str, content: &str) {
        let p = home.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    #[test]
    fn rule_a_all_conditions_adopt() {
        assert_eq!(
            decide(
                None,
                Some(&reg(
                    Some("pool-a"),
                    Some("token"),
                    Some("ok"),
                    Some("acct-11111111")
                )),
                Some("pool-a"),
                Some(TABLE)
            ),
            Decision::Adopt {
                alias: "acct-11111111".into(),
                verified: true
            }
        );
        assert_eq!(
            decide(
                None,
                Some(&reg(Some("pool-a"), Some("token"), Some("ok"), None)),
                None,
                Some(TABLE)
            ),
            Decision::Adopt {
                alias: "acct-11111111".into(),
                verified: true
            }
        );
    }
    #[test]
    fn rule_a_failures_unregistered() {
        assert_eq!(
            decide(None, None, None, Some(TABLE)),
            Decision::Unregistered
        );
        assert_eq!(
            decide(
                None,
                Some(&reg(Some("pool-a"), Some("login"), Some("ok"), None)),
                None,
                Some(TABLE)
            ),
            Decision::Unregistered
        );
        assert_eq!(
            decide(
                None,
                Some(&reg(Some("pool-a"), Some("token"), Some("bad"), None)),
                None,
                Some(TABLE)
            ),
            Decision::Unregistered
        );
        assert_eq!(
            decide(
                None,
                Some(&reg(None, Some("token"), Some("ok"), None)),
                None,
                Some(TABLE)
            ),
            Decision::Unregistered
        );
        assert_eq!(
            decide(
                None,
                Some(&reg(Some("pool-a"), Some("token"), Some("ok"), None)),
                None,
                None
            ),
            Decision::Unregistered
        );
        assert_eq!(
            decide(
                None,
                Some(&reg(Some("pool-x"), Some("token"), Some("ok"), None)),
                None,
                Some(TABLE)
            ),
            Decision::Unregistered
        );
    }
    #[test]
    fn rule_a_conflicts() {
        let ok = reg(Some("pool-a"), Some("token"), Some("ok"), None);
        assert_eq!(
            decide(None, Some(&ok), Some("pool-b"), Some(TABLE)),
            Decision::Conflict
        );
        let two = "pool-a\tx\tacct-11111111\npool-a\ty\tacct-22222222\n";
        assert_eq!(decide(None, Some(&ok), None, Some(two)), Decision::Conflict);
        let qa_bad = reg(
            Some("pool-a"),
            Some("token"),
            Some("ok"),
            Some("acct-22222222"),
        );
        assert_eq!(
            decide(None, Some(&qa_bad), None, Some(TABLE)),
            Decision::Conflict
        );
    }
    #[test]
    fn rule_b_adopt_and_conflict_and_missing() {
        let ok = reg(Some("pool-a"), Some("token"), Some("ok"), None);
        assert_eq!(
            decide(
                Some("acct-11111111"),
                Some(&ok),
                Some("pool-a"),
                Some(TABLE)
            ),
            Decision::Adopt {
                alias: "acct-11111111".into(),
                verified: true
            }
        );
        assert_eq!(
            decide(
                Some("acct-11111111"),
                Some(&ok),
                Some("pool-b"),
                Some(TABLE)
            ),
            Decision::Conflict
        );
        // table gives pool-a for alias, reg says pool-b -> conflict
        assert_eq!(
            decide(
                Some("acct-11111111"),
                Some(&reg(Some("pool-b"), None, None, None)),
                None,
                Some(TABLE)
            ),
            Decision::Conflict
        );
        // missing reg/table never conflict
        assert_eq!(
            decide(Some("acct-11111111"), None, None, None),
            Decision::Adopt {
                alias: "acct-11111111".into(),
                verified: false
            }
        );
        assert_eq!(
            decide(Some("acct-11111111"), None, None, Some(TABLE)),
            Decision::Adopt {
                alias: "acct-11111111".into(),
                verified: false
            }
        );
    }
    #[test]
    fn disk_courier_derived_ignored_and_newer_wins_tie_courier() {
        let home = tempfile::tempdir().unwrap();
        write(
            home.path(),
            ".local/state/fleet/seat-pool-courier/s1.json",
            r#"{"pool":"pool-c","kind":"token","decl":"ok","written_at_ms":200,"registered_by":"courier-derived","pool_key":"SECRET"}"#,
        );
        write(
            home.path(),
            ".local/state/fleet/seat-pool/s1.json",
            r#"{"pool":"pool-a","kind":"token","decl":"ok","written_at_ms":100}"#,
        );
        let t = home.path().join("t.tsv");
        std::fs::write(&t, TABLE).unwrap();
        assert_eq!(
            decide_from_disk(None, home.path(), Some("s1"), Some(&t)),
            Decision::Adopt {
                alias: "acct-11111111".into(),
                verified: true
            }
        );
        // newer plain wins
        write(
            home.path(),
            ".local/state/fleet/seat-pool-courier/s1.json",
            r#"{"pool":"pool-a","kind":"token","decl":"ok","written_at_ms":50}"#,
        );
        write(
            home.path(),
            ".local/state/fleet/seat-pool/s1.json",
            r#"{"pool":"pool-b","kind":"token","decl":"ok","written_at_ms":100}"#,
        );
        assert_eq!(
            decide_from_disk(None, home.path(), Some("s1"), Some(&t)),
            Decision::Adopt {
                alias: "acct-22222222".into(),
                verified: true
            }
        );
        // tie -> courier
        write(
            home.path(),
            ".local/state/fleet/seat-pool-courier/s1.json",
            r#"{"pool":"pool-a","kind":"token","decl":"ok","written_at_ms":100}"#,
        );
        assert_eq!(
            decide_from_disk(None, home.path(), Some("s1"), Some(&t)),
            Decision::Adopt {
                alias: "acct-11111111".into(),
                verified: true
            }
        );
    }
    #[test]
    fn wrong_typed_field_is_missing_not_failure() {
        let home = tempfile::tempdir().unwrap();
        write(
            home.path(),
            ".local/state/fleet/seat-pool/s1.json",
            r#"{"pool":123,"kind":"token","decl":"ok","written_at_ms":"100"}"#,
        );
        assert_eq!(
            decide_from_disk(None, home.path(), Some("s1"), None),
            Decision::Unregistered
        );
        write(
            home.path(),
            ".local/state/fleet/seat-pool/s1.json",
            r#"{"pool":"pool-a","kind":42,"decl":"ok"}"#,
        );
        assert_eq!(
            decide_from_disk(None, home.path(), Some("s1"), None),
            Decision::Unregistered
        );
    }
    #[test]
    fn bad_seat_and_launch_conflict() {
        for bad in ["", "a/b", "a\\b", "a..b"] {
            assert_eq!(
                decide_from_disk(None, Path::new("/nonexistent"), Some(bad), None),
                Decision::Unregistered
            );
        }
        let home = tempfile::tempdir().unwrap();
        write(
            home.path(),
            ".local/state/fleet/seat-pool/s1.json",
            r#"{"pool":"pool-a","kind":"token","decl":"ok"}"#,
        );
        write(
            home.path(),
            ".local/state/fleet/seat-launch-records/s1.json",
            r#"{"pool":"pool-b"}"#,
        );
        assert_eq!(
            decide_from_disk(None, home.path(), Some("s1"), None),
            Decision::Conflict
        );
    }
}
