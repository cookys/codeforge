//! When did the Claude Code process that runs this statusline start?
//!
//! Evidence for the quota session gate: a resumed conversation keeps its old transcript (so the
//! transcript's birth time is old) while the process itself began after a login change. Linux only
//! (`/proc`); anywhere else, or when no ancestor looks like Claude Code, there is no evidence.

use std::path::Path;

/// Ancestors examined above the statusline process.
const MAX_ANCESTORS: usize = 8;

/// Shells and wrappers spawned per statusline call: their start time is "now", never evidence.
const WRAPPERS: &[&str] = &[
    "sh", "bash", "dash", "zsh", "fish", "ash", "env", "timeout", "nice", "setsid", "script",
    "tmux", "sudo", "xargs", "stdbuf",
];

/// `2.1.354`-style names: digits separated by dots, at least two parts.
fn is_version_name(s: &str) -> bool {
    let mut parts = 0;
    for p in s.split('.') {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        parts += 1;
    }
    parts >= 2
}

fn base(s: &str) -> &str {
    s.rsplit('/').next().unwrap_or(s)
}

/// (ppid, starttime in clock ticks since boot) from `<root>/<pid>/stat`. The command name may
/// hold spaces or parentheses, so fields count from the last `)`.
fn stat_of(root: &Path, pid: u32) -> Option<(u32, u64)> {
    let text = std::fs::read_to_string(root.join(pid.to_string()).join("stat")).ok()?;
    let rest = &text[text.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    // f[0] = state (field 3), f[1] = ppid (field 4), f[19] = starttime (field 22)
    Some((f.get(1)?.parse().ok()?, f.get(19)?.parse().ok()?))
}

fn is_claude(root: &Path, pid: u32) -> bool {
    let dir = root.join(pid.to_string());
    let comm = std::fs::read_to_string(dir.join("comm")).unwrap_or_default();
    let comm = comm.trim();
    if WRAPPERS.contains(&comm) {
        return false;
    }
    if comm == "claude" || is_version_name(comm) {
        return true;
    }
    let exe_is = std::fs::read_link(dir.join("exe"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .is_some_and(|n| n == "claude");
    let argv0_is = std::fs::read(dir.join("cmdline"))
        .ok()
        .and_then(|b| b.split(|c| *c == 0).next().map(|a| a.to_vec()))
        .is_some_and(|a| base(&String::from_utf8_lossy(&a)) == "claude");
    exe_is || argv0_is
}

/// Start time (epoch ms) of the nearest ancestor of `from_pid` that is Claude Code, read from the
/// `/proc` tree at `root`. `clk_tck` is the kernel's clock ticks per second. Precision is one
/// tick plus the whole second of `btime`.
pub fn claude_start_ms_at(root: &Path, from_pid: u32, clk_tck: u64) -> Option<i64> {
    if clk_tck == 0 {
        return None;
    }
    let btime: i64 = std::fs::read_to_string(root.join("stat"))
        .ok()?
        .lines()
        .find_map(|l| l.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()?;
    let mut pid = stat_of(root, from_pid)?.0;
    for _ in 0..MAX_ANCESTORS {
        if pid <= 1 {
            return None;
        }
        let (ppid, ticks) = stat_of(root, pid)?;
        if is_claude(root, pid) {
            return Some(btime * 1000 + (ticks * 1000 / clk_tck) as i64);
        }
        pid = ppid;
    }
    None
}

/// Script hosts a status line may be piped through (autopilot's tee is a node script). Node names
/// its main thread `MainThread`.
const SCRIPT_HOSTS: &[&str] = &["node", "MainThread"];

/// Does the Claude Code process that spawned `from_pid` have a non-empty `name` in its environment?
///
/// Claude Code strips the token variable from what it spawns (status line, hooks), so the child
/// alone cannot tell a token seat from a login seat. Only **presence** is answered: the value is
/// never returned, logged or stored. Only shells, wrappers and script hosts may stand between; any
/// other program (a test runner, another tool) means Claude Code did not spawn this for itself, and
/// there is no evidence (`None`), as when the environment cannot be read.
pub fn claude_env_present_at(root: &Path, from_pid: u32, name: &str) -> Option<bool> {
    let mut pid = stat_of(root, from_pid)?.0;
    for _ in 0..MAX_ANCESTORS {
        if pid <= 1 {
            return None;
        }
        let dir = root.join(pid.to_string());
        if is_claude(root, pid) {
            let env = std::fs::read(dir.join("environ")).ok()?;
            return Some(env.split(|b| *b == 0).any(|kv| {
                kv.strip_prefix(name.as_bytes())
                    .and_then(|r| r.strip_prefix(b"="))
                    .is_some_and(|v| !v.is_empty())
            }));
        }
        let comm = std::fs::read_to_string(dir.join("comm")).ok()?;
        let comm = comm.trim();
        if !WRAPPERS.contains(&comm) && !SCRIPT_HOSTS.contains(&comm) {
            return None;
        }
        pid = stat_of(root, pid)?.0;
    }
    None
}

/// [`claude_env_present_at`] for the running process; `None` off Linux.
pub fn claude_env_present(name: &str) -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        claude_env_present_at(Path::new("/proc"), std::process::id(), name)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = name;
        None
    }
}

/// The running process's own answer (`/proc`, `sysconf(_SC_CLK_TCK)`); `None` off Linux.
pub fn claude_start_ms() -> Option<i64> {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: sysconf has no preconditions
        let tck = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let tck = if tck > 0 { tck as u64 } else { 100 };
        claude_start_ms_at(Path::new("/proc"), std::process::id(), tck)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One fake process: pid, ppid, comm, starttime ticks.
    fn proc(root: &Path, pid: u32, ppid: u32, comm: &str, ticks: u64) {
        let d = root.join(pid.to_string());
        std::fs::create_dir_all(&d).unwrap();
        // fields 3..22: state ppid + 17 fillers + starttime
        let mut f = vec!["S".to_string(), ppid.to_string()];
        f.extend((0..17).map(|_| "0".to_string()));
        f.push(ticks.to_string());
        std::fs::write(d.join("stat"), format!("{pid} ({comm}) {}\n", f.join(" "))).unwrap();
        std::fs::write(d.join("comm"), format!("{comm}\n")).unwrap();
    }

    fn tree() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("stat"), "cpu 1 2 3\nbtime 1000\n").unwrap();
        t
    }

    // T7: a Claude process whose comm is a version string is recognised
    #[test]
    fn a_version_string_comm_is_claude() {
        let t = tree();
        proc(t.path(), 100, 1, "2.1.354", 5000);
        proc(t.path(), 200, 100, "sh", 9000);
        proc(t.path(), 300, 200, "codeforge", 9001);
        assert_eq!(claude_start_ms_at(t.path(), 300, 100), Some(1_050_000));
    }

    #[test]
    fn comm_claude_and_exe_or_argv0_claude_are_recognised() {
        let t = tree();
        proc(t.path(), 100, 1, "claude", 100);
        proc(t.path(), 300, 100, "codeforge", 900);
        assert_eq!(claude_start_ms_at(t.path(), 300, 100), Some(1_001_000));
        let t = tree();
        proc(t.path(), 100, 1, "MainThread", 200);
        std::fs::write(
            t.path().join("100/cmdline"),
            b"/home/u/.local/bin/claude\0--x\0",
        )
        .unwrap();
        proc(t.path(), 300, 100, "codeforge", 900);
        assert_eq!(claude_start_ms_at(t.path(), 300, 100), Some(1_002_000));
    }

    // the nearest Claude wins; wrappers between are skipped
    #[test]
    fn the_nearest_claude_ancestor_wins() {
        let t = tree();
        proc(t.path(), 50, 1, "claude", 10);
        proc(t.path(), 100, 50, "2.1.354", 5000);
        proc(t.path(), 200, 100, "bash", 9000);
        proc(t.path(), 300, 200, "codeforge", 9001);
        assert_eq!(claude_start_ms_at(t.path(), 300, 100), Some(1_050_000));
    }

    // T8: only shells and wrappers above us: no evidence
    #[test]
    fn only_shells_means_no_evidence() {
        let t = tree();
        proc(t.path(), 100, 1, "bash", 5000);
        proc(t.path(), 200, 100, "node", 9000);
        proc(t.path(), 300, 200, "sh", 9001);
        proc(t.path(), 400, 300, "codeforge", 9002);
        assert_eq!(claude_start_ms_at(t.path(), 400, 100), None);
    }

    const VAR: &str = "CLAUDE_CODE_OAUTH_TOKEN";

    fn env(root: &Path, pid: u32, bytes: &[u8]) {
        std::fs::write(root.join(pid.to_string()).join("environ"), bytes).unwrap();
    }

    // fleet 01MB2TY1: the main process has the variable, the shell and this process do not
    #[test]
    fn the_spawning_claudes_variable_is_seen_through_shells_and_node() {
        let t = tree();
        proc(t.path(), 100, 1, "claude", 1);
        env(t.path(), 100, b"A=1\0CLAUDE_CODE_OAUTH_TOKEN=x\0");
        proc(t.path(), 200, 100, "sh", 2);
        env(t.path(), 200, b"A=1\0");
        proc(t.path(), 250, 200, "node", 3);
        proc(t.path(), 300, 250, "codeforge", 4);
        assert_eq!(claude_env_present_at(t.path(), 300, VAR), Some(true));
    }

    #[test]
    fn a_claude_without_it_or_with_an_empty_or_longer_name_is_a_plain_no() {
        for e in [
            &b"A=1\0"[..],
            b"CLAUDE_CODE_OAUTH_TOKEN=\0",
            b"CLAUDE_CODE_OAUTH_TOKEN_FILE=x\0",
            b"XCLAUDE_CODE_OAUTH_TOKEN=x\0",
        ] {
            let t = tree();
            proc(t.path(), 50, 1, "claude", 1);
            env(t.path(), 50, b"CLAUDE_CODE_OAUTH_TOKEN=outer\0");
            // the nearest Claude is the one asked, never the one above it
            proc(t.path(), 100, 50, "2.1.354", 1);
            env(t.path(), 100, e);
            proc(t.path(), 300, 100, "codeforge", 4);
            assert_eq!(claude_env_present_at(t.path(), 300, VAR), Some(false));
        }
    }

    #[test]
    fn another_program_between_or_an_unreadable_environment_is_no_evidence() {
        let t = tree();
        proc(t.path(), 100, 1, "claude", 1);
        env(t.path(), 100, b"CLAUDE_CODE_OAUTH_TOKEN=x\0");
        proc(t.path(), 200, 100, "cargo", 2);
        proc(t.path(), 300, 200, "codeforge", 4);
        assert_eq!(claude_env_present_at(t.path(), 300, VAR), None);
        let t = tree();
        proc(t.path(), 100, 1, "claude", 1);
        proc(t.path(), 300, 100, "codeforge", 4);
        assert_eq!(claude_env_present_at(t.path(), 300, VAR), None);
    }

    #[test]
    fn a_comm_with_parens_and_spaces_still_parses() {
        let t = tree();
        proc(t.path(), 100, 1, "2.1.354", 5000);
        proc(t.path(), 300, 100, "a) b (c", 9000);
        assert_eq!(claude_start_ms_at(t.path(), 300, 100), Some(1_050_000));
    }

    #[test]
    fn the_walk_is_capped_and_a_missing_tree_is_none() {
        let t = tree();
        // claude is the 10th ancestor: out of reach
        proc(t.path(), 11, 1, "claude", 10);
        for i in (2..=10).rev() {
            proc(t.path(), i, i + 1, "bash", 10);
        }
        proc(t.path(), 1000, 2, "codeforge", 10);
        assert_eq!(claude_start_ms_at(t.path(), 1000, 100), None);
        assert_eq!(
            claude_start_ms_at(Path::new("/nonexistent-proc"), 1, 100),
            None
        );
    }
}
