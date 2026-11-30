#!/usr/bin/env bash
# Cheap structural checks and real contrast-gate negative controls.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
fail=0
check() {
  if ! "$@"; then
    printf 'FAIL: %s\n' "$*" >&2
    fail=1
  fi
}
script=scripts/contrast-golden.sh
printf '%s\n' 'Section 1: capture isolation and determinism'
check test -x scripts/golden-shim/fleet
check grep -Fq '金樣合成卡' scripts/golden-shim/cards-seed.json
check grep -Fq '.claude/settings.json' "$script"
check grep -Fq '"theme"' "$script"
# shellcheck disable=SC2016
check grep -Fq 'HOME=${sandbox_home}' "$script"
check grep -Eq 'export AUTOPILOT_LIVE_DIR=' "$script"
check grep -Eq 'export CODEFORGE_DATA_DIR=' "$script"
check grep -Fq -- '--determinism' "$script"
check grep -Fq 'golden-shim' "$script"
check grep -Fq 'golden-gate.sh' "$script"
printf '%s\n' 'Section 2: contrast gate controls'
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '\033[38;5;238m低對比文字\033[0m\n' > "$tmp/bad.ansi"
printf '\033[38;5;255m高對比文字\033[0m\n' > "$tmp/good.ansi"
if bash scripts/golden-gate.sh "$tmp/bad.ansi:dark"; then
  echo 'FAIL: low contrast was accepted' >&2
  fail=1
fi
if ! bash scripts/golden-gate.sh "$tmp/good.ansi:dark"; then
  echo 'FAIL: high contrast control was rejected' >&2
  fail=1
fi
exit "$fail"
