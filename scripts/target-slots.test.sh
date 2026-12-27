#!/usr/bin/env bash
# The two fixed build slots (scripts/lib/target-dir.sh): the warm slot (used last) is preferred,
# held under an flock for the caller's whole life (a second caller only takes the other slot
# when the warm one is busy, never compiles into the same slot), the two slots are never cleaned
# by this repo, and a future manual cleanup of anything must pass codeforge_slot_prunable first
# (real directory, not a symlink, owned by the current account).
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

# 2. Default pick with no history: slot-1. Release the lock afterwards so later cases start with
#    both slots free.
CODEFORGE_PICKED_SLOT=
codeforge_lock_target_slot "$root"
[ "$CODEFORGE_PICKED_SLOT" = "$a" ] || fail "expected slot-1 on a fresh root, got $CODEFORGE_PICKED_SLOT"
[ -f "$a/.lock" ] || fail "lock file missing"
[ -f "$a/.stamp" ] || fail "stamp missing after pick"
exec 9>&-

# 3. Warm slot is sticky: slot-1 just used → next pick is slot-1 again (not a ping-pong), so the
#    next run reuses the same incremental artifacts.
picked=
picked=$(
  CODEFORGE_PICKED_SLOT=
  codeforge_lock_target_slot "$root"
  printf '%s' "$CODEFORGE_PICKED_SLOT"
)
[ "$picked" = "$a" ] || fail "expected the warm slot-1 again, got $picked"

# 4. A held slot is skipped: hold the warm slot-1 from another process, the pick must land on
#    slot-2 ("被佔用才用另一個").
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

# 5. Serialization on the same slot: with both slots held by other processes, a waiter queues on
#    the warm slot and only proceeds after its holder releases. Stamps are pinned so the warm
#    slot is slot-2 (production shape: the waiter itself holds nothing while queuing).
touch -d '2026-01-01 00:00:01' "$a/.stamp"
touch -d '2026-01-01 00:00:02' "$b/.stamp"
events="$T/events"
: >"$events"
(
  exec 9>"$b/.lock"
  flock 9
  printf 'acquire-a\n' >>"$events"
  sleep 1
  printf 'release-a\n' >>"$events"
  flock -u 9
) & p1=$!
(
  exec 8>"$a/.lock"
  flock 8
  sleep 3
) & pc=$!
for _ in $(seq 1 100); do flock -n "$b/.lock" -c true 2>/dev/null || break; sleep 0.05; done
(
  CODEFORGE_PICKED_SLOT=
  # shellcheck disable=SC2030  # the timeout is meant to apply only inside this waiter
  export CODEFORGE_LOCK_TIMEOUT=10
  codeforge_lock_target_slot "$root"
  printf 'acquire-b\n' >>"$events"
) & p2=$!
wait "$p1"
wait "$p2"
kill "$pc" 2>/dev/null
wait "$pc" 2>/dev/null || :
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

# 7. The two slots are never cleaned by this repo: whatever a run leaves in the OTHER slot
#    survives every pick (no deletion exists in the pick path). Stamps pinned so the warm slot
#    is slot-1; the contents planted in slot-2 must still be there afterwards.
touch -d '2026-01-01 00:00:02' "$a/.stamp"
touch -d '2026-01-01 00:00:01' "$b/.stamp"
mkdir -p "$b/keep"
printf x >"$b/keep/f"
picked=
picked=$(
  CODEFORGE_PICKED_SLOT=
  codeforge_lock_target_slot "$root"
  printf '%s' "$CODEFORGE_PICKED_SLOT"
)
[ "$picked" = "$a" ] || fail "expected the warm slot-1, got $picked"
[ -e "$b/keep/f" ] || fail "the other slot's contents did not survive a plain pick"

# 8. codeforge_slot_prunable — deletion-safety checks for a FUTURE manual cleanup.
#    8a. A real directory owned by this account passes (uid injected for testability).
codeforge_slot_prunable "$a" "$(id -u)" 2>/dev/null || fail "prunable rejected a plain owned dir"
#    8b. Counter-example: not a directory.
rc=0
codeforge_slot_prunable "$T/nosuch" 2>"$T/e1" || rc=$?
[ "$rc" != 0 ] || fail "prunable accepted a missing path"
grep -q "not a directory" "$T/e1" || fail "no reason for a missing path: $(cat "$T/e1")"
#    8c. Counter-example: a symlink (to a real, owned directory).
ln -s "$a" "$T/link"
rc=0
codeforge_slot_prunable "$T/link" 2>"$T/e2" || rc=$?
[ "$rc" != 0 ] || fail "prunable accepted a symlink"
grep -q "is a symlink" "$T/e2" || fail "no reason for a symlink: $(cat "$T/e2")"
#    8d. Counter-example: owned by another account (injected uid, no root needed).
rc=0
codeforge_slot_prunable "$a" 99999 2>"$T/e3" || rc=$?
[ "$rc" != 0 ] || fail "prunable accepted a foreign-owned path"
grep -q "not owned by uid 99999" "$T/e3" || fail "no reason for a foreign owner: $(cat "$T/e3")"

echo "target-slots.test: ok"
