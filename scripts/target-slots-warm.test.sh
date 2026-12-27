#!/usr/bin/env bash
# The warm-slot rule must pay for real: the same source tree built twice against the slots must
# reuse the first build's artifacts on the second run (cargo prints no "Compiling"), not merely
# pick the same slot name. Each run is a fresh shell shaped like check-all's (pick via the gate
# helper, then build with CARGO_TARGET_DIR at the picked slot). Uses a throwaway cargo project
# (no dependencies, offline) in a temp dir. Sections 4-5 are moved from feat/build-slots-1228
# (the not-merged ping-pong+clean design): the no-clean invariant and the classic-./target
# consumer fallback, reshaped for the warm-slot design.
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

# 4. Moved from feat/build-slots-1228 (the not-merged ping-pong+clean design; behavior common to
#    both): there that version refuses to clean a slot whose artifact fingerprint no longer
#    verifies; here nothing ever cleans, so the same safety property is asserted directly — a
#    warm slot left TRUNCATED (an interrupted build wiped its debug/ tree) is neither cleaned nor
#    skipped by the next run: it stays the warm pick, cargo rebuilds in place, and the stale
#    leftovers survive.
rm -rf "$slot1/debug"
echo stale >"$slot1/stale-output"
out4=$(build_via_gate "$proj")
grep -q "picked=$slot1" <<<"$out4" || fail "damaged-slot run did not stay on the warm slot-1: $out4"
grep -q "Compiling slot-warm-probe" <<<"$out4" || fail "damaged warm slot did not rebuild: $out4"
grep -q '^ok$' <<<"$out4" || fail "rebuilt binary printed the wrong message: $out4"
[ -e "$slot1/stale-output" ] \
  || fail "the run cleaned the warm slot's stale leftovers (nothing in this repo deletes)"

# 5. Moved from feat/build-slots-1228 (consumer contract, common to both): no
#    CODEFORGE_TARGET_ROOT and no fallback base → the slot root is empty and the consumer builds
#    in the classic <clone>/target; with a base present, the slot root lives under
#    <base>/codeforge-targets. One check-all-shaped run proves the fallback really builds.
fallback=$(
  set -euo pipefail
  unset CODEFORGE_TARGET_ROOT
  # shellcheck source-path=SCRIPTDIR/..
  # shellcheck disable=SC1091  # the sourced lib is not passed to shellcheck on the command line
  . "$here/lib/target-dir.sh"
  CODEFORGE_TARGET_FALLBACK_BASE="$T/nosuchbase"
  export CODEFORGE_TARGET_FALLBACK_BASE
  root_out="$(codeforge_slot_root)"
  [ -z "$root_out" ] || { echo "expected an empty slot root, got: $root_out" >&2; exit 1; }
  cd "$proj"
  CARGO_TARGET_DIR="$PWD/target" # check-all's else branch: the classic per-clone ./target
  export CARGO_TARGET_DIR
  cargo build --offline 2>&1
  ./target/debug/slot-warm-probe
)
grep -q '^ok$' <<<"$fallback" || fail "classic ./target fallback build broken: $fallback"
[ -f "$proj/target/debug/slot-warm-probe" ] || fail "fallback build did not land in <clone>/target"
[ ! -e "$T/nosuchbase" ] || fail "the missing fallback base got created"
fb_root=$(
  set -euo pipefail
  unset CODEFORGE_TARGET_ROOT
  # shellcheck source-path=SCRIPTDIR/..
  # shellcheck disable=SC1091  # the sourced lib is not passed to shellcheck on the command line
  . "$here/lib/target-dir.sh"
  mkdir -p "$T/fb"
  CODEFORGE_TARGET_FALLBACK_BASE="$T/fb"
  export CODEFORGE_TARGET_FALLBACK_BASE
  codeforge_slot_root
)
[ "$fb_root" = "$T/fb/codeforge-targets" ] || fail "fallback base mapping changed: $fb_root"

echo "target-slots-warm.test: ok"
