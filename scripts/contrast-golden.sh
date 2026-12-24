#!/usr/bin/env bash
# Re-entrant dual-theme golden capture script for real Claude Code contrast checks.
#
# Captures use sandbox state and synthetic decision cards.
#
# Dependencies:
#   - tmux (required for headless 209x49 pane capture; a real terminal is not required)
#   - claude CLI (in PATH, $HOME/.local/bin/claude, or CLAUDE_BIN)
#   - node (to run scripts/contrast-check.js on captured outputs)
#
# Usage:
#   scripts/contrast-golden.sh [--out DIR] [--theme dark|light|both] [--determinism]
#   Use --determinism for manual or delivery captures; it shoots each theme twice.
#
# Environment overrides:
#   AUTOPILOT_CHECKOUT  Path to autopilot checkout for --plugin-dir (default: $HOME/projects/autopilot)
#   CODEFORGE_BIN       Path to codeforge binary to capture (default: <repo>/target/debug/codeforge)
#   GOLDEN_OUT          Output directory for decide-{dark,light}.ansi (default: mktemp -d)
#   CLAUDE_BIN          Path to claude CLI binary (default: claude or $HOME/.local/bin/claude)

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
AUTOPILOT_CHECKOUT="${AUTOPILOT_CHECKOUT:-${HOME}/projects/autopilot}"
CODEFORGE_BIN="${CODEFORGE_BIN:-${CARGO_TARGET_DIR:-${REPO_ROOT}/target}/debug/codeforge}"
OUT_DIR="${GOLDEN_OUT:-}"
THEME="both"
DETERMINISM=0

usage() {
  awk 'NR>1 && /^#/ { sub(/^# ?/, ""); print; next } NR>1 { exit }' "${BASH_SOURCE[0]}"
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --out)
      [ "$#" -ge 2 ] || { echo "error: --out requires a directory argument" >&2; exit 2; }
      OUT_DIR="$2"
      shift 2
      ;;
    --theme)
      [ "$#" -ge 2 ] || { echo "error: --theme requires dark|light|both" >&2; exit 2; }
      THEME="$2"
      shift 2
      ;;
    --determinism)
      DETERMINISM=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

case "$THEME" in
  dark|light|both) ;;
  *)
    echo "error: --theme must be dark, light, or both (got: $THEME)" >&2
    exit 2
    ;;
esac

if ! command -v tmux >/dev/null 2>&1; then
  echo "error: tmux is required but not found in PATH" >&2
  exit 1
fi

if [ -z "${CLAUDE_BIN:-}" ]; then
  if command -v claude >/dev/null 2>&1; then
    CLAUDE_BIN="$(command -v claude)"
  elif [ -x "${HOME}/.local/bin/claude" ]; then
    CLAUDE_BIN="${HOME}/.local/bin/claude"
  else
    echo "error: claude CLI not found in PATH or ${HOME}/.local/bin/claude" >&2
    exit 1
  fi
fi

if [ ! -x "$CODEFORGE_BIN" ]; then
  echo "error: CODEFORGE_BIN is not executable: $CODEFORGE_BIN" >&2
  exit 1
fi

if [ ! -d "$AUTOPILOT_CHECKOUT" ]; then
  echo "error: AUTOPILOT_CHECKOUT directory not found: $AUTOPILOT_CHECKOUT" >&2
  exit 1
fi

if [ -z "$OUT_DIR" ]; then
  OUT_DIR="$(mktemp -d)"
else
  mkdir -p "$OUT_DIR"
fi

GOLDEN_REAL_FLEET="$(command -v fleet)" || { echo "error: fleet is required" >&2; exit 1; }
GOLDEN_REAL_FLEET="$(realpath "$GOLDEN_REAL_FLEET")"
export GOLDEN_REAL_FLEET

WORK_DIR="$(mktemp -d)"
ACTIVE_SESS=""

cleanup() {
  if [ -n "$ACTIVE_SESS" ]; then
    tmux kill-session -t "$ACTIVE_SESS" 2>/dev/null || true
    ACTIVE_SESS=""
  fi
  rm -rf "$WORK_DIR"
}
trap cleanup EXIT INT TERM

STUBBIN="${WORK_DIR}/stubbin"
SCRATCH_DIR="${WORK_DIR}/scratch"
STATE_DIR="${WORK_DIR}/shotstate"
mkdir -p "$STUBBIN" "$SCRATCH_DIR" "$STATE_DIR"
ln -sf "$CODEFORGE_BIN" "${STUBBIN}/codeforge"

write_sandbox_home() {
  local theme="$1"
  local sandbox_home="${WORK_DIR}/home-${theme}"
  mkdir -p "$sandbox_home/.claude" "$sandbox_home/live" "$sandbox_home/data"
  printf '{"theme":"%s"}\n' "$theme" > "${sandbox_home}/.claude/settings.json"
  cat > "${sandbox_home}/.claude.json" <<EOF
{
  "numStartups": 1,
  "installMethod": "native",
  "autoUpdates": false,
  "hasCompletedOnboarding": true,
  "bypassPermissionsModeAccepted": true,
  "projects": {
    "${SCRATCH_DIR}": {
      "hasTrustDialogAccepted": true
    }
  }
}
EOF
}

capture_theme() {
  local theme="$1"
  local out_file="$2"
  local sandbox_home="${WORK_DIR}/home-${theme}"
  local sess="contrast-golden-${theme}-$$"
  local sl_json settings_arg ready screen

  write_sandbox_home "$theme"

  export AUTOPILOT_LIVE_DIR="${sandbox_home}/live"
  export CODEFORGE_DATA_DIR="${sandbox_home}/data"
  export PATH="${REPO_ROOT}/scripts/golden-shim:${PATH}"

  tmux kill-session -t "$sess" 2>/dev/null || true
  ACTIVE_SESS="$sess"
  tmux new-session -d -s "$sess" -x 209 -y 49 -c "$SCRATCH_DIR"
  tmux set-option -t "$sess" status off

  sl_json="\"statusLine\":{\"type\":\"command\",\"command\":\"${STUBBIN}/codeforge statusline\"}"
  if [ "$theme" = "light" ]; then
    settings_arg="'{\"env\":{\"CODEFORGE_THEME\":\"light\"},${sl_json}}'"
  else
    settings_arg="'{${sl_json}}'"
  fi

  local -a cmd=(
    env
    "HOME=${sandbox_home}"
    "PATH=${STUBBIN}:${HOME}/.local/bin:${PATH}"
    "AUTOPILOT_STATE_DIR=${STATE_DIR}"
    "AUTOPILOT_LIVE_DIR=${AUTOPILOT_LIVE_DIR}"
    "CODEFORGE_DATA_DIR=${CODEFORGE_DATA_DIR}"
    "GOLDEN_REAL_FLEET=${GOLDEN_REAL_FLEET}"
    "AUTOPILOT_LOCALE=zh-TW"
    "$CLAUDE_BIN"
    --plugin-dir "$AUTOPILOT_CHECKOUT"
    --dangerously-skip-permissions
    --settings "$settings_arg"
  )

  tmux send-keys -t "$sess" "${cmd[*]}" Enter

  ready=no
  for _ in $(seq 1 45); do
    sleep 2
    screen="$(tmux capture-pane -p -t "$sess" 2>/dev/null)" || break
    case "$screen" in
      *"bypass permissions"*)
        ready=yes
        break
        ;;
      *"Yes, proceed"*|*trust*|*"Would you like"*)
        tmux send-keys -t "$sess" Enter
        sleep 1
        continue
        ;;
      *"Yes, I accept"*)
        tmux send-keys -t "$sess" Down
        sleep 1
        tmux send-keys -t "$sess" Enter
        sleep 1
        continue
        ;;
    esac
  done

  if [ "$ready" != "yes" ]; then
    echo "FAIL: composer never came up for theme=${theme}" >&2
    tmux capture-pane -e -p -t "$sess" > "${out_file}.failed.ansi" 2>/dev/null || true
    tmux kill-session -t "$sess" 2>/dev/null || true
    ACTIVE_SESS=""
    return 1
  fi

  tmux send-keys -t "$sess" "/live-pane"
  sleep 1
  tmux send-keys -t "$sess" Enter
  sleep 8
  tmux send-keys -t "$sess" "2"
  sleep 8
  tmux capture-pane -e -p -t "$sess" > "$out_file"
  tmux kill-session -t "$sess" 2>/dev/null || true
  ACTIVE_SESS=""
  echo "wrote ${out_file}"
}

# Only the known volatile values are masked; ANSI styling and all other bytes remain.
mask_volatile() {
  node - "$1" "$2" <<'NODE'
const fs = require('fs')
let data = fs.readFileSync(process.argv[2], 'utf8')
data = data.replace(/(· )\d+(?= 秒(?:前)?)/g, '$1#')
  .replace(/\d+(?:\.\d+)?(?=\s*tok\/s)/g, '#')
  .replace(/(配額[^\n]*?)(\d+(?:\.\d+)?%)/g, '$1#%')
fs.writeFileSync(process.argv[3], data)
NODE
}

declare -a check_args=()
for theme in dark light; do
  [ "$THEME" = both ] || [ "$THEME" = "$theme" ] || continue
  output="${OUT_DIR}/decide-${theme}.ansi"
  capture_theme "$theme" "$output"
  check_args+=("${output}:${theme}")
  if [ "$DETERMINISM" = 1 ]; then
    second="${WORK_DIR}/decide-${theme}-second.ansi"
    capture_theme "$theme" "$second"
    mask_volatile "$output" "${WORK_DIR}/${theme}-first-masked.ansi"
    mask_volatile "$second" "${WORK_DIR}/${theme}-second-masked.ansi"
    cmp "${WORK_DIR}/${theme}-first-masked.ansi" "${WORK_DIR}/${theme}-second-masked.ansi"
    check_args+=("${WORK_DIR}/${theme}-first-masked.ansi:${theme}" "${WORK_DIR}/${theme}-second-masked.ansi:${theme}")
  fi
done

"${REPO_ROOT}/scripts/golden-gate.sh" "${check_args[@]}"
