#!/usr/bin/env bash
# package.sh must honor CODEFORGE_TARGET_ROOT like check-all.sh (a build under ./target in the repo
# filled a small root disk): with CARGO_TARGET_DIR unset and CODEFORGE_TARGET_ROOT set, cargo runs
# with CARGO_TARGET_DIR=<root>/<12 hex of this clone's path>; an explicit CARGO_TARGET_DIR wins.
# Unset as well: the same hashed dir under the fallback base (CODEFORGE_TARGET_FALLBACK_BASE, the
# real default is /fast/seats-twgame/tmp) when that base exists, else <clone>/target. The base is
# injected per test, so the real /fast/seats-twgame/tmp is never touched.
# A stub cargo/rustc records the env and aborts the build, so nothing is compiled.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd -P)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

mkdir -p "$T/bin"
cat >"$T/bin/cargo" <<'EOF2'
#!/usr/bin/env bash
echo "${CARGO_TARGET_DIR-<unset>}" >"$STUB_LOG"
exit 42
EOF2
cat >"$T/bin/rustc" <<'EOF2'
#!/usr/bin/env bash
case "$*" in
  *--print*sysroot*) echo "$STUB_SYSROOT" ;;
  *-vV*) printf 'rustc 0.0.0\ncommit-hash: 0000\nhost: stub-host\n' ;;
esac
EOF2
chmod +x "$T/bin/cargo" "$T/bin/rustc"
mkdir -p "$T/sysroot"

run() { # run <log> [env assignments...]
  local log="$1"
  shift
  (cd "$repo" && env -u CARGO_TARGET_DIR -u CODEFORGE_TARGET_ROOT -u CODEFORGE_TARGET_FALLBACK_BASE \
    PATH="$T/bin:$PATH" STUB_LOG="$log" \
    STUB_SYSROOT="$T/sysroot" "$@" ./scripts/package.sh stub-target --out "$T/out" >/dev/null 2>&1) || true
}

want="$T/root/$(echo "$repo" | sha256sum | cut -c1-12)"
run "$T/log1" CODEFORGE_TARGET_ROOT="$T/root"
[ "$(cat "$T/log1")" = "$want" ] || fail "root set: cargo got '$(cat "$T/log1" 2>/dev/null)', want '$want'"
[ -d "$want" ] || fail "target dir not created: $want"

run "$T/log2" CODEFORGE_TARGET_ROOT="$T/root" CARGO_TARGET_DIR="$T/explicit"
[ "$(cat "$T/log2")" = "$T/explicit" ] || fail "explicit CARGO_TARGET_DIR overridden: $(cat "$T/log2")"

# ROOT unset, fallback base present: <base>/codeforge-targets/<hash>, and the clone grows no
# ./target (the PM acceptance: the clone's dir stays clean of target/ artifacts).
mkdir -p "$T/fb"
run "$T/log3" CODEFORGE_TARGET_FALLBACK_BASE="$T/fb"
want3="$T/fb/codeforge-targets/$(echo "$repo" | sha256sum | cut -c1-12)"
[ "$(cat "$T/log3")" = "$want3" ] || fail "fallback base: cargo got '$(cat "$T/log3" 2>/dev/null)', want '$want3'"
[ -d "$want3" ] || fail "fallback target dir not created: $want3"
[ ! -e "$repo/target" ] || fail "clone grew a target/ dir: $repo/target"

# Fallback base absent: classic <clone>/target. The stub only records the env, so nothing is created.
run "$T/log4" CODEFORGE_TARGET_FALLBACK_BASE="$T/nosuchbase"
[ "$(cat "$T/log4")" = "$repo/target" ] || fail "no fallback base: cargo got '$(cat "$T/log4" 2>/dev/null)', want '$repo/target'"
[ ! -e "$repo/target" ] || fail "clone grew a target/ dir: $repo/target"
echo "package-target-root.test: ok"
