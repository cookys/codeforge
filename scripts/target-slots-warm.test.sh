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

build_via_gate() { # <proj-dir>: one check-all-shaped run — fresh shell, pick through the gate
                   # helper, build, run the binary, and print both outputs
  (
    set -euo pipefail
    # shellcheck source-path=SCRIPTDIR/..
    # shellcheck disable=SC1091  # the sourced lib is not passed to shellcheck on the command line
    . "$here/lib/target-dir.sh"
    CODEFORGE_PICKED_SLOT=
    codeforge_lock_target_slot "$root"
    CARGO_TARGET_DIR="$CODEFORGE_PICKED_SLOT"
    export CARGO_TARGET_DIR
    cd "$1"
    cargo build --offline 2>&1
    "$CARGO_TARGET_DIR/debug/slot-warm-probe"
    printf '\npicked=%s\n' "$CODEFORGE_PICKED_SLOT"
  )
}

out1=$(build_via_gate "$proj")
slot1="$root/slot-1"
grep -q "picked=$slot1" <<<"$out1" || fail "first run did not pick slot-1: $out1"
grep -q "Compiling slot-warm-probe" <<<"$out1" || fail "first run did not compile the probe: $out1"
[ -f "$slot1/.stamp" ] || fail "first run did not stamp its slot"
grep -q '^ok$' <<<"$out1" || fail "first run's binary printed the wrong message: $out1"

out2=$(build_via_gate "$proj")
grep -q "picked=$slot1" <<<"$out2" || fail "second run did not stay on the warm slot-1: $out2"
grep -q "Finished" <<<"$out2" || fail "second run did not finish: $out2"
if grep -q "Compiling" <<<"$out2"; then
  fail "second run recompiled instead of reusing the warm slot's artifacts: $out2"
fi
grep -q '^ok$' <<<"$out2" || fail "second run's binary printed the wrong message: $out2"

# 3. Incremental correctness across different trees: a second tree with the SAME crate name at a
#    DIFFERENT path, sharing the slot, must get its own binary (fingerprints key on the source
#    path, so tree B's build recompiles instead of reusing tree A's stale artifacts) and that
#    binary must print tree B's message.
proj2="$T/proj2"
mkdir -p "$proj2/src"
cp "$proj/Cargo.toml" "$proj2/Cargo.toml"
printf 'fn main() { println!("from-proj2"); }\n' >"$proj2/src/main.rs"
out3=$(build_via_gate "$proj2")
grep -q "picked=$slot1" <<<"$out3" || fail "tree B did not stay on the warm slot-1: $out3"
grep -q "Compiling slot-warm-probe" <<<"$out3" || fail "tree B reused tree A's artifacts: $out3"
grep -q '^from-proj2$' <<<"$out3" || fail "tree B ran tree A's binary: $out3"

# And the artifacts really live in the slot (the first run's output survived into the second).
[ -d "$slot1/debug" ] || fail "build artifacts not found in the slot"

echo "target-slots-warm.test: ok"
