#!/usr/bin/env bash
# Behavioral test for scripts/backlog-view.sh: doc/BACKLOG.md is a view of the hippo store.
#  1. the checked-in file equals the store rendering (a hand edit or a store change without a re-render turns this red);
#  2. in a throwaway copy, a hand edit is refused with "never edit the file by hand", and re-rendering repairs it.
# Needs python3 and a hippo binary (HIPPO_BIN, else PATH, else ~/.local/bin/hippo); skips with a notice when there is none.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -z "${HIPPO_BIN:-}" ]; then
  if command -v hippo > /dev/null 2>&1; then HIPPO_BIN=hippo; elif [ -x "$HOME/.local/bin/hippo" ]; then HIPPO_BIN=$HOME/.local/bin/hippo; fi
fi
if [ -z "${HIPPO_BIN:-}" ]; then echo "backlog-view.test: SKIP (no hippo binary)"; exit 0; fi
export HIPPO_BIN
fail() { echo "FAIL: $1" >&2; exit 1; }

sh scripts/backlog-view.sh --check || fail "doc/BACKLOG.md differs from the store"

t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
git init -q "$t/c"
mkdir -p "$t/c/doc" "$t/c/scripts"
cp -R .hippo "$t/c/"
cp scripts/backlog-view.sh scripts/backlog-restore.py "$t/c/scripts/"
cp doc/BACKLOG.md "$t/c/doc/BACKLOG.md"
printf '%s\n' '- **Needs**: hand edit' >> "$t/c/doc/BACKLOG.md"
if sh "$t/c/scripts/backlog-view.sh" --check 2> "$t/err"; then fail "a hand-edited doc/BACKLOG.md passed"; fi
grep -q 'never edit the file by hand' "$t/err" || fail "no hand-edit message: $(cat "$t/err")"
sh "$t/c/scripts/backlog-view.sh"
sh "$t/c/scripts/backlog-view.sh" --check || fail "re-render did not repair the file"

# 3. B91: a record with two trigger:* tags fails loudly (the first tag used to shadow the
#    other silently — B46's promotion to ready died this way); one tag renders fine.
short=$("$HIPPO_BIN" -C "$t/c" new issue --title 'multi-trigger guard' --body-file /dev/null \
  --tag trigger:ready --tag trigger:event | tail -n 1)
if sh "$t/c/scripts/backlog-view.sh" --check 2> "$t/err2"; then fail "a double-trigger record passed --check"; fi
grep -q 'more than one trigger tag' "$t/err2" || fail "no multi-trigger message: $(cat "$t/err2")"
grep -q "$short" "$t/err2" || fail "the record is not named in the message: $(cat "$t/err2")"
"$HIPPO_BIN" -C "$t/c" set "$short" tags --remove trigger:event > /dev/null
sh "$t/c/scripts/backlog-view.sh"
sh "$t/c/scripts/backlog-view.sh" --check || fail "a single-trigger record was still refused"

# 4. B93: the generator is a copy of hippo's scripts/backlog-restore.py; a silent drift makes
#    --check answer differently per checkout. HIPPO_UPSTREAM_SCRIPT points the guard at a copy:
#    identical passes, drift fails loudly naming both files, a missing upstream skips silently.
cp scripts/backlog-restore.py "$t/up.py"
HIPPO_UPSTREAM_SCRIPT="$t/up.py" sh "$t/c/scripts/backlog-view.sh" --check || fail "an identical upstream copy was refused"
printf '# drift\n' >> "$t/up.py"
if HIPPO_UPSTREAM_SCRIPT="$t/up.py" sh "$t/c/scripts/backlog-view.sh" --check 2> "$t/err3"; then fail "a drifted upstream copy passed --check"; fi
grep -q 'hippo upstream' "$t/err3" || fail "no drift message: $(cat "$t/err3")"
grep -q 'backlog-restore.py' "$t/err3" || fail "the two files are not named: $(cat "$t/err3")"
HIPPO_UPSTREAM_SCRIPT="$t/nope.py" sh "$t/c/scripts/backlog-view.sh" --check || fail "a missing upstream was not skipped"
echo "backlog-view.test: ok"
