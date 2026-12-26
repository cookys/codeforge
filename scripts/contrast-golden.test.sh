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
# warnfix r3 (Fleet-Task 01MAPKT87EARR3KBBSBAEJA2WA): the first control's fixture row used to
# render fg #444444 (38;5;238) on the dark theme's #1e1e1e — 1.71:1 — and its expected-refusal
# diagnostic (`FAIL row=1 ... text="低對比文字"`) printed into the check-all log on every run,
# where it read as a gate failure. That row is now a clean capture (fg #ffffff on the dark
# bg #1e1e1e, 16.7:1) the gate must accept; the low-contrast injection (B115 KR4: the gate must
# exit nonzero) moved to low.ansi and is silenced like check-contrast.test.sh's probes, so no
# expected FAIL line leaks into the log.
printf '\033[38;2;255;255;255m低對比文字\033[0m\n' > "$tmp/clean.ansi"
printf '\033[38;5;255m高對比文字\033[0m\n' > "$tmp/good.ansi"
printf '\033[38;5;238m配額重設\033[0m\n' > "$tmp/low.ansi"
if ! bash scripts/golden-gate.sh "$tmp/clean.ansi:dark"; then
  echo 'FAIL: clean contrast capture was rejected' >&2
  fail=1
fi
if ! bash scripts/golden-gate.sh "$tmp/good.ansi:dark"; then
  echo 'FAIL: high contrast control was rejected' >&2
  fail=1
fi
if bash scripts/golden-gate.sh "$tmp/low.ansi:dark" >/dev/null 2>&1; then
  echo 'FAIL: low contrast was accepted' >&2
  fail=1
fi
exit "$fail"
