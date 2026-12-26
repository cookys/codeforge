#!/usr/bin/env bash
# Build and package one release target the way install.sh downloads it (G38: no hosted CI).
#
#   ./scripts/package.sh <target> [--toolchain <tc>] [--out <dir>] [--version <v>]
#                        [--cross] [--max-glibc <x.y>]
#
# --cross        build with `cross` in a container (old glibc, other architectures), into its own
#                target dir (<target dir>/cross) so a native build of the same triple is never packed.
# --max-glibc    refuse a binary that needs a newer glibc than <x.y> (readelf's GLIBC_ versions).
#
# Produces, in <out> (default: dist):
#   codeforge-<v>-<target>.tar.gz          holding codeforge-<v>-<target>/{codeforge,README.md,LICENSE}
#   codeforge-<v>-<target>.tar.gz.sha256   `sha256sum` format: "<hex>  <archive name>"
# — the names install.sh builds (archive="codeforge-${version}-${target}.tar.gz").
# <v> defaults to Cargo.toml's version. The binary is built `--release --locked`, stripped, and,
# when <target> runs on this host, the packed binary is extracted and must print "codeforge <v>".
# Reproducible (B43): the binary is built with --remap-path-prefix for the checkout and cargo home,
# the archive is packed by scripts/lib/pack-tarball.sh with every mtime = SOURCE_DATE_EPOCH
# (default: HEAD's commit time), and scripts/check-archive-hermetic.py refuses an archive that
# still carries a timestamp, an owner, or the checkout/home path. Same commit + same rustc = same
# bytes: path does not matter (repro-check.sh, B64), but the rustc version is embedded in the
# binary, so a different toolchain builds different bytes on purpose. Cross-host bit-compare: pin
# RUSTUP_TOOLCHAIN to the builder's `rustc -vV` version, or ship the archive itself as a blob.
# Prints the archive path on the last line.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source-path=SCRIPTDIR/..
. scripts/lib/pack-tarball.sh
# shellcheck source-path=SCRIPTDIR/..
. scripts/lib/target-dir.sh
root="$(pwd -P)"
# CODEFORGE_TARGET_ROOT keeps the build out of the repo, same dir as check-all.sh (an explicit
# CARGO_TARGET_DIR wins). The archive bytes do not depend on the target dir. Unset: hashed dir
# under the fallback base when it exists, else ./target (see scripts/lib/target-dir.sh).
if [ -z "${CARGO_TARGET_DIR:-}" ]; then
  if [ -n "${CODEFORGE_TARGET_ROOT:-}" ]; then
    CARGO_TARGET_DIR="$(codeforge_hashed_target_dir)"
    mkdir -p "$CARGO_TARGET_DIR"
  else
    CARGO_TARGET_DIR="$(codeforge_fallback_target_dir)"
    [ "$CARGO_TARGET_DIR" = "$PWD/target" ] || mkdir -p "$CARGO_TARGET_DIR"
  fi
  export CARGO_TARGET_DIR
fi

target=""
tc=""
out="dist"
version=""
use_cross=0
max_glibc=""
while [ $# -gt 0 ]; do
  case "$1" in
    --toolchain) tc="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --version) version="$2"; shift 2 ;;
    --cross) use_cross=1; shift ;;
    --max-glibc) max_glibc="$2"; shift 2 ;;
    -h|--help) sed -n '2,23p' "$0"; exit 0 ;;
    -*) echo "package: unknown option: $1" >&2; exit 2 ;;
    *) target="$1"; shift ;;
  esac
done
[ -n "$target" ] || { echo "package: a target is required" >&2; exit 2; }
[ -n "$version" ] || version=$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')

tool=cargo
target_dir="${CARGO_TARGET_DIR:-target}"
if [ "$use_cross" = 1 ]; then
  tool=cross
  target_dir="${CARGO_TARGET_DIR:-target}/cross"
  export CARGO_TARGET_DIR="$target_dir"
  if [ -z "${CROSS_CONTAINER_ENGINE:-}" ] && ! command -v docker >/dev/null 2>&1; then
    export CROSS_CONTAINER_ENGINE=podman
  fi
fi
# No machine path in the binary: panic locations of this crate, its dependencies and the
# standard library are rewritten to fixed prefixes, so two checkouts at different paths build
# the same bytes. std: with the rust-src component installed, rustc writes the toolchain's
# local source path instead of its canonical /rustc/<commit-hash>; map it back to that, on the
# host sysroot and on the one cross mounts in its container (/rust/toolchains/<name>).
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
rustc_cmd=(rustc)
[ -n "$tc" ] && rustc_cmd=(rustc "+$tc")
sysroot="$("${rustc_cmd[@]}" --print sysroot)"
rustc_hash="$("${rustc_cmd[@]}" -vV | sed -n 's/^commit-hash: //p')"
case "$root$cargo_home$sysroot" in *[[:space:]]*)
  echo "package: the checkout, cargo home or sysroot path has whitespace; RUSTFLAGS cannot carry it" >&2; exit 2 ;;
esac
remap="--remap-path-prefix=$root=/codeforge --remap-path-prefix=$cargo_home=/cargo"
remap="$remap --remap-path-prefix=$sysroot/lib/rustlib/src/rust=/rustc/$rustc_hash"
remap="$remap --remap-path-prefix=/rust/toolchains/$(basename "$sysroot")/lib/rustlib/src/rust=/rustc/$rustc_hash"
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }$remap"
epoch="$(release_epoch)"
export SOURCE_DATE_EPOCH="$epoch"
build_cmd=("$tool")
[ -n "$tc" ] && build_cmd=("$tool" "+$tc")
"${build_cmd[@]}" build --release --locked --target "$target"
bin="$target_dir/$target/release/codeforge"

if [ -n "$max_glibc" ]; then
  need=$(readelf --dyn-syms -W "$bin" | { grep -o 'GLIBC_[0-9][0-9.]*' || true; } | sed 's/GLIBC_//' | sort -uV | tail -1)
  if [ -n "$need" ] && [ "$(printf '%s\n%s\n' "$need" "$max_glibc" | sort -V | tail -1)" != "$max_glibc" ]; then
    echo "package: $target needs glibc $need, newer than the allowed $max_glibc" >&2
    exit 1
  fi
  echo "package: $target needs glibc ${need:-none} (<= $max_glibc)" >&2
fi

name="codeforge-${version}-${target}"
stage="$(mktemp -d)"
check=""
cleanup() { rm -rf "$stage"; if [ -n "$check" ]; then rm -rf "$check"; fi; }
trap cleanup EXIT
mkdir -p "$stage/$name" "$out"
cp "$bin" "$stage/$name/codeforge"
chmod +x "$stage/$name/codeforge"
cp README.md LICENSE "$stage/$name/"
strip "$stage/$name/codeforge" 2>/dev/null || echo "package: strip skipped for $target" >&2
pack_tarball "$stage" "$name" "$out/$name.tar.gz" "$epoch"
python3 -I scripts/check-archive-hermetic.py "$out/$name.tar.gz" --epoch "$epoch" \
  --forbid "$root" --forbid "$HOME" --forbid "$cargo_home" --forbid "$sysroot" --forbid "/rust/toolchains/"
(cd "$out" && sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")

# smoke: the packed binary runs and reports the version, when this host can run it
host="$(rustc -vV | sed -n 's/^host: //p')"
if [ "$target" = "$host" ]; then
  check="$(mktemp -d)"
  tar xzf "$out/$name.tar.gz" -C "$check"
  got="$("$check/$name/codeforge" --version)"
  if [ "$got" != "codeforge $version" ]; then
    echo "package: the packed binary says '$got', expected 'codeforge $version'" >&2
    exit 1
  fi
  echo "package: smoke ok ($got)" >&2
fi
(cd "$out" && sha256sum -c "$name.tar.gz.sha256" >&2)
echo "$out/$name.tar.gz"
