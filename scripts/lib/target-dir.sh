#!/usr/bin/env bash
# Shared by check-all.sh and package.sh: where a clone/worktree builds when CODEFORGE_TARGET_ROOT
# moves cargo output out of the repo (small root disk). One dir per clone:
# <root>/<first 12 hex of sha256 of the clone's `pwd -P`>. Prints that path.
codeforge_hashed_target_dir() { # [root] (default: $CODEFORGE_TARGET_ROOT)
  printf '%s/%s\n' "${1:-${CODEFORGE_TARGET_ROOT:-}}" "$(pwd -P | sha256sum | cut -c1-12)"
}

# Where to build when CODEFORGE_TARGET_ROOT is unset: if the fallback base exists
# (CODEFORGE_TARGET_FALLBACK_BASE, default /fast/seats-twgame/tmp), the same hashed dir under
# <base>/codeforge-targets so ./target never grows on a small root disk; when the base does not
# exist, the classic <clone>/target. Prints the path; callers mkdir it unless it is ./target.
codeforge_fallback_target_dir() {
  local base="${CODEFORGE_TARGET_FALLBACK_BASE:-/fast/seats-twgame/tmp}"
  if [ -d "$base" ]; then
    codeforge_hashed_target_dir "$base/codeforge-targets"
  else
    printf '%s/target\n' "$PWD"
  fi
}
