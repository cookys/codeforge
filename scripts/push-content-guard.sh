#!/usr/bin/env bash
# Pre-push content guard (PM 01M8M1KBP2): origin is a PUBLIC repo, and the ref guard alone lets a
# commit through whose ADDED lines carry a home-directory path (the 475eed8 leak: the knowledge doc
# was clean in the worktree by the time anyone looked; the path stayed in the pushed commit). This
# gate scans only what the push carries — the + lines of each commit being pushed — and never the
# working tree (PM: 掃要推的 commit 新增行，不要掃工作區).
#
# Called by .githooks/pre-push after push-ref-guard.sh, same contract: <remote-name> <remote-url>,
# with git's pre-push lines on stdin: "<local ref> <local sha> <remote ref> <remote sha>".
# Only refs a public remote accepts (develop/main) are scanned; other remotes exit unchecked.
#
# The scan reuses scripts/check-private-leaks.sh (same denylist as the whole-repo gate): the added
# lines of one commit are written into a throwaway repo under TMPDIR and scanned via CODEFORGE_LEAKS_ROOT.
# The first offending commit refuses the push and is named by sha.
#
# Override, one push only (same variable as the ref guard; the audit line carries scan=content):
#   CODEFORGE_PUBLIC_PUSH_OVERRIDE="<PM message id or card id>: <reason>" git push origin develop
# Audit: one line per overridden ref in <git common dir>/codeforge-push-audit.log.
# Test: scripts/push-content-guard.test.sh.
set -euo pipefail

remote=${1:?remote name}
url=${2:-$remote}
zero=0000000000000000000000000000000000000000

is_github() {
  case "$1" in
    *github.com[:/]* | *@github-*:* | github-*:* | ssh://*github*) return 0 ;;
    *) return 1 ;;
  esac
}
configured=$(git config --get "remote.$remote.url" || true)
is_github "$url" || is_github "$configured" || exit 0

override=${CODEFORGE_PUBLIC_PUSH_OVERRIDE:-}
# The override must name who allowed it: a card id or a 26-char fleet message id, then a reason.
if [ -n "$override" ] && ! printf '%s' "$override" | grep -Eq '^(d-[0-9a-f]{8}|[0-9A-HJKMNP-TV-Z]{26}): .*[^ ]'; then
  echo "push-content-guard: CODEFORGE_PUBLIC_PUSH_OVERRIDE must be \"<d-xxxxxxxx | 26-char message id>: <reason>\"; ignored." >&2
  override=
fi
audit="$(git rev-parse --path-format=absolute --git-common-dir)/codeforge-push-audit.log"

top="$(git rev-parse --show-toplevel)"
scanner="$top/scripts/check-private-leaks.sh"
if [ ! -f "$scanner" ]; then
  echo "push-content-guard: scanner not found: $scanner" >&2
  exit 1
fi

# Under a hook git exports GIT_DIR & friends for the real repo; the throwaway scan repo needs them gone.
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
repo="$scratch/scan"
git init -q "$repo"

refused=0
while read -r lref lsha rref rsha; do
  [ -n "${rref:-}" ] || continue
  # Deleting a remote ref carries no content.
  [ "$lsha" = "$zero" ] && continue
  case "$rref" in
    refs/heads/develop | refs/heads/main) ;;
    *) continue ;;
  esac

  if [ -n "$override" ]; then
    printf '%s\tremote=%s\tref=%s\tsha=%s\tlocal=%s\tby=%s\tscan=content\toverride=%s\n' \
      "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$remote" "$rref" "$lsha" "$lref" \
      "$(git config user.name || echo unknown)" "$override" >>"$audit"
    echo "push-content-guard: OVERRIDE $rref -> $remote (audit: $audit)" >&2
    continue
  fi

  # What is new on the remote under this ref: the remote's current sha back to a merge-base; a new
  # remote branch starts at its first push (parent of lsha, or the root when it is one).
  if [ "$rsha" = "$zero" ] || ! git cat-file -e "${rsha}^{commit}" 2>/dev/null; then
    base=$(git rev-parse -q --verify "${lsha}^" 2>/dev/null || true)
  else
    base=$(git merge-base "$rsha" "$lsha" 2>/dev/null || true)
  fi
  if [ -n "$base" ]; then
    range="$base..$lsha"
  else
    range="$lsha"
  fi

  # shellcheck disable=SC2046  # one sha per word
  for c in $(git rev-list "$range"); do
    msg=$(git log -1 --format=%s "$c")
    added="$scratch/added.txt"
    # Added lines only: diff + lines minus the +++ file headers.
    { git show --no-color --format= "$c" | grep '^+' | grep -v '^+++'; } >"$added" || true
    [ -s "$added" ] || continue
    rm -rf "$repo"
    git init -q "$repo"
    cp "$added" "$repo/added-lines.txt"
    git -C "$repo" add added-lines.txt
    if ! CODEFORGE_LEAKS_ROOT="$repo" bash "$scanner" >/dev/null 2>&1 </dev/null; then
      echo "push-content-guard: refused $rref -> $remote: commit $c (\"$msg\") adds a denylisted line (home path / LAN host; see scripts/check-private-leaks.sh)." >&2
      refused=1
      break
    fi
  done
done

if [ "$refused" = 1 ]; then
  echo "push-content-guard: to push anyway, set CODEFORGE_PUBLIC_PUSH_OVERRIDE=\"<PM msg/card id>: <reason>\" (writes one audit line)." >&2
  exit 1
fi
exit 0
