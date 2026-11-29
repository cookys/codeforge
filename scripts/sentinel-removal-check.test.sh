#!/usr/bin/env bash
# sentinel-removal-check.test.sh — controls for scripts/sentinel-removal-check.sh (B106).
# Temporary git repo only. Never talks to a host and never touches this repo's worktree.
set -euo pipefail

# A pre-push hook exports GIT_DIR for the real repo. Clear it before any git init here.
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid
export GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
check=$here/sentinel-removal-check.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
controls=0
fail() { printf 'sentinel-removal-check.test.sh: %s\n' "$*" >&2; exit 1; }

git init -q -b main "$tmp/repo"
git -C "$tmp/repo" -c user.name=t -c user.email=t@example.invalid commit -q --allow-empty -m 'pre-fix'
pre=$(git -C "$tmp/repo" rev-parse HEAD)
git -C "$tmp/repo" -c user.name=t -c user.email=t@example.invalid commit -q --allow-empty -m 'fix: drop 2100 sentinel'
fix=$(git -C "$tmp/repo" rev-parse HEAD)
git -C "$tmp/repo" -c user.name=t -c user.email=t@example.invalid commit -q --allow-empty -m 'after-fix'
post=$(git -C "$tmp/repo" rev-parse HEAD)

# Decoy repo: a poisoned GIT_DIR must not steal the check, and must stay untouched.
git init -q -b main "$tmp/decoy"
git -C "$tmp/decoy" -c user.name=t -c user.email=t@example.invalid commit -q --allow-empty -m decoy
decoy_head=$(git -C "$tmp/decoy" rev-parse HEAD)

mkdir -p "$tmp/notrepo"
cd "$tmp/notrepo"

unknown=0123456789abcdef0123456789abcdef01234567
{
  printf '# fleet readback\n'
  printf '\n'
  printf 'host-a\t%s\n' "$pre"
  printf 'host-b %s\n' "$fix"
  printf 'host-a %s\n' "$fix"
  printf 'host-b\t%s\n' "$pre"
  printf 'host-missing %s\n' "$unknown"
  printf '\n'
} >"$tmp/inv-mixed"

{
  printf '# only fixed builds\n'
  printf '\n'
  printf 'alpha %s\n' "$fix"
  printf 'alpha %s\n' "$post"
  printf 'beta\t%s\n' "$post"
} >"$tmp/inv-ok"

printf 'only-one-field\n' >"$tmp/inv-bad"

run() {
  rc=0
  out=$("$check" "$@" 2>"$tmp/err") || rc=$?
  err=$(cat "$tmp/err")
}

# 1) comments, blanks, tab, last-wins duplicates, pre-fix FAIL, unknown sha.
name="mixed inventory"
run --inventory "$tmp/inv-mixed" --threshold "$fix" --repo "$tmp/repo"
[[ $rc -eq 1 ]] || fail "$name: rc=$rc out=[$out] err=[$err]"
want=$(printf '%s\n' \
  "host-a: OK" \
  "host-b: FAIL(not-ancestor)" \
  "host-missing: FAIL(unknown)" \
  "摘要: 3 台、OK 1")
[[ $out == "$want" ]] || fail "$name: stdout [$out] want [$want]"
grep -Fxq "sentinel-removal-check: warning: duplicate host host-a; keeping the last line" <<<"$err" \
  || fail "$name: missing host-a warning [$err]"
grep -Fxq "sentinel-removal-check: warning: duplicate host host-b; keeping the last line" <<<"$err" \
  || fail "$name: missing host-b warning [$err]"
grep -Fq '可移除' <<<"$out" && fail "$name: removable line on a failing inventory"
controls=$((controls + 1))

# 2) every host contains the fix: stdin inventory, exit 0, removal date is today+8.
name="all ok via stdin"
run --inventory - --threshold "$fix" --repo "$tmp/repo" --expect 2 <"$tmp/inv-ok"
[[ $rc -eq 0 ]] || fail "$name: rc=$rc out=[$out] err=[$err]"
removal=$(date -d '+8 days' +%F)
want=$(printf '%s\n' \
  "alpha: OK" \
  "beta: OK" \
  "摘要: 2 台、OK 2" \
  "可移除（最早移除日: ${removal}）")
[[ $out == "$want" ]] || fail "$name: stdout [$out] want [$want]"
grep -Fxq "sentinel-removal-check: warning: duplicate host alpha; keeping the last line" <<<"$err" \
  || fail "$name: missing duplicate warning [$err]"
controls=$((controls + 1))

# 3) --expect counts hosts after de-duplication. A mismatch is exit 2, not a FAIL report.
name="expect mismatch"
run --inventory "$tmp/inv-ok" --threshold "$fix" --repo "$tmp/repo" --expect 3
[[ $rc -eq 2 ]] || fail "$name: rc=$rc out=[$out] err=[$err]"
[[ -z $out ]] || fail "$name: stdout should be empty [$out]"
grep -Fq -- '--expect 3 but inventory has 2 host(s)' <<<"$err" || fail "$name: stderr [$err]"
controls=$((controls + 1))

# 4) a line that is not "host sha" is an inventory error.
name="bad inventory line"
run --inventory "$tmp/inv-bad" --threshold "$fix" --repo "$tmp/repo"
[[ $rc -eq 2 ]] || fail "$name: rc=$rc out=[$out] err=[$err]"
grep -Fq 'bad inventory line' <<<"$err" || fail "$name: stderr [$err]"
controls=$((controls + 1))

# 5) missing inventory file.
name="missing inventory"
run --inventory "$tmp/no-such-inventory" --threshold "$fix" --repo "$tmp/repo"
[[ $rc -eq 2 ]] || fail "$name: rc=$rc out=[$out] err=[$err]"
grep -Fq 'inventory not a file' <<<"$err" || fail "$name: stderr [$err]"
controls=$((controls + 1))

# 6) usage.
name="usage"
run
[[ $rc -eq 2 ]] || fail "$name: rc=$rc out=[$out] err=[$err]"
grep -Fq -- '--inventory' <<<"$out" || fail "$name: usage missing --inventory [$out]"
controls=$((controls + 1))

# 7) threshold that does not resolve is exit 2, not a per-host unknown.
name="bad threshold"
run --inventory "$tmp/inv-ok" --threshold "$unknown" --repo "$tmp/repo" --expect 2
[[ $rc -eq 2 ]] || fail "$name: rc=$rc out=[$out] err=[$err]"
grep -Fq 'threshold is not a commit' <<<"$err" || fail "$name: stderr [$err]"
controls=$((controls + 1))

# 8) cwd is not the repo, and an ambient GIT_DIR must not redirect the check.
name="git-dir isolation"
rc=0
out=$(GIT_DIR="$tmp/decoy/.git" GIT_WORK_TREE="$tmp/decoy" \
  "$check" --inventory "$tmp/inv-mixed" --threshold "$fix" --repo "$tmp/repo" 2>"$tmp/err") || rc=$?
err=$(cat "$tmp/err")
[[ $rc -eq 1 ]] || fail "$name: rc=$rc out=[$out] err=[$err]"
want=$(printf '%s\n' \
  "host-a: OK" \
  "host-b: FAIL(not-ancestor)" \
  "host-missing: FAIL(unknown)" \
  "摘要: 3 台、OK 1")
[[ $out == "$want" ]] || fail "$name: stdout [$out] want [$want]"
[[ $(git --git-dir="$tmp/decoy/.git" rev-parse HEAD) == "$decoy_head" ]] \
  || fail "$name: decoy HEAD moved"
[[ -z $(git --git-dir="$tmp/decoy/.git" status --porcelain) ]] \
  || fail "$name: decoy worktree dirty"
controls=$((controls + 1))

# 9) the chair's default threshold and the binary-sha16 exclusion stay in the script.
name="threshold and sha16 comment"
grep -q 'threshold="d84bcb9"' "$check" || fail "$name: default threshold drifted"
grep -q 'Binary sha16 must not be used' "$check" || fail "$name: binary sha16 comment missing"
controls=$((controls + 1))

# 10) an inventory with no host lines is an error, never a vacuous 可移除.
name="empty inventory"
: >"$tmp/inv-empty"
run --inventory "$tmp/inv-empty" --threshold "$fix" --repo "$tmp/repo"
[[ $rc -eq 2 ]] || fail "$name: rc=$rc out=[$out] err=[$err]"
grep -Fq 'inventory has no host lines' <<<"$err" || fail "$name: stderr [$err]"
run --inventory "$tmp/inv-empty" --threshold "$fix" --repo "$tmp/repo" --expect 0
[[ $rc -eq 2 ]] || fail "$name: rc=$rc with --expect 0 out=[$out] err=[$err]"
grep -Fq '可移除' <<<"$out" && fail "$name: printed removable on empty inventory"
controls=$((controls + 1))

printf 'sentinel-removal-check.test.sh: ok (%s controls)\n' "$controls"
