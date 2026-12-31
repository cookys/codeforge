//! Registered fleet seat pool: decide whether a token lane's reading may be
//! filed under an alias, from the seat's registration, launch record and the
//! pool/alias table. Never reads a token file (table column 2) and never
//! deserializes `pool_key` (the typed structs below do not declare it).

use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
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
    Adopt { alias: String },
    Conflict,
    Unregistered,
}

/// Whether a token lane's pool is confirmed against its registration and the
/// pool/alias table. First matching rule wins (see [`check_pool`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolCheck {
    Unregistered,
    Mismatch,
    NoTable,
    PoolNotInTable,
    Ok,
}

impl PoolCheck {
    pub fn as_str(self) -> &'static str {
        match self {
            PoolCheck::Unregistered => "unregistered",
            PoolCheck::Mismatch => "mismatch",
            PoolCheck::NoTable => "no_table",
            PoolCheck::PoolNotInTable => "pool_not_in_table",
            PoolCheck::Ok => "ok",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolCheckResult {
    pub check: PoolCheck,
    /// The `pool` string of the seat registration, whatever its kind/decl; `None` when there is no registration.
    pub registered_pool: Option<String>,
    /// `registered_pool` under its canonical name: what the status line shows.
    pub pool_name: Option<String>,
    /// The `acct-[0-9a-f]{8}` aliases the table maps the registered pool to (empty unless the table was read).
    pub aliases: Vec<String>,
}

/// Where the pool/alias table lives: `env_value` when set and non-empty, else
/// `$HOME/.config/hangar/seat-pool-alias.tsv`. Pure: callers pass the env value in.
pub fn pool_alias_table_path(env_value: Option<&str>, home: &Path) -> std::path::PathBuf {
    match env_value {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => home.join(".config/hangar/seat-pool-alias.tsv"),
    }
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

/// The table's rows as (pool, column 2, alias): comments, blank and short rows skipped.
fn table_rows(table: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    table.lines().filter_map(|line| {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            return None;
        }
        let mut cols = line.split('\t');
        let (pool, second, third) = (cols.next()?, cols.next()?, cols.next()?);
        Some((pool.trim(), second, third.trim()))
    })
}

/// Old pool names, from the `<old>\t=\t<canonical>` rows.
struct Renames<'a>(HashMap<&'a str, Option<&'a str>>);

impl<'a> Renames<'a> {
    fn new(table: Option<&'a str>) -> Self {
        let mut map: HashMap<&str, Option<&str>> = HashMap::new();
        for (old, second, new) in table.into_iter().flat_map(table_rows) {
            if second != "=" || old.is_empty() || new.is_empty() {
                continue;
            }
            let entry = map.entry(old).or_insert(Some(new));
            if *entry != Some(new) {
                *entry = None;
            }
        }
        Renames(map)
    }

    /// One layer only (no chains). An ambiguous name stays as it is.
    fn canonical<'b>(&self, name: &'b str) -> &'b str
    where
        'a: 'b,
    {
        self.0.get(name).copied().flatten().unwrap_or(name)
    }

    /// The old name points at two different canonical names.
    fn ambiguous(&self, name: &str) -> bool {
        self.0.get(name) == Some(&None)
    }
}

/// The account rows as (canonical pool, alias). Alias rows are not account rows, and
/// column 2 is only compared with `=`: it is never opened or used as a path.
fn account_rows(table: &str) -> impl Iterator<Item = (&str, &str)> {
    let renames = Renames::new(Some(table));
    table_rows(table)
        .filter(|(_, second, _)| *second != "=")
        .map(move |(pool, _, alias)| (renames.canonical(pool), alias))
}

/// Distinct aliases the table maps the canonical `pool` to, in first-seen order.
fn table_aliases_for_pool(table: &str, pool: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (p, alias) in account_rows(table) {
        if p == pool && !alias.is_empty() && !out.iter().any(|a| a == alias) {
            out.push(alias.to_string());
        }
    }
    out
}

/// Distinct canonical pool names the table maps `alias` to.
fn table_pools_for_alias(table: &str, alias: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (p, a) in account_rows(table) {
        if a == alias && !p.is_empty() && !out.iter().any(|x| x == p) {
            out.push(p.to_string());
        }
    }
    out
}

/// The canonical name of the first pool the table lists `alias` under.
pub fn pool_name_for_alias(table: &str, alias: &str) -> Option<String> {
    table_pools_for_alias(table, alias).into_iter().next()
}

pub fn decide(
    env_alias: Option<&str>,
    reg: Option<&Registration>,
    launch_pool: Option<&str>,
    table: Option<&str>,
) -> Decision {
    let renames = Renames::new(table);
    let reg_pool = reg.and_then(|r| r.pool.as_deref());
    let ambiguous = reg_pool
        .into_iter()
        .chain(launch_pool)
        .any(|p| renames.ambiguous(p));
    let reg_pool = reg_pool.map(|p| renames.canonical(p));
    let launch_pool = launch_pool.map(|p| renames.canonical(p));
    if let Some(alias) = env_alias {
        let mut known: Vec<&str> = Vec::new();
        if let Some(r) = reg_pool {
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
        if (reg_pool.is_some() || launch_pool.is_some())
            && (ambiguous || known.iter().any(|k| known.iter().any(|o| o != k)))
        {
            return Decision::Conflict;
        }
        return Decision::Adopt {
            alias: alias.to_string(),
        };
    }
    // Rule A
    let Some(reg) = reg else {
        return Decision::Unregistered;
    };
    if reg.kind.as_deref() != Some("token") || reg.decl.as_deref() != Some("ok") {
        return Decision::Unregistered;
    }
    let Some(pool) = reg_pool else {
        return Decision::Unregistered;
    };
    if ambiguous {
        return Decision::Conflict;
    }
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
    Decision::Adopt { alias }
}

/// Confirm a token lane's pool against its registration, launch record and the
/// pool/alias table. First matching rule wins:
/// 1. no registration with kind=token, decl=ok and a pool -> `unregistered`
/// 2. launch record pool differs from the registered pool -> `mismatch`
/// 3. table cannot be read -> `no_table`
/// 4. table maps the registered pool to no `acct-[0-9a-f]{8}` alias -> `pool_not_in_table`
/// 5. one of the pool's aliases is also listed under another pool, or the env alias or registration
///    `quota_alias` is not one of the pool's aliases -> `mismatch`
/// 6. otherwise -> `ok`. A pool may map to two or more aliases.
///
/// `env_alias` is the raw value, trimmed, `None` when empty: a malformed one matches no alias.
pub fn check_pool(
    env_alias: Option<&str>,
    reg: Option<&Registration>,
    launch_pool: Option<&str>,
    table: Option<&str>,
) -> PoolCheckResult {
    let renames = Renames::new(table);
    let registered_pool = reg.and_then(|r| r.pool.clone());
    let pool_name = registered_pool
        .as_deref()
        .map(|p| renames.canonical(p).to_string());
    let finish = |check: PoolCheck, aliases: Vec<String>| PoolCheckResult {
        check,
        registered_pool: registered_pool.clone(),
        pool_name: pool_name.clone(),
        aliases,
    };
    let Some(reg) = reg else {
        return finish(PoolCheck::Unregistered, Vec::new());
    };
    let Some(pool) = reg.pool.as_deref() else {
        return finish(PoolCheck::Unregistered, Vec::new());
    };
    if reg.kind.as_deref() != Some("token") || reg.decl.as_deref() != Some("ok") {
        return finish(PoolCheck::Unregistered, Vec::new());
    }
    if renames.ambiguous(pool) || launch_pool.is_some_and(|l| renames.ambiguous(l)) {
        return finish(PoolCheck::Mismatch, Vec::new());
    }
    let pool = renames.canonical(pool);
    if let Some(l) = launch_pool {
        if renames.canonical(l) != pool {
            return finish(PoolCheck::Mismatch, Vec::new());
        }
    }
    let Some(table) = table else {
        return finish(PoolCheck::NoTable, Vec::new());
    };
    let aliases: Vec<String> = table_aliases_for_pool(table, pool)
        .into_iter()
        .filter(|a| is_acct_alias(a))
        .collect();
    if aliases.is_empty() {
        return finish(PoolCheck::PoolNotInTable, Vec::new());
    }
    // an account the table also gives to another pool confirms neither
    if aliases
        .iter()
        .any(|a| table_pools_for_alias(table, a).len() > 1)
    {
        return finish(PoolCheck::Mismatch, aliases);
    }
    if env_alias.is_some_and(|a| !aliases.iter().any(|x| x == a)) {
        return finish(PoolCheck::Mismatch, aliases);
    }
    if reg
        .quota_alias
        .as_deref()
        .is_some_and(|qa| !aliases.iter().any(|x| x == qa))
    {
        return finish(PoolCheck::Mismatch, aliases);
    }
    finish(PoolCheck::Ok, aliases)
}

fn read_table(table_path: Option<&Path>) -> Option<String> {
    // the table may be a symlink (the label lookup follows it too); records may not
    table_path
        .and_then(|p| std::fs::canonicalize(p).ok())
        .and_then(|p| read_capped(&p, TABLE_CAP))
        .and_then(|b| String::from_utf8(b).ok())
}

pub fn check_from_disk(
    env_alias: Option<&str>,
    home: &Path,
    seat: Option<&str>,
    table_path: Option<&Path>,
) -> PoolCheckResult {
    let (reg, launch) = match seat {
        Some(s) if valid_seat(s) => (load_registration(home, s), load_launch_pool(home, s)),
        _ => (None, None),
    };
    check_pool(
        env_alias,
        reg.as_ref(),
        launch.as_deref(),
        read_table(table_path).as_deref(),
    )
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
    decide(
        env_alias,
        reg.as_ref(),
        launch.as_deref(),
        read_table(table_path).as_deref(),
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
            }
        );
        assert_eq!(
            decide(Some("acct-11111111"), None, None, Some(TABLE)),
            Decision::Adopt {
                alias: "acct-11111111".into(),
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
    #[test]
    fn check_pool_first_match_wins() {
        let ok = reg(Some("pool-a"), Some("token"), Some("ok"), None);
        assert_eq!(
            check_pool(None, Some(&ok), None, Some(TABLE)).check,
            PoolCheck::Ok
        );
        assert_eq!(
            check_pool(None, None, None, Some(TABLE)).check,
            PoolCheck::Unregistered
        );
        // launch mismatch beats a missing table
        assert_eq!(
            check_pool(None, Some(&ok), Some("pool-b"), None).check,
            PoolCheck::Mismatch
        );
        assert_eq!(
            check_pool(None, Some(&ok), None, None).check,
            PoolCheck::NoTable
        );
        let other = reg(Some("pool-x"), Some("token"), Some("ok"), None);
        assert_eq!(
            check_pool(None, Some(&other), None, Some(TABLE)).check,
            PoolCheck::PoolNotInTable
        );
        assert_eq!(
            check_pool(Some("acct-22222222"), Some(&ok), None, Some(TABLE)).check,
            PoolCheck::Mismatch
        );
        let qa_bad = reg(
            Some("pool-a"),
            Some("token"),
            Some("ok"),
            Some("acct-22222222"),
        );
        assert_eq!(
            check_pool(None, Some(&qa_bad), None, Some(TABLE)).check,
            PoolCheck::Mismatch
        );
        let r = check_pool(None, Some(&ok), None, Some(TABLE));
        assert_eq!(r.registered_pool.as_deref(), Some("pool-a"));
        assert_eq!(r.aliases, vec!["acct-11111111".to_string()]);
        // a registration of another kind still reports its pool, but is unregistered
        let login = reg(Some("pool-a"), Some("login"), Some("ok"), None);
        let r = check_pool(None, Some(&login), None, Some(TABLE));
        assert_eq!(r.check, PoolCheck::Unregistered);
        assert_eq!(r.registered_pool.as_deref(), Some("pool-a"));
    }
    #[test]
    fn table_path_env_set_empty_and_unset() {
        let home = Path::new("/home/t");
        assert_eq!(
            pool_alias_table_path(Some("/tmp/t.tsv"), home),
            Path::new("/tmp/t.tsv")
        );
        let def = home.join(".config/hangar/seat-pool-alias.tsv");
        assert_eq!(pool_alias_table_path(Some(""), home), def);
        assert_eq!(pool_alias_table_path(None, home), def);
    }
}
