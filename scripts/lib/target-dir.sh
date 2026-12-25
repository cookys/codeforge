#!/usr/bin/env bash
# Shared by check-all.sh and package.sh: where a clone/worktree builds when CODEFORGE_TARGET_ROOT
# moves cargo output out of the repo (small root disk). One dir per clone:
# <CODEFORGE_TARGET_ROOT>/<first 12 hex of sha256 of the clone's `pwd -P`>. Prints that path.
codeforge_hashed_target_dir() {
  printf '%s/%s\n' "$CODEFORGE_TARGET_ROOT" "$(pwd -P | sha256sum | cut -c1-12)"
}
