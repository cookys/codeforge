#!/usr/bin/env bash
# Re-entrant dual-theme golden capture script for real Claude Code contrast checks.
#
# What the capture reads: the pane pulls live state from the operator's own store —
# $HOME/.autopilot/live-pointer.json selects the live base, durable cards come from
# <git-common-dir>/autopilot/decisions/*.json, and AUTOPILOT_STATE_DIR only redirects the
# drafts file. So a fresh golden embeds whatever cards/fleet counts are live at capture
# time: review the ANSI before promoting it over scripts/contrast-fixtures/ (origin is a
# PUBLIC repo), and expect the content to differ between runs. With no cards the page
# still renders its three-column empty state (width-driven), so the run stays meaningful.
#
# Dependencies:
#   - tmux (required for headless 209x49 pane capture; a real terminal is not required)
#   - claude CLI (in PATH, $HOME/.local/bin/claude, or CLAUDE_BIN)
#   - node (to run scripts/contrast-check.js on captured outputs)
#
# Usage:
#   scripts/contrast-golden.sh [--out DIR] [--theme dark|light|both]
#
# Environment overrides:
#   AUTOPILOT_CHECKOUT  Path to autopilot checkout for --plugin-dir (default: $HOME/projects/autopilot)
#   CODEFORGE_BIN       Path to codeforge binary to capture (default: <repo>/target/debug/codeforge)
#   GOLDEN_OUT          Output directory for decide-{dark,light}.ansi (default: mktemp -d)
#   CLAUDE_BIN          Path to claude CLI binary (default: claude or $HOME/.local/bin/claude)

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
AUTOPILOT_CHECKOUT="${AUTOPILOT_CHECKOUT:-${HOME}/projects/autopilot}"
CODEFORGE_BIN="${CODEFORGE_BIN:-${REPO_ROOT}/target/debug/codeforge}"
OUT_DIR="${GOLDEN_OUT:-}"
THEME="both"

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
  local theme_line=""
  mkdir -p "$sandbox_home"
  if [ "$theme" = "light" ]; then
    theme_line='  "theme": "light",'
  fi
  cat > "${sandbox_home}/.claude.json" <<EOF
{
  "numStartups": 1,
  "installMethod": "native",
  "autoUpdates": false,
${theme_line}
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
  local out_file="${OUT_DIR}/decide-${theme}.ansi"
  local sandbox_home="${WORK_DIR}/home-${theme}"
  local sess="contrast-golden-${theme}-$$"
  local sl_json settings_arg ready screen

  write_sandbox_home "$theme"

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

declare -a check_args=()

if [ "$THEME" = "dark" ] || [ "$THEME" = "both" ]; then
  capture_theme dark
  check_args+=("${OUT_DIR}/decide-dark.ansi:dark")
fi

if [ "$THEME" = "light" ] || [ "$THEME" = "both" ]; then
  capture_theme light
  check_args+=("${OUT_DIR}/decide-light.ansi:light")
fi

node "${REPO_ROOT}/scripts/contrast-check.js" \
  --exemptions "${REPO_ROOT}/scripts/contrast-exemptions.json" \
  "${check_args[@]}"
