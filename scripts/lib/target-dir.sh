#!/usr/bin/env bash
# Shared by check-all.sh and package.sh: where a clone/worktree builds when CODEFORGE_TARGET_ROOT
# moves cargo output out of the repo (small root disk).
#
# check-all.sh builds into ONE of TWO FIXED SLOTS per host — <root>/slot-1 and <root>/slot-2
# (or the same two under <fallback base>/codeforge-targets) — picked least-recently-used first
# and held under an flock on <slot>/.lock for the whole gate (codeforge_lock_target_slot), so
# two check-alls never compile into the same slot at once: the second takes the other slot, or
# waits when both are taken. That mutual exclusion is what makes a shared slot safe: the
# 2026-12-04 stale-fixture failure (a test binary keeping the CARGO_MANIFEST_DIR of a removed
# worktree and reading fixtures from it) came from two worktrees writing/reading the same
# artifacts concurrently. Ping-ponging between exactly two slots (instead of one shared slot)
# is what makes old-round cleanup possible: the slot a run did NOT use is by definition the
# previous round's output, so it can be identified and dropped without bookkeeping.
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
# then stamp it as most-recently-used. Sets CODEFORGE_PICKED_SLOT; prints nothing. Call this in
# the caller's own shell (not in a $() — the lock would die with the subshell).
#
# Pick order: least-recently-used first, so consecutive runs ping-pong slot-1 → slot-2 →
# slot-1 …: the just-used (warm, incremental) slot stays untouched for the next round, and the
# slot the run leaves behind is always the stale round codeforge_prune_other_slot may delete.
# When both slots are free this is plain alternation; when one is busy the free one is taken;
# when both are busy the run queues on the least-recently-used one, giving up after
# CODEFORGE_LOCK_TIMEOUT seconds (default 1800 = 30 min) with a clear error, not a hang.
codeforge_lock_target_slot() { # <slot-root>
  local root="$1" timeout="${CODEFORGE_LOCK_TIMEOUT:-1800}"
  mkdir -p "$root"
  local a b sa sb first second slot
  a="$(codeforge_slot_dir "$root" 1)"
  b="$(codeforge_slot_dir "$root" 2)"
  mkdir -p "$a" "$b"
  sa="$(codeforge_slot_stamp "$a")"
  sb="$(codeforge_slot_stamp "$b")"
  if [ "$sa" -le "$sb" ]; then first="$a" second="$b"; else first="$b" second="$a"; fi
  for slot in "$first" "$second"; do
    exec 9>"$slot/.lock"
    if flock -n 9; then
      touch "$slot/.stamp"
      CODEFORGE_PICKED_SLOT="$slot"
      return 0
    fi
    exec 9>&-
  done
  # Both busy: queue on the least-recently-used slot rather than hanging forever.
  exec 9>"$first/.lock"
  if ! flock -w "$timeout" 9; then
    echo "check-all: both build slots ($a and $b) stayed locked for over ${timeout}s — giving up (raise CODEFORGE_LOCK_TIMEOUT if a long queue is expected)." >&2
    exit 1
  fi
  touch "$first/.stamp"
  CODEFORGE_PICKED_SLOT="$first"
}

# ---------------------------------------------------------------------------
# Old-round cleanup ("收件後自動清掉舊輪輸出") — WRITTEN BUT DISABLED.
#
# 刪除條件（全部滿足才刪；任一不滿足即整槽跳過，絕不強刪）：
#   1. 開關：CODEFORGE_TARGET_PRUNE=1（未設或非 1 → 不刪任何東西，本輪預設關閉）。
#   2. 時點：check-all 全部 gate 綠、收件之後（腳本最後一步）才跑；失敗的 run 不清，
#      由下一班成功的 run 補清（該槽會變成 LRU 被選中並清掉）。
#   3. 對象：僅「本次未使用」的那個固定槽（slot-1/slot-2 二者之一）；本次使用的槽永不刪。
#   4. 路徑：僅刪解析自 CODEFORGE_SLOT_ROOT（=<root> 或 <fallback base>/codeforge-targets）
#      之下、名字恰為 slot-1/slot-2 的目錄內容；<clone>/target 與其他任何路徑一律不碰。
#   5. 內容：刪槽內全部項目，唯保留 .lock（鎖檔）與 .stamp（LRU 標記）。
#   6. 互斥：刪除前先對該槽 .lock 取 flock -n 並在刪除期間持有；取不到（另一個 run 正在
#      用）→ 跳過，不等待、不強刪。
#   7. 失敗不擋 gate：rm 失敗只隨之失敗於本函式、被上層吞掉（|| true），不影響退出碼。
# ---------------------------------------------------------------------------

# Prune the slot this run did NOT use. Arguments default to the run's picks
# (CODEFORGE_PICKED_SLOT / CODEFORGE_SLOT_ROOT as set by check-all.sh).
codeforge_prune_other_slot() { # [used-slot-dir] [slot-root]
  # 1. switch: off by default — nothing is deleted until the main line turns this on.
  [ "${CODEFORGE_TARGET_PRUNE:-}" = "1" ] || return 0
  local used="${1:-${CODEFORGE_PICKED_SLOT:-}}"
  local root="${2:-${CODEFORGE_SLOT_ROOT:-}}"
  [ -n "$used" ] && [ -n "$root" ] || return 0
  local slot
  for slot in "$(codeforge_slot_dir "$root" 1)" "$(codeforge_slot_dir "$root" 2)"; do
    [ "$slot" != "$used" ] || continue
    codeforge_prune_slot "$slot"
  done
}

# Delete one slot's contents iff it is one of the two fixed slots and its lock is free,
# holding that lock while deleting so a starting run never races the rm.
codeforge_prune_slot() { # <slot-dir>
  local slot="$1"
  case "$slot" in
    */slot-1|*/slot-2) ;; # 4. only the managed fixed slots are ever touched
    *) return 0 ;;
  esac
  [ -d "$slot" ] || return 0
  {
    flock -n 9 || return 0 # 6. busy → skip, never force
    find "$slot" -mindepth 1 -maxdepth 1 -not -name .lock -not -name .stamp \
      -exec rm -rf {} + 2>/dev/null || true # 5. + 7. keep .lock/.stamp, never fail the gate
  } 9>"$slot/.lock"
  return 0
}
