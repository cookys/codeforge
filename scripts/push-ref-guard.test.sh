#!/usr/bin/env bash
# Red/green test for scripts/push-ref-guard.sh through real `git push`es. The remote is configured
# with a GitHub URL (so it counts as public) and rewritten by insteadOf to a local bare repo. A
# PATH-shimmed fake `gh` pins the gh integration: first an erroring gh (fail closed = public),
# later one reporting PRIVATE (internal repo, not checked).
set -euo pipefail
# shellcheck disable=SC2046  # under a pre-push hook git exports GIT_DIR for the real repo
unset $(git rev-parse --local-env-vars)
here=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# Fake gh: exits 1 => gh error => fail closed => the GitHub remote is treated as public.
mkdir -p "$T/bin"
printf '#!/usr/bin/env bash\nexit 1\n' >"$T/bin/gh"
chmod +x "$T/bin/gh"
export PATH="$T/bin:$PATH"

git init -q --bare "$T/pub.git"
git init -q --bare "$T/priv.git"
git init -q -b develop "$T/w"
cd "$T/w"
g() { git -c user.name=t -c user.email=t@example.com "$@"; }
g commit -q --allow-empty -m init
git branch main
git branch feat/x
g tag -a v9 -m v9
git remote add origin git@github-codeforge:example/codeforge.git
git config "url.$T/pub.git.insteadOf" git@github-codeforge:example/codeforge.git
git remote add mirror "$T/priv.git"
mkdir hooks
printf '#!/usr/bin/env bash\nexec "%s/push-ref-guard.sh" "$@"\n' "$here" >hooks/pre-push
chmod +x hooks/pre-push
git config core.hooksPath "$T/w/hooks"

has() { git --git-dir="$1" rev-parse -q --verify "$2" >/dev/null; }
audit="$T/w/.git/codeforge-push-audit.log"
lines() { [ -f "$audit" ] && wc -l <"$audit" || echo 0; }

# Green: develop and main go to the public remote — and no gh call happens for it (the fake gh
# would not matter here, but a broken need_check shortcut would show up as a stray gh error).
git push -q origin develop main 2>/dev/null || fail "develop/main refused"
has "$T/pub.git" refs/heads/develop || fail "develop not pushed"
has "$T/pub.git" refs/heads/main || fail "main not pushed"

# Red: a feature branch, a tag, and a branch pushed under another name are refused.
! git push -q origin feat/x 2>"$T/err" || fail "feature branch to public remote was allowed"
grep -q 'refused refs/heads/feat/x' "$T/err" || fail "no refusal message"
has "$T/pub.git" refs/heads/feat/x && fail "feature branch reached the public remote"
! git push -q origin v9 2>/dev/null || fail "tag to public remote was allowed"
! git push -q origin develop:refs/heads/scratch 2>/dev/null || fail "develop:scratch was allowed"
# Mixed push: one bad ref refuses the whole push.
! git push -q origin develop feat/x 2>/dev/null || fail "mixed push with a feature branch was allowed"
# Each refusal is audited.
[ "$(lines)" = 4 ] || fail "expected 4 audited refusals, got $(lines)"

# Red: the retired override changes nothing on a public remote (PM 01M8TG7F5H).
! CODEFORGE_PUBLIC_PUSH_OVERRIDE="01M7RZVD4PHZTS7Y2X5V456DS4: test release branch" \
  git push -q origin feat/x 2>"$T/err2" || fail "override let a feature branch through"
grep -q 'retired' "$T/err2" || fail "no retired-override note"
has "$T/pub.git" refs/heads/feat/x && fail "override push reached the public remote"
[ "$(lines)" = 5 ] || fail "override push not audited"

# Green: gh reporting PRIVATE makes the GitHub remote internal — not checked. feat/x lands,
# giving the next case a remote ref to delete.
printf '#!/usr/bin/env bash\necho PRIVATE\n' >"$T/bin/gh"
git push -q origin feat/x 2>/dev/null || fail "gh-PRIVATE remote refused"
has "$T/pub.git" refs/heads/feat/x || fail "gh-PRIVATE push did not land"

# Green: deleting the wrong ref from the public remote is allowed (the remedy). gh is still the
# PRIVATE shim, but a delete never needs it (need_check exits before the query).
git push -q origin --delete feat/x 2>/dev/null || fail "delete refused"
has "$T/pub.git" refs/heads/feat/x && fail "delete did not land"

# Green: a non-public remote is not checked.
git push -q mirror feat/x v9 2>/dev/null || fail "push to a non-public remote refused"

# Negative control: without the guard the same feature push goes through (the test is not blind).
git config core.hooksPath "$T/w/nohooks"
git push -q origin feat/x 2>/dev/null || fail "control: plain push failed"
has "$T/pub.git" refs/heads/feat/x || fail "control: feature branch did not land without the guard"

# The shipped pre-push hook runs the guard before check-all.
grep -q 'scripts/push-ref-guard.sh" "\$@' "$here/../.githooks/pre-push" \
  || fail ".githooks/pre-push does not run the guard"
echo "push-ref-guard.test.sh: ok"
