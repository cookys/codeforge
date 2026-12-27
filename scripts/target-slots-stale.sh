#!/usr/bin/env bash
# List the build outputs under a slot root that are NOT the two fixed slots (old per-clone
# hashed dirs, the retired "shared" slot, ...): path, size, last modification, whether a flock
# on the tree's .lock is held, how many open fds/cwds point into the tree, the owner, and
# whether the path passes the deletion-safety checks (codeforge_slot_prunable: real directory,
# not a symlink, owned by this account).
#
# REPORT ONLY — deletes nothing. The PM schedules the one-off manual cleanup
# (fleet 01MATGZHJN91GVPFBB61XX0R4Q); run the checks again right before it.
#
# Usage: target-slots-stale.sh [slot-root]   (default: the fallback base's codeforge-targets)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source-path=SCRIPTDIR/..
# shellcheck disable=SC1091  # the sourced lib is not passed to shellcheck on the command line
. "$here/lib/target-dir.sh"

root="${1:-$(codeforge_slot_root)}"
if [ -z "$root" ]; then
  echo "no slot root (CODEFORGE_TARGET_ROOT unset and no fallback base)" >&2
  exit 2
fi
if [ ! -d "$root" ]; then
  echo "slot root does not exist: $root" >&2
  exit 2
fi

echo "stale build outputs under $root (slot-1/slot-2 excluded) — report only, nothing deleted"
printf '%s\n' "path|sizeMiB|last-modified|lock-held|pids-using|owner|prunable"

shopt -s nullglob
for p in "$root"/* "$root"/.[!.]*; do
  [ -e "$p" ] || continue
  case "$(basename "$p")" in slot-1|slot-2) continue ;; esac
  size=$(du -sm "$p" 2>/dev/null | cut -f1 || true)
  mtime=$(stat -c %y "$p" 2>/dev/null | cut -d. -f1 || true)
  owner=$(stat -c %U:%g "$p" 2>/dev/null || true)
  if [ -f "$p/.lock" ] && ! flock -n "$p/.lock" -c true 2>/dev/null; then
    lock=yes
  else
    lock=no
  fi
  # Any process with an open file or cwd inside the tree (lsof +D walks the tree once; the
  # .lock probe above already catches gate-style flock holders). lsof exits 1 on no match.
  if command -v lsof >/dev/null 2>&1; then
    inuse=$( { lsof -t +D "$p" 2>/dev/null | sort -u || true; } | wc -l)
  else
    inuse="?"
  fi
  if codeforge_slot_prunable "$p" >/dev/null 2>&1; then
    prunable=yes
  else
    prunable=no
  fi
  printf '%s|%s|%s|%s|%s|%s|%s\n' "$p" "${size:-?}" "$mtime" "$lock" "$inuse" "$owner" "$prunable"
done
shopt -u nullglob
