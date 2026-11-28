#!/usr/bin/env bash
# B98: mechanical guard for the quota-wording mirror between locales/en.yaml
# (Rust statusline + `codeforge usage` panel) and
# plugins/forge-stats/hooks/strings.ts (forge-stats pane quota*/fleet*/side*).
#
# Why: the two surfaces mirror the same quota vocabulary but the pairing was
# pure convention — naming shapes differ (quota.fleet_title <-> fleetTitle),
# 31 yaml-only keys were a mix of Rust-only wording, pane-only wording and
# real drift nobody could tell apart, and scripts/tests never referenced
# strings.ts at all. B97 added the second hole: a non-mirror key dropped
# inside the mirror section was checked by nobody.
#
# Contract: scripts/quota-strings-map.txt carries the explicit table. A line is
#   yaml_key|ts_key|          mirrored on both sides (wording may differ)
#   yaml_key|-|reason         Rust-only: reason names the consumer
#   -|ts_key|reason           pane-only: reason names the consumer
# Every key inside the en.yaml mirror section (from its `# G40 quota mirror
# view` comment to the next section comment — out-of-section keys like
# quota.merge_refused do not participate, closing B97's hole) and every
# strings.ts EN key matching ^(quota[A-Z0-9]|fleet[A-Z]|side[A-Z]) must appear
# in the table exactly once, mapped or allow-listed (allow rows need a reason).
# Values are deliberately not compared: the surfaces word differently on
# purpose (%{n} vs {n}, "Fleet quota" vs "All accounts").
#
# Usage: quota-strings-parity.sh [--yaml F] [--ts F] [--map F]
set -euo pipefail

YAML=locales/en.yaml
TS=plugins/forge-stats/hooks/strings.ts
MAP=scripts/quota-strings-map.txt
while [ $# -gt 0 ]; do
  case "$1" in
    --yaml) YAML=$2; shift 2 ;;
    --ts) TS=$2; shift 2 ;;
    --map) MAP=$2; shift 2 ;;
    *) echo "quota-strings-parity: unknown argument $1" >&2; exit 2 ;;
  esac
done
for f in "$YAML" "$TS" "$MAP"; do
  [ -f "$f" ] || { echo "quota-strings-parity: missing $f" >&2; exit 2; }
done

TMP=$(mktemp -d /tmp/qsp.XXXXXX)
trap 'rm -rf "$TMP"' EXIT

# --- yaml mirror section: from its section comment to the next one ---
awk '
  /^# G40 quota mirror view/ { insec = 1; next }
  /^#/ { insec = 0 }
  insec && /^(quota|usage_v1)\./ { sub(/:.*/, ""); sub(/^ */, ""); print }
' "$YAML" | sort -u > "$TMP/yaml"
[ -s "$TMP/yaml" ] || echo "quota-strings-parity: no keys found in the en.yaml mirror section — did the '# G40 quota mirror view' comment move?" >&2

# --- strings.ts EN quota*/fleet*/side* keys ---
awk '
  /^const EN = \{/ { inen = 1; next }
  /^\} as const/ { inen = 0 }
  inen {
    line = $0
    sub(/^[ \t]+/, "", line)
    if (match(line, /^(quota[A-Z0-9][A-Za-z0-9]*|fleet[A-Z][A-Za-z0-9]*|side[A-Z][A-Za-z0-9]*):/)) {
      print substr(line, RSTART, RLENGTH - 1)
    }
  }
' "$TS" | sort -u > "$TMP/ts"
[ -s "$TMP/ts" ] || echo "quota-strings-parity: no quota*/fleet*/side* keys in strings.ts EN — did the EN table move?" >&2

# --- table entries ---
awk -F'|' '
  /^[[:space:]]*#/ || /^[[:space:]]*$/ { next }
  NF < 2 { print "MALFORMED|" $0; next }
  {
    y = $1; t = $2; reason = $3
    gsub(/^[ \t]+|[ \t]+$/, "", y); gsub(/^[ \t]+|[ \t]+$/, "", t); gsub(/^[ \t]+|[ \t]+$/, "", reason)
    if (y != "-" && t != "-") print "MAP|" y "|" t "|"
    else if (t == "-")        print "ONLYYAML|" y "|" reason "|"
    else if (y == "-")        print "ONLYTS|" t "|" reason "|"
    else print "MALFORMED|" $0
  }
' "$MAP" > "$TMP/entries"
if grep -q '^MALFORMED|' "$TMP/entries"; then
  awk -F'|' '$1=="MALFORMED"{print "quota-strings-parity: malformed table line: " $2}' "$TMP/entries" >&2
fi

fail=0
if [ ! -s "$TMP/yaml" ] || [ ! -s "$TMP/ts" ]; then fail=1; fi
if grep -q '^MALFORMED|' "$TMP/entries"; then fail=1; fi

# every table line must cover its key exactly once
awk -F'|' '$1=="MAP"{print $2; print $3} $1=="ONLYYAML" || $1=="ONLYTS" {print $2}' "$TMP/entries" | sort | uniq -d > "$TMP/dups"
while read -r d; do echo "quota-strings-parity: table lists key '$d' more than once" >&2; done < "$TMP/dups"
if [ -s "$TMP/dups" ]; then fail=1; fi

# table keys must exist on the respective side (stale entries fail)
awk -F'|' '$1=="MAP"{print $2} $1=="ONLYYAML"{print $2}' "$TMP/entries" | sort -u > "$TMP/m1"
awk -F'|' '$1=="MAP"{print $3} $1=="ONLYTS"{print $2}' "$TMP/entries" | sort -u > "$TMP/m2"
while read -r k; do grep -Fqx "$k" "$TMP/yaml" || echo "quota-strings-parity: table key '$k' is not in the en.yaml mirror section (stale or out-of-section)" >&2; done < "$TMP/m1"
while read -r k; do grep -Fqx "$k" "$TMP/ts" || echo "quota-strings-parity: table key '$k' is not a quota*/fleet*/side* key in strings.ts EN (stale)" >&2; done < "$TMP/m2"
comm -23 "$TMP/yaml" "$TMP/m1" | sed 's/^/quota-strings-parity: en.yaml mirror-section key /; s/$/ is in neither the mapping nor the allow-list/' >&2
comm -23 "$TMP/ts" "$TMP/m2" | sed 's/^/quota-strings-parity: strings.ts key /; s/$/ is in neither the mapping nor the allow-list/' >&2
if [ -n "$(comm -23 "$TMP/yaml" "$TMP/m1")" ]; then fail=1; fi
if [ -n "$(comm -23 "$TMP/ts" "$TMP/m2")" ]; then fail=1; fi

# allow rows must carry a reason (name the consumer)
awk -F'|' '($1=="ONLYYAML" || $1=="ONLYTS") && $3=="" {print $2}' "$TMP/entries" | sed 's/^/quota-strings-parity: allow-list key /; s/$/ has no reason (name the consumer: Rust file or pane-only)/' >&2
if awk -F'|' '($1=="ONLYYAML" || $1=="ONLYTS") && $3=="" {f=1} END{exit !f}' "$TMP/entries"; then fail=1; fi

if [ "$fail" -ne 0 ]; then
  echo "quota-strings-parity: FAILED — fix scripts/quota-strings-map.txt (map it, allow-list it with a reason, or move the key out of the mirror section)" >&2
  exit 1
fi
echo "quota-strings-parity: ok ($(wc -l < "$TMP/yaml" | tr -d ' ') en.yaml keys, $(wc -l < "$TMP/ts" | tr -d ' ') strings.ts keys, $(grep -c '^MAP|' "$TMP/entries" | tr -d ' ') mirrored)"
