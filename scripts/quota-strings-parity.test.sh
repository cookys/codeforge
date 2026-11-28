#!/usr/bin/env bash
# B98 gate: the en.yaml mirror section and strings.ts quota*/fleet*/side* keys
# must be reconciled by scripts/quota-strings-map.txt. Positive pass plus the
# required reverse probes: dropping a mapping, deleting an allow-list row, or
# removing a reason must each go red.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 2
rc=0
G=scripts/quota-strings-parity.sh

out=$(bash "$G" 2>&1); got=$?
[ "$got" -eq 0 ] || { echo "FAIL: current HEAD must pass (got $got)"; echo "$out"; rc=1; }

tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cp scripts/quota-strings-map.txt "$tmp/bad.txt"

# probe 1: drop a mapping row -> the ts-only remainder must be reported
grep -v '^quota\.fleet_title|fleetTitle|$' "$tmp/bad.txt" > "$tmp/nomap.txt"
out=$(bash "$G" --map "$tmp/nomap.txt" 2>&1); got=$?
if [ "$got" -eq 0 ]; then echo "FAIL: removed mapping must fail"; rc=1;
elif ! grep -q 'quota.fleet_title' <<<"$out"; then echo "FAIL: must name the unmapped yaml key"; echo "$out"; rc=1; fi

# probe 2: delete an allow-list row -> fail naming the key
grep -v '^usage_v1.fresh|' "$tmp/bad.txt" > "$tmp/noallow.txt"
out=$(bash "$G" --map "$tmp/noallow.txt" 2>&1); got=$?
if [ "$got" -eq 0 ]; then echo "FAIL: deleted allow-list row must fail"; rc=1;
elif ! grep -q 'usage_v1.fresh' <<<"$out"; then echo "FAIL: must name the allow-listed key"; echo "$out"; rc=1; fi

# probe 3: an allow-list row without a reason must fail
grep -v '^usage_v1.off|' "$tmp/bad.txt" | grep -v '^usage_v1.fresh|' > "$tmp/bare.txt"
printf 'usage_v1.off|-|\nusage_v1.fresh|-|\n' >> "$tmp/bare.txt"
out=$(bash "$G" --map "$tmp/bare.txt" 2>&1); got=$?
if [ "$got" -eq 0 ]; then echo "FAIL: allow-list row without reason must fail"; rc=1;
elif ! grep -q 'no reason' <<<"$out"; then echo "FAIL: must report the missing reason"; echo "$out"; rc=1; fi

# probe 4: B97's hole — a non-mirror key sitting inside the mirror section
cp locales/en.yaml "$tmp/yaml.txt"
sed -i 's/^# quota merge refusal (stderr, B96\/B97) — not a pane mirror key$/quota.merge_refused: "x"/' "$tmp/yaml.txt"
out=$(bash "$G" --yaml "$tmp/yaml.txt" 2>&1); got=$?
if [ "$got" -eq 0 ]; then echo "FAIL: in-section non-mirror key must fail"; rc=1;
elif ! grep -q 'quota.merge_refused' <<<"$out"; then echo "FAIL: must name the in-section key"; echo "$out"; rc=1; fi

if [ "$rc" -eq 0 ]; then echo "quota-strings-parity.test: ok (pass + 4 reverse probes)"; fi
exit $rc
