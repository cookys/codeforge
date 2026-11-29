#!/usr/bin/env bash
# B114 contrast gate (Fleet-Task 01M8KGMVT7TG6T9880BCGGPJFZ): the theme label on each golden is the
# CC theme that was really active when it was captured (209x49 tmux, capture-pane -e, 2026-11-29);
# it is never inferred here. --self-test is the reverse probe: a failing pair must be refused.
set -euo pipefail
cd "$(dirname "$0")/.."
node scripts/contrast-check.js --self-test --exemptions scripts/contrast-exemptions.json
node scripts/contrast-check.js --exemptions scripts/contrast-exemptions.json \
  scripts/contrast-fixtures/decide-dark.ansi:dark \
  scripts/contrast-fixtures/decide-light.ansi:light
