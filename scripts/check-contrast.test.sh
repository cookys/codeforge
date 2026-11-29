#!/usr/bin/env bash
# The contrast gate's own test (B114, Fleet-Task 01M8KGMVT7TG6T9880BCGGPJFZ): the gate must REFUSE a
# capture carrying a failing pair (the reverse probe, on the real gate path), accept clean captures,
# honour an exemption exactly where it is named (colour AND text), and refuse a missing theme label.
# Hermetic: every capture here is made in a temp dir; the committed goldens are exercised by check-contrast.sh itself.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

refused() { # refused <label> <file> <theme> [exemptions-arg...]
  local label="$1" file="$2" theme="$3"; shift 3
  if node scripts/contrast-check.js "$@" "$file:$theme" >/dev/null 2>&1; then
    echo "check-contrast.test: FAIL — gate accepted a capture it must refuse ($label)" >&2
    exit 1
  fi
}
accepted() {
  local label="$1" file="$2" theme="$3"; shift 3
  if ! node scripts/contrast-check.js "$@" "$file:$theme" >/dev/null 2>&1; then
    echo "check-contrast.test: FAIL — gate refused a clean capture ($label)" >&2
    exit 1
  fi
}

# a dark-theme failing pair: #585858 text on #1e1e1e is 2.34:1 (the old quota track)
printf '\033[38;5;240m配額重設\033[0m\n' > "$tmp/bad-dark.ansi"
refused 'dark failing pair' "$tmp/bad-dark.ansi" dark
# a light-theme failing pair: #949494 (the dark theme's grey) on #ffffff is 2.85:1
printf '\033[38;5;246m配額重設\033[0m\n' > "$tmp/bad-light.ansi"
refused 'light failing pair' "$tmp/bad-light.ansi" light
# clean captures: theme text, a passing gauge (dark #6c6c6c 3.17, light #8a8a8a 3.45 — both sit on the
# 256 grey ramp, so truecolour and quantized agree), rule lines, and the statusline's mixed
# rule+separator frame runs (" ── " + " · " sharing one colour)
printf '待決 2 張\n\033[38;5;242m▰▱▱\033[0m\n\033[38;5;240m─│─│\033[0m\n\033[38;5;242m ── · \033[0m\n' > "$tmp/good-dark.ansi"
printf '待決 2 張\n\033[38;2;138;138;138m▰▱▱\033[0m\n\033[38;5;241m次要文字\033[0m\n' > "$tmp/good-light.ansi"
accepted 'dark clean' "$tmp/good-dark.ansi" dark
accepted 'light clean' "$tmp/good-light.ansi" light
# the same frame run below its 3.0 non-text bar is refused (the class is judged, not silently exempted)
printf '\033[38;5;240m ── · \033[0m\n' > "$tmp/bad-frame.ansi"
refused 'frame run below 3.0' "$tmp/bad-frame.ansi" dark
# the exemption is narrow: the CC bottom row (colour AND version text) passes …
printf '\033[38;5;242mv2.1.332 按 ctrl+c 中斷\033[0m\n' > "$tmp/ccrow.ansi"
accepted 'exempted CC row' "$tmp/ccrow.ansi" dark --exemptions scripts/contrast-exemptions.json
# … but the same colour as ordinary text (no version) is still refused, and so is any colour the list does not name
printf '\033[38;5;242m待決 2 張\033[0m\n' > "$tmp/same-colour.ansi"
refused 'exemption did not leak' "$tmp/same-colour.ansi" dark --exemptions scripts/contrast-exemptions.json
refused 'unrelated failure' "$tmp/bad-dark.ansi" dark --exemptions scripts/contrast-exemptions.json
# a capture without a real theme label is a usage error (exit 2), never a silent default
if node scripts/contrast-check.js "$tmp/good-dark.ansi" >/dev/null 2>&1; then
  echo "check-contrast.test: FAIL — gate accepted a capture without a theme label" >&2
  exit 1
fi
node scripts/contrast-check.js --self-test >/dev/null
echo "check-contrast.test: ok (failing pairs refused both themes, clean captures accepted, exemption narrow, label required)"
