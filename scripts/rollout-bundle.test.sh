#!/usr/bin/env bash
# rollout-bundle.test.sh — controls for scripts/rollout-bundle.sh (B102).
# Stub package and a fake fleet only: never cargo-builds, never uploads for real.
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
rb=$repo/scripts/rollout-bundle.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
controls=0

fail() { echo "rollout-bundle.test.sh: $*" >&2; exit 1; }

# 1) shellcheck both files; bash -n both files.
shellcheck "$repo/scripts/rollout-bundle.sh" "$repo/scripts/rollout-bundle.test.sh"
bash -n "$repo/scripts/rollout-bundle.sh"
bash -n "$repo/scripts/rollout-bundle.test.sh"
controls=$((controls + 1))

ref=abababababababababababababababababababababababababababababababab
export ROLLOUT_STUB_LOG=$tmp/stub.log
export ROLLOUT_FAKE_FLEET_LOG=$tmp/fleet.log
: >"$ROLLOUT_STUB_LOG"

cat >"$tmp/pkg.sh" <<'EOF'
#!/usr/bin/env bash
# fake package.sh: <target> --out <dir> -> a fixed archive, path on the last line.
set -euo pipefail
target=""
out=""
while [[ $# -gt 0 ]]; do
  case $1 in
    --out) out=$2; shift 2 ;;
    --toolchain|--version|--max-glibc) shift 2 ;;
    --cross) shift ;;
    -*) echo "stub package: unknown $1" >&2; exit 2 ;;
    *) target=$1; shift ;;
  esac
done
[[ -n $target && -n $out ]] || { echo "stub package: need target and --out" >&2; exit 2; }
printf '%s\n' "$target" >>"${ROLLOUT_STUB_LOG:?}"
name="codeforge-9.9.9-$target"
stage=$(mktemp -d)
mkdir -p "$stage/$name"
printf 'fake-codeforge-binary\0\n' >"$stage/$name/codeforge"
printf 'readme\n' >"$stage/$name/README.md"
printf 'license\n' >"$stage/$name/LICENSE"
chmod +x "$stage/$name/codeforge"
mkdir -p "$out"
tar --format=gnu --sort=name --owner=0 --group=0 --numeric-owner --mtime=@1000000000 \
  -cf - -C "$stage" "$name" | gzip -n >"$out/$name.tar.gz"
rm -rf "$stage"
printf '%s\n' "$out/$name.tar.gz"
EOF
chmod +x "$tmp/pkg.sh"

mkdir -p "$tmp/bin" "$tmp/nofleet"
cat >"$tmp/bin/fleet" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"${ROLLOUT_FAKE_FLEET_LOG:?}"
ref=abababababababababababababababababababababababababababababababab
printf 'uploaded 42 bytes, %s; fetch: fleet fetch %s\n' "$ref" "$ref"
EOF
cat >"$tmp/bin/cargo" <<'EOF'
#!/bin/sh
echo "rollout-bundle.test: cargo must not run" >&2
exit 99
EOF
cat >"$tmp/nofleet/fleet" <<'EOF'
#!/bin/sh
echo "rollout-bundle.test: fleet must not run without --upload" >&2
exit 99
EOF
cp "$tmp/bin/cargo" "$tmp/nofleet/cargo"
chmod +x "$tmp/bin/fleet" "$tmp/bin/cargo" "$tmp/nofleet/fleet" "$tmp/nofleet/cargo"

sha=$(git -C "$repo" rev-parse 'HEAD~1')
sha8=${sha:0:8}
develop=$(git -C "$repo" rev-parse 'origin/develop^{commit}')
develop8=${develop:0:8}
# shellcheck disable=SC2016 # the same literal the rollout script prints for the operator
install_path='${CARGO_HOME:-$HOME/.cargo}/bin/codeforge'

before=$(
  git -C "$repo" status --porcelain
  git -C "$repo" rev-parse HEAD
  git -C "$repo" rev-parse --abbrev-ref HEAD
)

# 2) labeled bundle: grep -a -c is 1, label is the tail, sha16 is 16 hex, names unchanged.
out_dir=$tmp/out
: >"$ROLLOUT_FAKE_FLEET_LOG"
out=$(PATH="$tmp/bin:$PATH" ROLLOUT_BUNDLE_PACKAGE_CMD="$tmp/pkg.sh" \
  "$rb" "$sha" --target test-target --out "$out_dir" --old-label 'codeforge:olddead' --upload) \
  || fail "labeled run exited non-zero"
archive=$out_dir/codeforge-9.9.9-test-target.tar.gz
[[ -f $archive ]] || fail "labeled archive missing: $archive"
extract=$tmp/extract
mkdir -p "$extract"
tar -xzf "$archive" -C "$extract"
bin=$extract/codeforge-9.9.9-test-target/codeforge
[[ -x $bin ]] || fail "labeled binary is not executable"
count=$(grep -a -c "codeforge:$sha8" "$bin") || fail "grep -a -c failed on the labeled binary"
[[ $count -eq 1 ]] || fail "grep -a -c want 1, got $count"
python3 - "$bin" "$sha8" <<'PY' || fail "label is not a single tail suffix"
import pathlib, sys
data = pathlib.Path(sys.argv[1]).read_bytes()
label = ("codeforge:" + sys.argv[2]).encode()
if not data.endswith(label) or data.count(label) != 1:
    sys.exit(1)
PY
got_names=$(tar -tzf "$archive" | sort)
want_names=$(printf '%s\n' \
  codeforge-9.9.9-test-target/ \
  codeforge-9.9.9-test-target/LICENSE \
  codeforge-9.9.9-test-target/README.md \
  codeforge-9.9.9-test-target/codeforge | sort)
[[ $got_names == "$want_names" ]] || fail "archive members drifted: $got_names"
sha16_line=$(grep -m 1 -E '^bin_sha16=[0-9a-f]{16}$' <<<"$out" || true)
[[ -n $sha16_line ]] || fail "bin_sha16 line missing or not 16 hex: $out"
file_sha16=$(sha256sum -- "$bin" | cut -c1-16)
[[ ${sha16_line#bin_sha16=} == "$file_sha16" ]] || fail "bin_sha16 $sha16_line != file $file_sha16"
grep -Fxq "grep -a -c 'codeforge:$sha8' \"$install_path\"" <<<"$out" \
  || fail "new-label verify command missing: $out"
grep -Fxq '# expect 1' <<<"$out" || fail "expect 1 line missing: $out"
old_count=$(grep -a -c 'codeforge:olddead' "$bin" || true)
[[ $old_count -eq 0 ]] || fail "old label present, grep -a -c=$old_count"
grep -Fxq "grep -a -c 'codeforge:olddead' \"$install_path\"  # expect 0" <<<"$out" \
  || fail "old-label verify line missing: $out"
[[ $(grep -c '^test-target$' "$ROLLOUT_STUB_LOG") -eq 1 ]] || fail "stub did not see test-target"
controls=$((controls + 1))

# 3) blob ref is four lines of at most 16 hex, concatenated back to the fake ref.
fold=()
seen=0
while IFS= read -r line; do
  if [[ $seen -eq 1 ]]; then
    if [[ $line =~ ^[0-9a-f]+$ ]]; then
      fold+=("$line")
    else
      break
    fi
  elif [[ $line == *'依序拼接、無空格'* ]]; then
    seen=1
  fi
done <<<"$out"
[[ ${#fold[@]} -eq 4 ]] || fail "ref fold is ${#fold[@]} lines, want 4"
joined=""
for line in "${fold[@]}"; do
  [[ ${#line} -le 16 ]] || fail "ref line longer than 16 hex: $line"
  joined+=$line
done
[[ $joined == "$ref" ]] || fail "folded ref != fake ref"
if grep -q "$ref" <<<"$out"; then
  fail "64-hex ref was printed unfolded"
fi
[[ $(grep -c . "$ROLLOUT_FAKE_FLEET_LOG") -eq 1 ]] || fail "fleet was not called once: $(cat "$ROLLOUT_FAKE_FLEET_LOG")"
grep -q 'upload ' "$ROLLOUT_FAKE_FLEET_LOG" || fail "fleet was not called as upload: $(cat "$ROLLOUT_FAKE_FLEET_LOG")"
controls=$((controls + 1))

# 4) bundle sha256 matches the .sha256 file, and the audit line is last and unfolded.
sum_file=$archive.sha256
[[ -f $sum_file ]] || fail ".sha256 file missing"
file_sum=$(awk '{print $1}' "$sum_file")
real_sum=$(sha256sum -- "$archive" | cut -d' ' -f1)
[[ $file_sum == "$real_sum" ]] || fail ".sha256 $file_sum != archive $real_sum"
(cd "$out_dir" && sha256sum -c "$(basename "$sum_file")") >/dev/null \
  || fail "sha256sum -c rejected the labeled archive"
last=$(tail -n 1 <<<"$out")
[[ $last == "rollout-bundle sha=$sha8 bin_sha16=$file_sha16 bundle_sha256=$real_sum" ]] \
  || fail "audit line: $last"
grep -q 'sha omitted' <<<"$out" && fail "explicit sha must not declare origin/develop"
controls=$((controls + 1))

# 5) a second run overwrites with the same bytes (label appended once, not twice).
cp -p "$archive" "$tmp/first.tar.gz"
cp -p "$sum_file" "$tmp/first.sha256"
out2=$(PATH="$tmp/bin:$PATH" ROLLOUT_BUNDLE_PACKAGE_CMD="$tmp/pkg.sh" \
  "$rb" "$sha" --target test-target --out "$out_dir" --old-label 'codeforge:olddead' --upload) \
  || fail "second run exited non-zero"
cmp -s "$tmp/first.tar.gz" "$archive" || fail "second run changed the archive bytes"
cmp -s "$tmp/first.sha256" "$sum_file" || fail "second run changed the .sha256 file"
extract2=$tmp/extract2
mkdir -p "$extract2"
tar -xzf "$archive" -C "$extract2"
count2=$(grep -a -c "codeforge:$sha8" "$extract2/codeforge-9.9.9-test-target/codeforge")
[[ $count2 -eq 1 ]] || fail "second run grep -a -c=$count2"
last2=$(tail -n 1 <<<"$out2")
[[ $last2 == "$last" ]] || fail "second run audit line drifted: $last2"
controls=$((controls + 1))

# 6) omitted sha declares origin/develop; default --out is ./dist; no upload, manual hint.
cwd=$tmp/cwd
mkdir -p "$cwd"
def=$(cd "$cwd" && PATH="$tmp/nofleet:$PATH" ROLLOUT_BUNDLE_PACKAGE_CMD="$tmp/pkg.sh" \
  "$rb" --target x86_64-unknown-linux-gnu) \
  || fail "default run exited non-zero"
grep -Fxq "# sha omitted; using origin/develop $develop" <<<"$def" \
  || fail "default sha not declared: $def"
def_archive=$cwd/dist/codeforge-9.9.9-x86_64-unknown-linux-gnu.tar.gz
[[ -f $def_archive ]] || fail "default --out did not write $def_archive"
grep -q 'upload skipped; manual: fleet upload ' <<<"$def" || fail "manual upload hint missing: $def"
grep -q '依序拼接' <<<"$def" && fail "no-upload run printed a folded ref"
def_last=$(tail -n 1 <<<"$def")
[[ $def_last =~ ^rollout-bundle\ sha=${develop8}\ bin_sha16=[0-9a-f]{16}\ bundle_sha256=[0-9a-f]{64}$ ]] \
  || fail "default audit line: $def_last"
grep -qx 'x86_64-unknown-linux-gnu' <(tail -n 1 "$ROLLOUT_STUB_LOG") \
  || fail "default target was not passed to package.sh: $(cat "$ROLLOUT_STUB_LOG")"
controls=$((controls + 1))

# 7) a missing rev fails before packaging; usage errors exit 2; a failed package writes nothing.
stub_lines=$(grep -c . "$ROLLOUT_STUB_LOG" || true)
if PATH="$tmp/nofleet:$PATH" ROLLOUT_BUNDLE_PACKAGE_CMD="$tmp/pkg.sh" \
  "$rb" definitely-not-a-rev --out "$tmp/bad" >/dev/null 2>&1; then
  fail "unknown rev exited 0"
fi
[[ $(grep -c . "$ROLLOUT_STUB_LOG" || true) -eq $stub_lines ]] \
  || fail "unknown rev still called package.sh"
rc=0
"$rb" --bogus >/dev/null 2>&1 || rc=$?
[[ $rc -eq 2 ]] || fail "unknown option exit $rc, want 2"
rc=0
"$rb" --target >/dev/null 2>&1 || rc=$?
[[ $rc -eq 2 ]] || fail "missing --target value exit $rc, want 2"
rc=0
PATH="$tmp/nofleet:$PATH" ROLLOUT_BUNDLE_PACKAGE_CMD="$tmp/pkg-missing.sh" \
  "$rb" "$sha" --out "$tmp/fail-out" >/dev/null 2>&1 || rc=$?
[[ $rc -ne 0 ]] || fail "missing package command exited 0"
[[ ! -e $tmp/fail-out ]] || fail "failed package wrote --out"
controls=$((controls + 1))

# 8) --path-hint <dir> uses <dir>/codeforge on both verify lines (B105).
hint=$tmp/local-bin
hint_out=$(PATH="$tmp/nofleet:$PATH" ROLLOUT_BUNDLE_PACKAGE_CMD="$tmp/pkg.sh" \
  "$rb" "$sha" --target test-target --out "$tmp/hint-out" \
  --old-label 'codeforge:olddead' --path-hint "$hint") \
  || fail "path-hint run exited non-zero"
grep -Fxq "grep -a -c 'codeforge:$sha8' \"$hint/codeforge\"" <<<"$hint_out" \
  || fail "path-hint verify command missing: $hint_out"
grep -Fxq "grep -a -c 'codeforge:olddead' \"$hint/codeforge\"  # expect 0" <<<"$hint_out" \
  || fail "path-hint old-label verify line missing: $hint_out"
if grep -F "$install_path" <<<"$hint_out"; then
  fail "path-hint run still printed the default install path"
fi
controls=$((controls + 1))

after=$(
  git -C "$repo" status --porcelain
  git -C "$repo" rev-parse HEAD
  git -C "$repo" rev-parse --abbrev-ref HEAD
)
[[ $before == "$after" ]] || fail "worktree changed: before=[$before] after=[$after]"
controls=$((controls + 1))

echo "rollout-bundle.test.sh: ok ($controls controls)"
