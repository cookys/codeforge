#!/bin/sh
# doc/BACKLOG.md is a VIEW of the hippo store (.hippo/): the store is the only writer, never edit the file by hand.
#   scripts/backlog-view.sh            rewrite doc/BACKLOG.md from the store
#   scripts/backlog-view.sh --check    exit 1 when the file differs from the store (nothing is written; part of check-all)
# Add or change a row with `hippo new` / `hippo edit` / `hippo set` / `hippo close`, then run this script and commit
# .hippo/ and doc/BACKLOG.md together. The generator is scripts/backlog-restore.py (a copy of hippo's
# scripts/backlog-restore.py).
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
[ -f "$root/.hippo/repo.toml" ] || { echo 'backlog-view: no .hippo store in this checkout' >&2; exit 2; }
if [ -z "${HIPPO_BIN:-}" ]; then
  if command -v hippo > /dev/null 2>&1; then HIPPO_BIN=hippo; else HIPPO_BIN=$HOME/.local/bin/hippo; fi
fi
export HIPPO_BIN
# B93: scripts/backlog-restore.py is a copy of hippo's — a silent drift makes --check answer
# differently per checkout (each side renders its own format from the same store). When the
# upstream clone is present (dev machines) the copies must match; hosts without it (bundle
# clones) skip. HIPPO_UPSTREAM_SCRIPT overrides the path for tests.
upstream=${HIPPO_UPSTREAM_SCRIPT:-"$HOME/projects/hippo/scripts/backlog-restore.py"}
if [ -f "$upstream" ] && ! cmp -s "$root/scripts/backlog-restore.py" "$upstream"; then
  echo "backlog-view: the generator drifted from the hippo upstream — sync one side deliberately, then re-run:" >&2
  echo "  copy:    $root/scripts/backlog-restore.py" >&2
  echo "  upstream: $upstream" >&2
  exit 1
fi
# B91: one record must not carry two trigger:* tags — the first match shadows the rest
# (B46's promotion to ready died silently this way: tags/trigger:event + tags/trigger:ready).
# Which tag survives is a human call, so fail loudly and name the record (covers --check and render).
python3 -I - "$root" <<'PY'
import json, os, subprocess, sys
root, exe = sys.argv[1], os.environ.get("HIPPO_BIN") or "hippo"
off, bad = 0, []
while True:
    p = subprocess.run([exe, "--json", "-C", root, "list", "--history", "--offset", str(off)],
                       capture_output=True, text=True)
    if p.returncode != 0:
        sys.exit(f"backlog-view: hippo list failed: {(p.stderr or p.stdout).strip()[:200]}")
    d = json.loads(p.stdout)["data"]
    for r in d["records"]:
        trig = sorted(t for t in (r.get("tags") or []) if t.startswith("trigger:"))
        if len(trig) > 1:
            bad.append(f"{r.get('short', r['id'])} ({r.get('title', '?')}): {' '.join(trig)}")
    if d.get("next_offset") is None:
        break
    off = d["next_offset"]
if bad:
    sys.exit("backlog-view: records carry more than one trigger tag — keep exactly one "
             "(`hippo set <short> tags --remove trigger:<the other>`):\n  " + "\n  ".join(bad))
PY
header=$(mktemp)
trap 'rm -f "$header"' EXIT
cat > "$header" <<'HDR'
# CodeForge backlog

格式依 autopilot `references/backlog-entry.md`；一列一件，細節放在 Pointer 指的地方。自動派工從 Status=open 且 Trigger-Type=ready 的列取下一件。本檔由 `scripts/backlog-view.sh` 從 hippo 紀錄庫產生，不要手改。

<!-- next-id: {next-id} -->
HDR
if [ "${1:-}" = --check ]; then
  exec python3 -I "$root/scripts/backlog-restore.py" check "$root" --header "$header" --order asc --backlog doc/BACKLOG.md
fi
out=$root/doc/BACKLOG.md
python3 -I "$root/scripts/backlog-restore.py" render "$root" --header "$header" --order asc --backlog doc/BACKLOG.md > "$out.tmp.$$"
mv -f "$out.tmp.$$" "$out"
