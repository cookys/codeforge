#!/usr/bin/env bash
# B114 contrast gate (Fleet-Task 01M8KGMVT7TG6T9880BCGGPJFZ): the theme label on each golden is the
# CC theme that was really active when it was captured; it is never inferred here. --self-test is the
# reverse probe: a failing pair must be refused.
# Goldens (B118 re-capture, Fleet-Task 01M8M9ABR8GKKKB4X88DPV44KR, 2026-11-30): pane region only —
# rows 26-43 cropped from a real 209x49 tmux capture at autopilot develop tip e45089ad6 (Now page
# Fleet section + band + strip + dim hint line; light = real CC /theme Light). CC's own chrome
# (welcome logo, bottom status row) sits outside the pane frame and is out of this gate's scope.
set -euo pipefail
cd "$(dirname "$0")/.."
node scripts/contrast-check.js --self-test --exemptions scripts/contrast-exemptions.json
node scripts/contrast-check.js --exemptions scripts/contrast-exemptions.json \
  scripts/contrast-fixtures/decide-dark.ansi:dark \
  scripts/contrast-fixtures/decide-light.ansi:light
