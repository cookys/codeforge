#!/usr/bin/env bash
# Pre-push guard (PM 01M7RZVD; tightened PM 01M8TG7F5H 2026-12-02): origin is a PUBLIC repo; only
# develop and main may be pushed to it. Any other ref (feature branch, tag, HEAD:other) is refused.
# There is NO override anymore — the override env was the hole the archive/* leak used. Deleting a
# remote ref is always allowed (it is the remedy for a wrong push).
#
# Called by .githooks/pre-push as: push-ref-guard.sh <remote-name> <remote-url>, with git's
# pre-push lines on stdin: "<local ref> <local sha> <remote ref> <remote sha>".
#
# Public remote: its configured URL (remote.<name>.url, before any insteadOf rewrite) or the URL
# git hands the hook names GitHub (github.com, or an ssh host alias github-*). Others (a local
# bare mirror, a NAS path) are not checked. When gh is available the repo visibility is queried:
# a repo gh reports PRIVATE/INTERNAL is internal and not checked. gh missing, erroring, or
# reporting PUBLIC keeps the GitHub-hosted URL treated as public (fail closed). The query runs
# only when the push actually carries a non-develop/main, non-delete ref, so routine pushes
# never wait on it.
#
# Every refusal is audited: one line in <git common dir>/codeforge-push-audit.log.
# Test: scripts/push-ref-guard.test.sh.
set -euo pipefail

remote=${1:?remote name}
url=${2:-$remote}
zero=0000000000000000000000000000000000000000

if [ -n "${CODEFORGE_PUBLIC_PUSH_OVERRIDE:-}" ]; then
  echo "push-ref-guard: CODEFORGE_PUBLIC_PUSH_OVERRIDE is retired (PM 01M8TG7F5H): a public remote takes no override; ignoring." >&2
fi

is_github() {
  case "$1" in
    *github.com[:/]* | *@github-*:* | github-*:* | ssh://*github*) return 0 ;;
    *) return 1 ;;
  esac
}

configured=$(git config --get "remote.$remote.url" || true)
is_github "$url" || is_github "$configured" || exit 0

input=$(cat)

# A push of only develop/main updates and deletions needs no visibility query.
need_check=0
while read -r lref lsha rref _rsha; do
  [ -n "${rref:-}" ] || continue
  [ "$lsha" = "$zero" ] && continue
  case "$rref" in
    refs/heads/develop | refs/heads/main) continue ;;
  esac
  need_check=1
done <<EOF
$input
EOF
[ "$need_check" = 1 ] || exit 0

# gh says PRIVATE/INTERNAL => internal repo, not checked. Anything else (no gh, gh error,
# PUBLIC) keeps the GitHub-hosted URL treated as public: fail closed.
not_public=0
if command -v gh >/dev/null 2>&1; then
  slug=$(printf '%s' "$url" | sed -E 's#\.git$##; s#^[^:]+://[^/]+/##; s#^[^@]+@##; s#^[^:]+:##')
  case "$slug" in */*) ;; *) slug= ;; esac
  if [ -n "$slug" ]; then
    vis=$(timeout 10 gh repo view "$slug" --json visibility -q .visibility 2>/dev/null || true)
    case "$vis" in
      PRIVATE | INTERNAL) not_public=1 ;;
    esac
  fi
fi
[ "$not_public" = 1 ] && exit 0

audit="$(git rev-parse --path-format=absolute --git-common-dir)/codeforge-push-audit.log"
refused=0
while read -r lref lsha rref _rsha; do
  [ -n "${rref:-}" ] || continue
  # Deleting a remote ref: allowed.
  [ "$lsha" = "$zero" ] && continue
  case "$rref" in
    refs/heads/develop | refs/heads/main) continue ;;
  esac
  printf '%s\tremote=%s\tref=%s\tsha=%s\tlocal=%s\tby=%s\toverride=-\n' \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$remote" "$rref" "$lsha" "$lref" \
    "$(git config user.name || echo unknown)" >>"$audit"
  echo "push-ref-guard: refused $rref -> $remote: public repo; only develop and main may be pushed (no override; PM 01M8TG7F5H)." >&2
  refused=1
done <<EOF
$input
EOF

if [ "$refused" = 1 ]; then
  echo "push-ref-guard: a public repo takes only develop and main. To put another ref on origin, change this guard in a reviewed commit, not a flag." >&2
  exit 1
fi
exit 0
