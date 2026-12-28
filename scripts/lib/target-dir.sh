#!/usr/bin/env bash
# Shared by check-all.sh and package.sh: where a clone/worktree builds when CODEFORGE_TARGET_ROOT
# moves cargo output out of the repo (small root disk).
#
# check-all.sh builds into ONE of TWO FIXED SLOTS per host — <root>/slot-1 and <root>/slot-2
# (or the same two under <fallback base>/codeforge-targets) — preferring the WARM slot (the one
# used last, i.e. usually the last successful run) and holding it under an flock on
# <slot>/.lock for the whole gate (codeforge_lock_target_slot): a second check-all only takes
# the other slot when the warm one is busy, so consecutive runs reuse the same slot's
# incremental artifacts instead of rebuilding from scratch. That per-slot mutual exclusion is
# what makes a shared slot safe: the 2026-12-04 stale-fixture failure (a test binary keeping
# the CARGO_MANIFEST_DIR of a removed worktree and reading fixtures from it) came from two
# worktrees writing/reading the same artifacts concurrently. The two slots together are kept
# (~7 GiB, within the 8 GiB budget) and are never cleaned by this repo; for the stale outputs
# OUTSIDE the two slots see scripts/target-slots-stale.sh (report only, deletes nothing).
#
# codeforge_hashed_target_dir (one dir per clone: <root>/<first 12 hex of sha256 of pwd -P>)
# stays for package.sh: it may run alongside check-all from another clone and must not share
# (or queue on) the gate's slots, so it keeps its own per-clone dir.
codeforge_hashed_target_dir() { # [root] (default: $CODEFORGE_TARGET_ROOT)
  printf '%s/%s\n' "${1:-${CODEFORGE_TARGET_ROOT:-}}" "$(pwd -P | sha256sum | cut -c1-12)"
}

# Where to build when CODEFORGE_TARGET_ROOT is unset: if the fallback base exists
# (CODEFORGE_TARGET_FALLBACK_BASE, default /fast/seats-twgame/tmp), the same hashed dir under
# <base>/codeforge-targets so ./target never grows on a small root disk; when the base does not
# exist, the classic <clone>/target. Prints the path; callers mkdir it unless it is ./target.
# Used by package.sh (per-clone slot); check-all.sh uses codeforge_slot_root instead.
codeforge_fallback_target_dir() {
  local base="${CODEFORGE_TARGET_FALLBACK_BASE:-/fast/seats-twgame/tmp}"
  if [ -d "$base" ]; then
    codeforge_hashed_target_dir "$base/codeforge-targets"
  else
    printf '%s/target\n' "$PWD"
  fi
}

# The two-slot root for check-all.sh: <root> when given (or $CODEFORGE_TARGET_ROOT), else
# <fallback base>/codeforge-targets when the base exists, else empty (check-all then builds in
# the classic <clone>/target — per-clone there, nothing to serialize or prune).
codeforge_slot_root() { # [root]
  local root="${1:-${CODEFORGE_TARGET_ROOT:-}}"
  if [ -z "$root" ]; then
    local base="${CODEFORGE_TARGET_FALLBACK_BASE:-/fast/seats-twgame/tmp}"
    if [ -d "$base" ]; then root="$base/codeforge-targets"; fi
  fi
  printf '%s\n' "$root"
}

# The fixed slot paths: exactly two, stable across calls and hosts (slot-1, slot-2).
codeforge_slot_dir() { # <root> <1|2>
  printf '%s/slot-%s\n' "$1" "$2"
}

# Last-use marker mtime of a slot (0 = never used): the pick order for the two slots.
codeforge_slot_stamp() { # <slot-dir>
  if [ -f "$1/.stamp" ]; then stat -c %Y "$1/.stamp" 2>/dev/null || printf '0\n'; else printf '0\n'; fi
}

# Pick one of the two fixed slots and hold its lock for the rest of the caller's life (fd 9),
# then stamp it. Sets CODEFORGE_PICKED_SLOT; prints nothing. Call this in the caller's own shell
# (not in a $() — the lock would die with the subshell).
#
# Pick order: the WARM slot first — the one used last (its .stamp is the newest), i.e. usually
# the last successful run's slot — so consecutive runs keep reusing the same slot and its
# incremental artifacts instead of rebuilding from scratch every time. Only when that slot is
# already taken does a run take the other one. The slot a run leaves behind stays as it is:
# no end-of-pass prune exists, and the report-only inventory of everything outside the two
# slots is scripts/target-slots-stale.sh. When both slots are busy the run queues on
# the warm one, giving up after CODEFORGE_LOCK_TIMEOUT seconds (default 1800 = 30 min) with a
# clear error, not a hang.
codeforge_lock_target_slot() { # <slot-root>
  local root="$1" timeout="${CODEFORGE_LOCK_TIMEOUT:-1800}"
  mkdir -p "$root"
  local a b sa sb first second slot
  a="$(codeforge_slot_dir "$root" 1)"
  b="$(codeforge_slot_dir "$root" 2)"
  mkdir -p "$a" "$b"
  sa="$(codeforge_slot_stamp "$a")"
  sb="$(codeforge_slot_stamp "$b")"
  if [ "$sa" -ge "$sb" ]; then first="$a" second="$b"; else first="$b" second="$a"; fi
  for slot in "$first" "$second"; do
    exec 9>"$slot/.lock"
    if flock -n 9; then
      touch "$slot/.stamp"
      # consumed by the sourcing caller
      # shellcheck disable=SC2034
      CODEFORGE_PICKED_SLOT="$slot"
      return 0
    fi
    exec 9>&-
  done
  # Both busy: queue on the warm slot rather than hanging forever.
  exec 9>"$first/.lock"
  if ! flock -w "$timeout" 9; then
    echo "check-all: both build slots ($a and $b) stayed locked for over ${timeout}s — giving up (raise CODEFORGE_LOCK_TIMEOUT if a long queue is expected)." >&2
    exit 1
  fi
  touch "$first/.stamp"
  # consumed by the sourcing caller
  # shellcheck disable=SC2034
  CODEFORGE_PICKED_SLOT="$first"
}

# ---------------------------------------------------------------------------
# Stale-output inventory (兩槽以外的舊輸出) — REPORT ONLY, deletes nothing.
#
# The two fixed slots are kept as-is (their combined ~7 GiB is within the 8 GiB budget); no
# automatic deletion exists anywhere in this repo. Anything else under the slot root (old
# per-clone hashed dirs, the retired single "shared" slot, …) is listed by
# scripts/target-slots-stale.sh for the PM to schedule a one-off manual cleanup.
# ---------------------------------------------------------------------------

# Deletion-safety checks for a FUTURE manual cleanup of stale outputs (PM, 2026-12-27): a path
# may only be considered for deletion when it is a real directory, not a symlink, and owned by
# the current account. Prints a reason and returns 1 when any check fails. The expected uid is
# an argument (default: this account) so the check is testable.
codeforge_slot_prunable() { # <path> [expected-uid]
  local path="$1" owner="${2:-$(id -u)}"
  if [ ! -d "$path" ]; then
    echo "not a directory (refusing): $path" >&2
    return 1
  fi
  if [ -L "$path" ]; then
    echo "is a symlink (refusing): $path" >&2
    return 1
  fi
  if [ "$(stat -c %u "$path")" != "$owner" ]; then
    echo "not owned by uid $owner (refusing): $path" >&2
    return 1
  fi
  return 0
}
