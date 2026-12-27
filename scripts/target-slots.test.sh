#!/usr/bin/env bash
# The two fixed build slots (scripts/lib/target-dir.sh): pick is least-recently-used first, the
# picked slot is held under an flock for the caller's whole life (a second caller takes the other
# slot or waits, never compiles into the same slot), and the old-round prune deletes ONLY the
# other fixed slot's contents — and only when CODEFORGE_TARGET_PRUNE=1 (off by default: nothing
# is deleted in a default run).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source-path=SCRIPTDIR/..
# shellcheck disable=SC1091  # the sourced lib is not passed to shellcheck on the command line
. "$here/lib/target-dir.sh"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
root="$T/slot-root"
a="$root/slot-1"
b="$root/slot-2"

# 1. Fixed slots: exactly two, stable paths.
[ "$(codeforge_slot_dir "$root" 1)" = "$a" ] || fail "slot-1 path moved"
[ "$(codeforge_slot_dir "$root" 2)" = "$b" ] || fail "slot-2 path moved"
[ "$(codeforge_slot_root "$root")" = "$root" ] || fail "slot root with explicit root"

# 2. Default pick with no history: slot-1 (both stamps 0 → first). Release the lock afterwards so
#    later cases start with both slots free.
CODEFORGE_PICKED_SLOT=
codeforge_lock_target_slot "$root"
[ "$CODEFORGE_PICKED_SLOT" = "$a" ] || fail "expected slot-1 on a fresh root, got $CODEFORGE_PICKED_SLOT"
[ -f "$a/.lock" ] || fail "lock file missing"
[ -f "$a/.stamp" ] || fail "stamp missing after pick"
exec 9>&-

# 3. LRU ping-pong: slot-1 just used → next pick is slot-2 (in a fresh shell).
picked=
picked=$(
  CODEFORGE_PICKED_SLOT=
  codeforge_lock_target_slot "$root"
  printf '%s' "$CODEFORGE_PICKED_SLOT"
)
[ "$picked" = "$b" ] || fail "expected slot-2 next (LRU), got $picked"

# 4. A held slot is skipped: hold slot-1 from another process, the pick must land on slot-2.
(
  exec 9>"$a/.lock"
  flock 9
  sleep 5
) & hp=$!
for _ in $(seq 1 100); do flock -n "$a/.lock" -c true 2>/dev/null || break; sleep 0.05; done
picked=
picked=$(
  CODEFORGE_PICKED_SLOT=
  codeforge_lock_target_slot "$root"
  printf '%s' "$CODEFORGE_PICKED_SLOT"
)
[ "$picked" = "$b" ] || fail "expected the free slot-2 while slot-1 was held, got $picked"
kill "$hp" 2>/dev/null
wait "$hp" 2>/dev/null || :

# 5. Serialization on the same slot: with slot-2 held too, a waiter queues on the LRU slot and
#    only proceeds after the holder releases.
events="$T/events"
: >"$events"
(
  exec 9>"$a/.lock"
  flock 9
  printf 'acquire-a\n' >>"$events"
  sleep 1
  printf 'release-a\n' >>"$events"
  flock -u 9
) & p1=$!
for _ in $(seq 1 100); do flock -n "$a/.lock" -c true 2>/dev/null || break; sleep 0.05; done
(
  exec 8>"$b/.lock"
  flock -n 8 # hold slot-2 so the pick below finds both slots busy and queues on slot-1
  CODEFORGE_PICKED_SLOT=
  # shellcheck disable=SC2030  # the timeout is meant to apply only inside this waiter
  export CODEFORGE_LOCK_TIMEOUT=10
  codeforge_lock_target_slot "$root"
  printf 'acquire-b\n' >>"$events"
) & p2=$!
wait "$p1"
wait "$p2"
la=$(grep -n acquire-a "$events" | cut -d: -f1)
ra=$(grep -n release-a "$events" | cut -d: -f1)
lb=$(grep -n acquire-b "$events" | cut -d: -f1)
{ [ "$la" -lt "$ra" ] && [ "$ra" -lt "$lb" ]; } \
  || fail "callers did not serialize (events: $(tr '\n' ' ' <"$events"))"

# 6. Both slots held + CODEFORGE_LOCK_TIMEOUT=1 → clear failure, not a hang.
(
  exec 9>"$a/.lock"; flock 9
  exec 8>"$b/.lock"; flock 8
  sleep 3
) & hp2=$!
for _ in $(seq 1 100); do flock -n "$a/.lock" -c true 2>/dev/null || break; sleep 0.05; done
rc=0
(
  # shellcheck disable=SC2031  # consumed inside this waiter only
  export CODEFORGE_LOCK_TIMEOUT=1
  CODEFORGE_PICKED_SLOT=
  codeforge_lock_target_slot "$root"
) 2>"$T/timeout-err" || rc=$?
[ "$rc" != 0 ] || fail "waiter with a 1s timeout succeeded while both slots were held"
grep -q "build slots" "$T/timeout-err" || fail "timeout error not clear: $(cat "$T/timeout-err")"
kill "$hp2" 2>/dev/null
wait "$hp2" 2>/dev/null || :

# 7. Prune is OFF by default: nothing is deleted.
mkdir -p "$a/keep" "$b/keep"
printf x >"$a/keep/f"
printf x >"$b/keep/f"
CODEFORGE_PICKED_SLOT="$a" CODEFORGE_SLOT_ROOT="$root" codeforge_prune_other_slot
if [ ! -e "$b/keep/f" ]; then fail "prune deleted without CODEFORGE_TARGET_PRUNE=1 (off by default)"; fi

# 8. Prune on: the used slot survives, the other slot's contents go, .lock/.stamp stay.
CODEFORGE_TARGET_PRUNE=1 CODEFORGE_PICKED_SLOT="$a" CODEFORGE_SLOT_ROOT="$root" \
  codeforge_prune_other_slot
[ -e "$a/keep/f" ] || fail "prune deleted from the used slot"
if [ -e "$b/keep" ]; then fail "prune left the old round's contents in place"; fi
[ -f "$b/.lock" ] && [ -f "$b/.stamp" ] || fail "prune dropped .lock/.stamp"
[ -e "$b" ] || fail "prune removed the slot dir itself"

# 9. Prune skips a slot whose lock is held (never force-deletes a running round).
mkdir -p "$b/keep2"
printf x >"$b/keep2/f"
(
  exec 9>"$b/.lock"
  flock 9
  CODEFORGE_TARGET_PRUNE=1 CODEFORGE_PICKED_SLOT="$a" CODEFORGE_SLOT_ROOT="$root" \
    codeforge_prune_other_slot
  [ -e "$b/keep2/f" ] || fail "prune deleted a locked slot"
)
[ -e "$b/keep2/f" ] || fail "prune did not skip a locked slot"

# 10. Prune never touches anything outside the two fixed slots (<clone>/target case).
clone_target="$T/clone-target"
mkdir -p "$clone_target/debug"
printf x >"$clone_target/debug/f"
CODEFORGE_TARGET_PRUNE=1 CODEFORGE_PICKED_SLOT="$clone_target" CODEFORGE_SLOT_ROOT="$clone_target" \
  codeforge_prune_other_slot
[ -e "$clone_target/debug/f" ] || fail "prune touched a non-slot path (<clone>/target)"

echo "target-slots.test: ok"
