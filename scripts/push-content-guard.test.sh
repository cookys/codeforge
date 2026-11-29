#!/usr/bin/env bash
# Red/green test for scripts/push-content-guard.sh (PM 01M8M1KBP2): on a public remote the gate
# scans the ADDED LINES of the commits being pushed (never the working tree), so a dirty commit
# cannot carry a home-directory path onto the public origin. Fixtures mirror push-ref-guard.test.sh:
# a GitHub-URL remote rewritten by insteadOf onto a local bare repo.
set -euo pipefail
# shellcheck disable=SC2046  # drop the hook env so the fixtures behave like a plain repo
unset $(git rev-parse --local-env-vars)
here=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

git init -q --bare "$T/pub.git"
git init -q --bare "$T/priv.git"
# Synthetic denylist (the machine's real one is never read; same pattern as check-private-leaks.test.sh).
# The guard passes the scan env through, so the fixture needs no literals of its own.
tok=zzqvhostx
printf '# synthetic\n%s\n' "$(printf %s "$tok" | sha256sum | cut -d' ' -f1)" >"$T/deny"
: >"$T/allow"
export CODEFORGE_LEAKS_DENYLIST="$T/deny" CODEFORGE_LEAKS_ALLOW="$T/allow"
git init -q -b develop "$T/w"
cd "$T/w"
g() { git -c user.name=t -c user.email=t@example.com "$@"; }
g commit -q --allow-empty -m init
git remote add origin git@github-codeforge:example/codeforge.git
git config "url.$T/pub.git.insteadOf" git@github-codeforge:example/codeforge.git
git remote add mirror "$T/priv.git"
# The guard resolves its scanner from the repo being pushed; give the fixture the real one.
mkdir -p scripts
cp "$here/check-private-leaks.sh" scripts/
g add scripts
g commit -q -m scanner
mkdir hooks
printf '#!/usr/bin/env bash\nexec "%s/push-content-guard.sh" "$@"\n' "$here" >hooks/pre-push
chmod +x hooks/pre-push
git config core.hooksPath "$T/w/hooks"

has() { git --git-dir="$1" rev-parse -q --verify "$2" >/dev/null; }
audit="$T/w/.git/codeforge-push-audit.log"
lines() { [ -f "$audit" ] && wc -l <"$audit" || echo 0; }
commit_clean() { printf 'clean: %s\n' "$1" >f.txt; g add f.txt; g commit -q -m "$1"; }
commit_leak() { printf 'leak: ns/%s/member (%s)\n' "$tok" "$1" >leak.txt; g add leak.txt; g commit -q -m "$1"; }
pub_develop() { git --git-dir="$T/pub.git" rev-parse refs/heads/develop; }

# Green: a clean develop push lands on the public remote.
commit_clean base
git push -q origin develop 2>"$T/err" || fail "clean develop refused: $(cat "$T/err")"
has "$T/pub.git" refs/heads/develop || fail "develop not pushed"
base_sha=$(git rev-parse HEAD)

# Red: a commit adding a home-directory line is refused, with its sha named, and does not land.
commit_leak dirty1
dirty_sha=$(git rev-parse HEAD)
! git push -q origin develop 2>"$T/err" || fail "dirty commit was allowed"
grep -q 'push-content-guard: refused' "$T/err" || fail "no refusal message"
grep -q "$dirty_sha" "$T/err" || fail "refusal does not name the offending commit"
[ "$(pub_develop)" = "$base_sha" ] || fail "dirty push landed on the public remote"

# Green: an uncommitted leak in the working tree does not block a clean push (the gate scans
# commits, never the working tree). Drop the dirty commit first so the push carries only clean ones.
git reset -q --hard "$base_sha"
printf 'uncommitted ns/%s/member\n' "$tok" >uncommitted.txt
commit_clean wt-dirt-irrelevant
git push -q origin develop 2>"$T/err" \
  || fail "push refused while the working tree had an uncommitted leak: $(cat "$T/err")"
rm -f uncommitted.txt

# Green: a non-public remote is not content-checked, even when the history carries a leak.
commit_leak mirror-ok
git push -q mirror develop 2>"$T/err" || fail "dirty push to a private mirror was refused: $(cat "$T/err")"
has "$T/priv.git" refs/heads/develop || fail "mirror push did not land"

# Red: a malformed override is ignored, so the same push is still refused and writes no audit line.
! CODEFORGE_PUBLIC_PUSH_OVERRIDE="because" git push -q origin develop 2>/dev/null \
  || fail "malformed override was accepted"
[ "$(lines)" = 0 ] || fail "malformed override wrote an audit line"

# Green: a well-formed override pushes and writes one audit line marked scan=content.
commit_leak override-ok
CODEFORGE_PUBLIC_PUSH_OVERRIDE="01M8M1KBP2HNBXAD7FVNQ7BTBM: test" git push -q origin develop 2>"$T/err" \
  || fail "well-formed override refused: $(cat "$T/err")"
[ "$(pub_develop)" = "$(git rev-parse HEAD)" ] || fail "override push did not land"
[ "$(lines)" = 1 ] || fail "override did not write one audit line"
grep -q 'scan=content' "$audit" || fail "audit line lacks scan=content"

# Negative control: the same dirty push lands once the guard is off (the gate, not git, stopped it).
commit_leak control-ok
git config core.hooksPath "$T/w/nohooks"
git push -q origin develop 2>/dev/null || fail "control: plain push failed"
[ "$(pub_develop)" = "$(git rev-parse HEAD)" ] || fail "control: push did not land without the guard"

# The shipped pre-push hook runs the content guard between the ref guard and check-all.
# (Match the call lines only: the hook's header comments name the scripts too.)
hook="$here/../.githooks/pre-push"
rg=$(grep -n 'push-ref-guard.sh" ' "$hook" | head -1 | cut -d: -f1)
cg=$(grep -n 'push-content-guard.sh" ' "$hook" | head -1 | cut -d: -f1)
ca=$(grep -n 'exec .*check-all\.sh' "$hook" | head -1 | cut -d: -f1)
[ -n "$rg" ] && [ -n "$cg" ] && [ -n "$ca" ] || fail ".githooks/pre-push wiring incomplete"
[ "$rg" -lt "$cg" ] && [ "$cg" -lt "$ca" ] \
  || fail "content guard must sit between the ref guard and check-all"
echo "push-content-guard.test.sh: ok"
