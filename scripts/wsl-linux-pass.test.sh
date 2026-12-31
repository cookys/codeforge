#!/usr/bin/env bash
# The WSL Linux pass must build under the same two-slot discipline as the host pass: it locks
# one of the two fixed slots of the WSL-side slot root (codeforge_slot_root) and builds there —
# never in a third, unguarded directory like the retired $HOME/.cache/codeforge-check-target
# (terra P2, fleet 01MATGZHJN91GVPFBB61XX0R4Q). Runs the pass script in a sandbox with a stub
# cargo: no WSL, no real cargo, no writes outside the temp dirs.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
fail() { echo "FAIL: $*" >&2; exit 1; }
repo=$(cd "$here/.." && pwd)
target_before=absent
[ ! -e "$repo/target" ] || target_before=present

# check-all routes the Linux pass through the lib script and assigns no hardcoded target dir
# (mentions in comments are fine; only an actual assignment resurrects the third directory)
grep -q 'scripts/lib/wsl-linux-pass.sh' "$here/check-all.sh" \
  || fail "check-all.sh does not run scripts/lib/wsl-linux-pass.sh"
if grep -v '^\s*#' "$here/check-all.sh" "$here/lib/wsl-linux-pass.sh" \
  | grep -q 'codeforge-check-target'; then
  fail "the WSL pass still hardcodes the unguarded codeforge-check-target directory"
fi

T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT

# a stub cargo that records the CARGO_TARGET_DIR it ran with and succeeds
mkdir -p "$T/bin"
cat >"$T/bin/cargo" <<EOF
#!/usr/bin/env bash
printf 'target=%s\n' "\${CARGO_TARGET_DIR-<unset>}" >>"$T/cargo-envs"
EOF
chmod +x "$T/bin/cargo"
PATH="$T/bin:$PATH"
export PATH

# The pass runs in a copy of scripts/: without a slot root it creates <clone>/target, and an empty
# target/ left in the real clone failed package-target-root.test.sh on the next check-all run.
clone="$T/clone"
mkdir -p "$clone"
cp -R "$here" "$clone/scripts"

run_pass() { # <fallback-base> [target-root] — run the pass, print its stderr
  local base="$1" root="${2:-}" out
  out="$(
    cd "$clone"
    env CODEFORGE_TARGET_ROOT="$root" \
      CODEFORGE_TARGET_FALLBACK_BASE="$base" \
      bash "$clone/scripts/lib/wsl-linux-pass.sh" 2>&1 >/dev/null
  )"
  printf '%s\n' "$out"
}

assert_envs() { # <expected-target> — both stub cargo runs (clippy, test) used that target dir
  [ "$(grep -c 'target=' "$T/cargo-envs")" -eq 2 ] \
    || fail "expected two stub cargo runs (clippy, test): $(cat "$T/cargo-envs")"
  grep -q "target=$1" "$T/cargo-envs" \
    || fail "the pass did not build in $1: $(cat "$T/cargo-envs")"
}

# 1. With a slot root the pass locks a slot and builds there.
out=$(run_pass "$T/nonexistent-base" "$T/root")
[ -f "$T/root/slot-1/.stamp" ] || fail "the pass did not stamp slot-1 of the given root: $out"
assert_envs "$T/root/slot-1"
if grep -q "no slot root" <<<"$out"; then
  fail "the pass claimed no slot root although CODEFORGE_TARGET_ROOT was set: $out"
fi

# 2. The lock is real: with slot-1 held by another run, the pass takes slot-2.
(
  # shellcheck disable=SC1091  # the sourced lib is not passed to shellcheck on the command line
  . "$here/lib/target-dir.sh"
  codeforge_lock_target_slot "$T/root"
  [ "$CODEFORGE_PICKED_SLOT" = "$T/root/slot-1" ] || fail "precondition: holding slot-1"
  : >"$T/cargo-envs"
  run_pass "$T/nonexistent-base" "$T/root" >/dev/null
  assert_envs "$T/root/slot-2"
)

# 3. With no slot root anywhere the pass says so and builds in the per-clone ./target — the
#    documented per-clone fallback, not a third shared directory.
: >"$T/cargo-envs"
out=$(run_pass "$T/nonexistent-base")
grep -q "no slot root" <<<"$out" || fail "the pass was silent about having no slot root: $out"
assert_envs "$clone/target"
[ "$target_before" = present ] || [ ! -e "$repo/target" ] \
  || fail "the test left a target/ dir in the real clone: $repo/target"

echo "wsl-linux-pass.test.sh: ok"
