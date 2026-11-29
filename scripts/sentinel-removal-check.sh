#!/usr/bin/env bash
# sentinel-removal-check.sh — quota-sentinel removal gate (B106).
# Reads a host inventory (host + the git sha of the build deployed there) and
# reports whether every host already contains the fix. The caller (hangar
# readback) supplies the inventory. This script never contacts a host: no
# network, no ssh.
#
# The row contract (fields, legal `unknown` sources, HEAD!=deployed evidence
# comment lines, all-green day = clock start) is specified in
# doc/specs/codeforge-usage.md (section 讀回清單列契約) — that section is the
# single source of truth; change it there and keep this header pointing here.
#
#   sentinel-removal-check.sh --inventory <file|-> [--threshold <sha>] [--repo <dir>] [--expect <N>]
#
# --inventory <file> is one host per line: host, then spaces or a tab, then the
# git sha. --inventory - reads stdin. A line that is empty or whose first
# non-whitespace character is '#' is skipped. A repeated host warns on stderr
# and the last line wins.
# --threshold defaults to d84bcb9 (B88 merge: usage-summary never emits the
# 2100 sentinel resets_at; on develop 2026-11-28).
# --repo defaults to this repository (parent of scripts/). The check resolves
# that repo with git -C, then runs merge-base with --git-dir. The caller's cwd
# is never used as the repo.
# --expect <N> requires exactly N hosts after de-duplication. A mismatch is an
# inventory error (exit 2). An inventory with no host lines is an error too: an
# empty or truncated readback must never print 可移除. --expect pins fleet size.
#
# A host is OK only when its git sha resolves to a commit and
# `git merge-base --is-ancestor <threshold> <host_sha>` succeeds. A sha that
# does not resolve is FAIL(unknown). A resolved commit that does not contain
# the threshold is FAIL(not-ancestor).
#
# Binary sha16 must not be used for this judgment. Each host's build path
# differs, so a binary digest is not comparable across hosts and is not a git
# commit. Pass the deployed git sha, never the binary sha16.
#
# Exit: 0 every host OK (prints 可移除 and the earliest removal date, today+8d);
# 1 at least one host FAIL; 2 usage or inventory error (including --expect, an
# empty inventory, a bad threshold, or a repo that is not a git repository).
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
default_repo=$(cd "$here/.." && pwd)

usage() { sed -n '2,34p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }

inventory=""
threshold="d84bcb9"
repo=""
expect=""
while [[ $# -gt 0 ]]; do
  case $1 in
    --inventory) [[ $# -ge 2 ]] || usage; inventory=$2; shift 2 ;;
    --threshold) [[ $# -ge 2 ]] || usage; threshold=$2; shift 2 ;;
    --repo) [[ $# -ge 2 ]] || usage; repo=$2; shift 2 ;;
    --expect) [[ $# -ge 2 ]] || usage; expect=$2; shift 2 ;;
    -h|--help) usage ;;
    *) usage ;;
  esac
done

[[ -n $inventory ]] || usage
[[ -n $threshold ]] || usage
if [[ -n $expect && ! $expect =~ ^[0-9]+$ ]]; then
  usage
fi
[[ -n $repo ]] || repo=$default_repo

# Ambient GIT_DIR (a pre-push hook) would make `git -C` read the caller's repo.
# Clear it, resolve --repo, then every later git call uses that --git-dir.
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)

if [[ ! -d $repo ]]; then
  printf 'sentinel-removal-check: repo is not a directory: %s\n' "$repo" >&2
  exit 2
fi
if ! git_dir=$(git -C "$repo" rev-parse --absolute-git-dir 2>/dev/null); then
  printf 'sentinel-removal-check: not a git repo: %s\n' "$repo" >&2
  exit 2
fi

declare -A sha_of=()
declare -A seen=()
order=()
lines=()

if [[ $inventory == - ]]; then
  mapfile -t lines
else
  if [[ ! -f $inventory ]]; then
    printf 'sentinel-removal-check: inventory not a file: %s\n' "$inventory" >&2
    exit 2
  fi
  mapfile -t lines <"$inventory"
fi

for line in "${lines[@]}"; do
  line=${line%$'\r'}
  line=${line#"${line%%[![:space:]]*}"}
  line=${line%"${line##*[![:space:]]}"}
  [[ -z $line || ${line:0:1} == '#' ]] && continue
  extra=""
  IFS=' '$'\t' read -r host sha extra <<<"$line"
  if [[ -z ${host:-} || -z ${sha:-} || -n ${extra:-} ]]; then
    printf 'sentinel-removal-check: bad inventory line: %s\n' "$line" >&2
    exit 2
  fi
  if [[ -n ${seen[$host]+x} ]]; then
    printf 'sentinel-removal-check: warning: duplicate host %s; keeping the last line\n' "$host" >&2
  else
    order+=("$host")
  fi
  seen[$host]=1
  sha_of[$host]=$sha
done

if [[ ${#order[@]} -eq 0 ]]; then
  printf 'sentinel-removal-check: inventory has no host lines\n' >&2
  exit 2
fi

if [[ -n $expect && $((10#$expect)) -ne ${#order[@]} ]]; then
  printf 'sentinel-removal-check: --expect %s but inventory has %s host(s)\n' "$expect" "${#order[@]}" >&2
  exit 2
fi

if ! threshold_full=$(git --git-dir="$git_dir" rev-parse --verify --end-of-options "${threshold}^{commit}" 2>/dev/null); then
  printf 'sentinel-removal-check: threshold is not a commit in %s: %s\n' "$repo" "$threshold" >&2
  exit 2
fi

ok=0
total=${#order[@]}
for host in "${order[@]}"; do
  sha=${sha_of[$host]}
  if ! host_full=$(git --git-dir="$git_dir" rev-parse --verify --end-of-options "${sha}^{commit}" 2>/dev/null); then
    printf '%s: FAIL(unknown)\n' "$host"
    continue
  fi
  mb_rc=0
  git --git-dir="$git_dir" merge-base --is-ancestor -- "$threshold_full" "$host_full" >/dev/null 2>&1 || mb_rc=$?
  if [[ $mb_rc -eq 0 ]]; then
    printf '%s: OK\n' "$host"
    ok=$((ok + 1))
  elif [[ $mb_rc -eq 1 ]]; then
    printf '%s: FAIL(not-ancestor)\n' "$host"
  else
    printf 'sentinel-removal-check: merge-base failed for %s (%s): exit %s\n' "$host" "$sha" "$mb_rc" >&2
    exit 2
  fi
done

printf '摘要: %s 台、OK %s\n' "$total" "$ok"
if [[ $ok -eq $total ]]; then
  removal=$(date -d '+8 days' +%F)
  printf '可移除（最早移除日: %s）\n' "$removal"
  exit 0
fi
exit 1
