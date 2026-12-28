#!/usr/bin/env bash
# The Linux pass of check-all.sh, run inside WSL (scripts/check-all.sh invokes it on the
# Windows host): clippy and cargo test under the same two-slot discipline as the host pass.
# The pass locks one of the two fixed slots of the WSL-side slot root (codeforge_slot_root in
# scripts/lib/target-dir.sh) for its whole run, so every check-all build directory is a locked
# slot on the Linux side too, and a lock timeout fails the pass with the lib's clear error.
# With no slot root (no CODEFORGE_TARGET_ROOT inside WSL, no fallback base) it says so and
# builds in the per-clone ./target — the same fallback the host pass uses, never a third,
# unlocked directory (the retired $HOME/.cache/codeforge-check-target was exactly that). Set
# CODEFORGE_TARGET_ROOT in the WSL environment (WSLENV or ~/.profile) to pin the Linux slots.
set -euo pipefail

cd "$(dirname "$0")/../.."
# shellcheck disable=SC1091  # sourced relative to this script's repo root, not shellcheck's cwd
. scripts/lib/target-dir.sh

SLOT_ROOT="$(codeforge_slot_root)"
if [ -n "$SLOT_ROOT" ]; then
  codeforge_lock_target_slot "$SLOT_ROOT"
  CARGO_TARGET_DIR="$CODEFORGE_PICKED_SLOT"
  export CODEFORGE_SLOT_ROOT="$SLOT_ROOT"
else
  echo "check-all (WSL): no slot root (set CODEFORGE_TARGET_ROOT inside WSL) — building in the per-clone ./target." >&2
  CARGO_TARGET_DIR="$PWD/target"
fi
export CARGO_TARGET_DIR

cargo clippy --all-targets -- -D warnings
./scripts/test-flake-guard.sh cargo
