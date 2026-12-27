#!/usr/bin/env bash
# The warm-slot rule must pay for real: the same source tree built twice against the slots must
# reuse the first build's artifacts on the second run (cargo prints no "Compiling"), not merely
# pick the same slot name. Each run is a fresh shell shaped like check-all's (pick via the gate
# helper, then build with CARGO_TARGET_DIR at the picked slot). Uses a throwaway cargo project
# (no dependencies, offline) in a temp dir.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
command -v cargo >/dev/null 2>&1 || { echo "cargo not on PATH — run this through check-all" >&2; exit 1; }
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
root="$T/slot-root"
proj="$T/proj"
mkdir -p "$proj/src"
printf '[package]\nname = "slot-warm-probe"\nversion = "0.1.0"\nedition = "2021"\n' >"$proj/Cargo.toml"
printf 'fn main() { println!("ok"); }\n' >"$proj/src/main.rs"

build_via_gate() { # one check-all-shaped run: fresh shell, pick through the gate helper, build
  (
    set -euo pipefail
    # shellcheck source-path=SCRIPTDIR/..
    # shellcheck disable=SC1091  # the sourced lib is not passed to shellcheck on the command line
    . "$here/lib/target-dir.sh"
    CODEFORGE_PICKED_SLOT=
    codeforge_lock_target_slot "$root"
    CARGO_TARGET_DIR="$CODEFORGE_PICKED_SLOT"
    export CARGO_TARGET_DIR
    cd "$proj"
    cargo build --offline 2>&1
    printf '\npicked=%s\n' "$CODEFORGE_PICKED_SLOT"
  )
}

out1=$(build_via_gate)
slot1="$root/slot-1"
grep -q "picked=$slot1" <<<"$out1" || fail "first run did not pick slot-1: $out1"
grep -q "Compiling slot-warm-probe" <<<"$out1" || fail "first run did not compile the probe: $out1"
[ -f "$slot1/.stamp" ] || fail "first run did not stamp its slot"

out2=$(build_via_gate)
grep -q "picked=$slot1" <<<"$out2" || fail "second run did not stay on the warm slot-1: $out2"
grep -q "Finished" <<<"$out2" || fail "second run did not finish: $out2"
if grep -q "Compiling" <<<"$out2"; then
  fail "second run recompiled instead of reusing the warm slot's artifacts: $out2"
fi

# And the artifacts really live in the slot (the first run's output survived into the second).
[ -d "$slot1/debug" ] || fail "build artifacts not found in the slot"

echo "target-slots-warm.test: ok"
