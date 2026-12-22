#!/usr/bin/env python3
# capture.py --check-env | --report <out-dir> [theme] : pane-gate toolchain helpers (the v7.5 capture mode was removed with the --v75 gate).
# Env knobs: SZ=<WxH> (size reported by --check-env, default 209x49), CAPTURE_THEME=light|dark (--report theme).
# --check-env: print the sandbox environment (tmux, harness, TERM, effective initial size) and exit; used by toolchain.test.sh.
# --report <out-dir> [theme]: run the analyzers (cjk-width + contrast256 per shot) over an existing out-dir and write report.txt; also runs automatically at the end of a capture.
import glob, importlib.util, os, re, subprocess, sys, time, uuid, shutil, json
HERE = os.path.dirname(os.path.abspath(__file__))
H = os.path.join(HERE, 'v74-keys')
sys.path.insert(0, H)
spec = importlib.util.spec_from_file_location('gaterun', H + '/run.py'); R = importlib.util.module_from_spec(spec); spec.loader.exec_module(R)
R.HERE = H
PATCH = os.path.join(HERE, 'patch_awaiting.py')
_sz = re.fullmatch(r'(\d+)x(\d+)', os.environ.get('SZ', '') or '209x49')
if not _sz:
    print('SZ must be <W>x<H>, got %r' % os.environ['SZ'], file=sys.stderr); sys.exit(2)
COLS, ROWS = int(_sz.group(1)), int(_sz.group(2))
def write_report(out, theme):
    # Post-shoot aggregation, scripted (B84): widths over every .txt in the out-dir (flat layout),
    # contrast per .ans against the shot theme, and a 3-line summary header (B87) so a delivery can
    # quote numbers without rereading the body. Returns 'ok' or 'error: ...'; never raises — a missing
    # report must not lose the shots.
    try:
        parts = ['== cjk-width ==']
        w = subprocess.run([sys.executable, '-I', os.path.join(HERE, 'cjk-width.py'), out], capture_output=True, text=True)
        parts.append(w.stdout if w.returncode == 0 else 'cjk-width failed: ' + (w.stderr or w.stdout))
        ans_files = sorted(glob.glob(os.path.join(out, '*.ans')))
        low = {}
        for ans in ans_files:
            c = subprocess.run([sys.executable, '-I', os.path.join(HERE, 'contrast256.py'), ans, theme], capture_output=True, text=True)
            parts.append('== contrast %s [%s] ==' % (os.path.basename(ans), theme))
            parts.append(c.stdout if c.returncode == 0 else 'contrast256 failed: ' + (c.stderr or c.stdout))
            if c.returncode == 0:
                for hex6, ratio in re.findall(r"\('#([0-9a-f]{6})', ([0-9.]+)\)", c.stdout):
                    low.setdefault('#' + hex6, ratio)
        over = sum(len(re.findall(r'\(\d+, \d+\)', line)) for line in w.stdout.splitlines() if '超寬列=[' in line) if w.returncode == 0 else -1
        head = ['== summary ==', 'shots=%d  超寬列=%s' % (len(ans_files), over if over >= 0 else 'cjk-width failed'),
                '低於 3.0（全部 .ans 去重）： ' + (', '.join('%s=%s' % kv for kv in sorted(low.items())) or '無')]
        open(os.path.join(out, 'report.txt'), 'w', encoding='utf-8').write('\n'.join(head + parts) + '\n')
        return 'ok'
    except Exception as e:
        return 'error: %s' % e
if sys.argv[1] == '--report':
    if len(sys.argv) < 3:
        print('usage: capture.py --report <out-dir> [light|dark]', file=sys.stderr); sys.exit(2)
    theme = sys.argv[3] if len(sys.argv) > 3 else os.environ.get('CAPTURE_THEME', 'light')
    if theme not in ('light', 'dark'):
        print('theme must be light|dark, got %r' % theme, file=sys.stderr); sys.exit(2)
    st = write_report(os.path.realpath(sys.argv[2]), theme)
    print('report', st); sys.exit(0 if st == 'ok' else 1)
if sys.argv[1] == '--check-env':
    tmux = shutil.which('tmux')
    ok = bool(tmux) and os.path.isfile(os.path.join(H, 'run.py')) and os.path.isfile(PATCH)
    print('tmux', tmux or 'MISSING'); print('harness', H, os.path.isfile(os.path.join(H, 'run.py')))
    print('patch', PATCH, os.path.isfile(PATCH))
    print('size %dx%d' % (COLS, ROWS))
    print('TERM', os.environ.get('TERM'), 'COLORTERM', os.environ.get('COLORTERM'), 'FORCE_COLOR', os.environ.get('FORCE_COLOR'))
    sys.exit(0 if ok else 1)
print('usage: capture.py --check-env | --report <out-dir> [light|dark] (the v7.5 shooting mode was removed with the --v75 gate)', file=sys.stderr); sys.exit(2)
