#!/usr/bin/env bash
# package.sh must honor CODEFORGE_TARGET_ROOT like check-all.sh (a build under ./target in the repo
# filled a small root disk): with CARGO_TARGET_DIR unset and CODEFORGE_TARGET_ROOT set, cargo runs
# with CARGO_TARGET_DIR=<root>/<12 hex of this clone's path>; an explicit CARGO_TARGET_DIR wins.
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
  (cd "$repo" && env -u CARGO_TARGET_DIR -u CODEFORGE_TARGET_ROOT PATH="$T/bin:$PATH" STUB_LOG="$log" \
    STUB_SYSROOT="$T/sysroot" "$@" ./scripts/package.sh stub-target --out "$T/out" >/dev/null 2>&1) || true
}

want="$T/root/$(echo "$repo" | sha256sum | cut -c1-12)"
run "$T/log1" CODEFORGE_TARGET_ROOT="$T/root"
[ "$(cat "$T/log1")" = "$want" ] || fail "root set: cargo got '$(cat "$T/log1" 2>/dev/null)', want '$want'"
[ -d "$want" ] || fail "target dir not created: $want"

run "$T/log2" CODEFORGE_TARGET_ROOT="$T/root" CARGO_TARGET_DIR="$T/explicit"
[ "$(cat "$T/log2")" = "$T/explicit" ] || fail "explicit CARGO_TARGET_DIR overridden: $(cat "$T/log2")"
echo "package-target-root.test: ok"
