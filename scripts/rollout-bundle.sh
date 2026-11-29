#!/usr/bin/env bash
# rollout-bundle.sh — one command for a labeled rollout bundle (B102).
# Packages <sha> through scripts/package.sh, appends a tail label, repacks,
# and prints the binary sha16, verify commands, and (with --upload) a folded blob ref.
#
#   rollout-bundle.sh [<sha>] [--target <triple>] [--out <dir>] [--old-label <str>] [--path-hint <dir>] [--upload]
#
# <sha> is any git rev. When omitted, the rev is origin/develop and the output says so.
# --target defaults to x86_64-unknown-linux-gnu. --out defaults to ./dist (caller cwd).
# --old-label <str> adds one verify line: that string must be absent (expect 0).
# --path-hint <dir> uses <dir>/codeforge on the verify lines. Omitted, those lines stay on the cargo bin.
# --upload runs `fleet upload` (from PATH) on the labeled tar.gz. Without it, nothing
# is uploaded and a manual command is printed.
#
# The tree of <sha> is taken with `git archive` into a temp dir. No worktree and no
# clone is checked out or written. ROLLOUT_BUNDLE_PACKAGE_CMD overrides the packager
# (default: scripts/package.sh of that archived tree). Tests point it at a stub.
#
# NOT REPRODUCIBLE: the tail label codeforge:<sha8> is appended after package.sh
# returns. package.sh itself is unchanged and stays the reproducible line. The
# labeled tar.gz is a different object; its sha256 and .sha256 are recomputed here
# and must not be compared to the package.sh archive.
# Exit: 0 ready; 1 sha, package, or upload failed; 2 usage error.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/.." && pwd)
# shellcheck disable=SC1091 # library sits next to this script; sourced for pack_tarball
. "$here/lib/pack-tarball.sh"

usage() { sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }

sha=""
target="x86_64-unknown-linux-gnu"
out=""
old_label=""
path_hint=""
do_upload=0
while [[ $# -gt 0 ]]; do
  case $1 in
    --target) [[ $# -ge 2 ]] || usage; target=$2; shift 2 ;;
    --out) [[ $# -ge 2 ]] || usage; out=$2; shift 2 ;;
    --old-label) [[ $# -ge 2 ]] || usage; old_label=$2; shift 2 ;;
    --path-hint) [[ $# -ge 2 ]] || usage; path_hint=$2; shift 2 ;;
    --upload) do_upload=1; shift ;;
    -h|--help) usage ;;
    -*) usage ;;
    *) [[ -z $sha ]] || usage; sha=$1; shift ;;
  esac
done
[[ $# -eq 0 ]] || usage

defaulted=0
if [[ -z $sha ]]; then
  defaulted=1
  sha=origin/develop
fi
full=$(git -C "$repo" rev-parse --verify "${sha}^{commit}") \
  || { echo "rollout-bundle: not a commit: $sha" >&2; exit 1; }
sha8=${full:0:8}
epoch=$(git -C "$repo" log -1 --format=%ct "$full")

tmp=""
cleanup() { [[ -n ${tmp:-} ]] && rm -rf "$tmp"; }
trap cleanup EXIT
tmp=$(mktemp -d)
src=$tmp/src
pkg_out=$tmp/pkg
mkdir -p "$src" "$pkg_out"
git -C "$repo" archive --format=tar "$full" | tar -x -C "$src"

pkg=${ROLLOUT_BUNDLE_PACKAGE_CMD:-scripts/package.sh}
archive=$(
  cd "$src"
  "$pkg" "$target" --out "$pkg_out" | tail -n 1
)
if [[ -z $archive || ! -f $archive ]]; then
  echo "rollout-bundle: package step produced no archive: ${archive:-<empty>}" >&2
  exit 1
fi

unpack=$tmp/unpack
mkdir -p "$unpack"
tar -xzf "$archive" -C "$unpack"
top_n=$(find "$unpack" -mindepth 1 -maxdepth 1 -type d | wc -l)
if [[ $top_n -ne 1 ]]; then
  echo "rollout-bundle: archive must hold exactly one top-level directory" >&2
  exit 1
fi
if [[ -n $(find "$unpack" -mindepth 1 -maxdepth 1 -not -type d -print -quit) ]]; then
  echo "rollout-bundle: archive has a top-level entry that is not the package directory" >&2
  exit 1
fi
top=$(find "$unpack" -mindepth 1 -maxdepth 1 -type d)
topname=$(basename "$top")
bins=()
while IFS= read -r -d '' f; do
  bins+=("$f")
done < <(find "$unpack" -type f -name codeforge -print0)
if [[ ${#bins[@]} -ne 1 ]]; then
  echo "rollout-bundle: archive must hold exactly one codeforge binary" >&2
  exit 1
fi
bin=${bins[0]}
# Tail label after package.sh. This is what makes the labeled bytes non-reproducible.
printf 'codeforge:%s' "$sha8" >>"$bin"
chmod +x "$bin"

[[ -n $out ]] || out=dist
mkdir -p "$out"
base=$(basename "$archive")
dest=$out/$base
pack_tarball "$unpack" "$topname" "$dest" "$epoch"
bundle_sha=$(sha256sum -- "$dest" | cut -d' ' -f1)
printf '%s  %s\n' "$bundle_sha" "$base" >"$out/$base.sha256"
chmod 0644 "$dest" "$out/$base.sha256"
bin_sha16=$(sha256sum -- "$bin" | cut -d' ' -f1 | cut -c1-16)

ref=""
if [[ $do_upload -eq 1 ]]; then
  upload_out=$(fleet upload "$dest" --name "$base" --summary "codeforge rollout bundle $sha8") \
    || { echo "rollout-bundle: fleet upload failed" >&2; exit 1; }
  refs=$(grep -Eo '[0-9a-f]{64}' <<<"$upload_out" || true)
  ref=${refs%%$'\n'*}
  if [[ ! $ref =~ ^[0-9a-f]{64}$ ]]; then
    echo "rollout-bundle: fleet upload returned no 64-hex ref" >&2
    printf '%s\n' "$upload_out" >&2
    exit 1
  fi
fi

sq() { # one single-quoted shell word
  local s=$1
  s=${s//\'/\'\\\'\'}
  printf "'%s'" "$s"
}
# shellcheck disable=SC2016 # expanded by the operator's shell when they paste the verify line
if [[ -n $path_hint ]]; then
  install_path=$path_hint/codeforge
else
  install_path='${CARGO_HOME:-$HOME/.cargo}/bin/codeforge'
fi

if [[ $defaulted -eq 1 ]]; then
  printf '# sha omitted; using origin/develop %s\n' "$full"
fi
printf 'archive=%s\n' "$dest"
printf 'bin_sha16=%s\n' "$bin_sha16"
printf 'grep -a -c %s "%s"\n' "$(sq "codeforge:$sha8")" "$install_path"
printf '%s\n' '# expect 1'
if [[ -n $old_label ]]; then
  printf 'grep -a -c %s "%s"  # expect 0\n' "$(sq "$old_label")" "$install_path"
fi
if [[ $do_upload -eq 1 ]]; then
  printf '%s\n' '# blob ref（依序拼接、無空格）'
  printf '%s\n' "${ref:0:16}" "${ref:16:16}" "${ref:32:16}" "${ref:48:16}"
else
  printf '# upload skipped; manual: fleet upload %s --name %s --summary %s\n' \
    "$(sq "$dest")" "$(sq "$base")" "$(sq "codeforge rollout bundle $sha8")"
fi
printf 'rollout-bundle sha=%s bin_sha16=%s bundle_sha256=%s\n' "$sha8" "$bin_sha16" "$bundle_sha"
