const assert = require('assert');
const {
  isPureExitStatusNoise,
  isHookDenialError,
  recoverySignature,
  withRepeatMeta,
  extractErrorRecoveries,
  resolveSeat,
  extractSessionMetadata,
  findCodeforgeRoot,
  hasCodeforgeDir,
  writeQueue,
} = require('./session-digest.js');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { execFileSync } = require('child_process');

// Test suite counter
let passedTests = 0;
let totalTests = 0;

function test(name, fn) {
  totalTests++;
  try {
    fn();
    console.log(`✓ ${name}`);
    passedTests++;
  } catch (err) {
    console.error(`✗ ${name}`);
    console.error(err);
  }
}

// Helper to construct recovery messages by pairing each error with a recovery success immediately
function makeRecoveryMessages(toolName, pairs) {
  const messages = [];
  let toolUseId = 1;

  for (const p of pairs) {
    // 1. Error tool_use
    const errId = `tool_${toolUseId++}`;
    messages.push({
      _role: 'assistant',
      _content: [{
        type: 'tool_use',
        id: errId,
        name: toolName,
        input: {
          file_path: p.file,
          command: p.cmd
        }
      }]
    });
    // 2. Error tool_result
    messages.push({
      _role: 'user',
      _content: [{
        type: 'tool_result',
        tool_use_id: errId,
        is_error: true,
        content: p.errorText
      }]
    });

    // 3. Success tool_use (recovery)
    const succId = `tool_${toolUseId++}`;
    messages.push({
      _role: 'assistant',
      _content: [{
        type: 'tool_use',
        id: succId,
        name: toolName,
        input: {
          file_path: p.file,
          command: p.cmd
        }
      }]
    });
    // 4. Success tool_result
    messages.push({
      _role: 'user',
      _content: [{
        type: 'tool_result',
        tool_use_id: succId,
        is_error: false,
        content: 'Success'
      }]
    });
  }

  return messages;
}

// ---------------------------------------------------------------------------
// Case 1: Pure exit code is filtered
// ---------------------------------------------------------------------------
test('Case 1: Pure exit code is filtered', () => {
  const messages = makeRecoveryMessages('Bash', 
    [{ errorText: 'Exit code 2', cmd: 'node run.js' }]
  );
  const signals = extractErrorRecoveries(messages);
  assert.strictEqual(signals.length, 0, 'Should filter out pure exit code 2');
});

// ---------------------------------------------------------------------------
// Case 2: Real format variants are all filtered
// ---------------------------------------------------------------------------
test('Case 2: Real format variants are all filtered', () => {
  const noiseVariants = [
    'Exit code 2',
    'exit status 127',
    'Command failed with exit code 2',
    'Process exited with code 1',
    'Bash command failed with exit code 2',
    'Error: Command failed with exit code 2',
    '[Error] Exit code 1',
    '(Exit code 2)',
    '  Exit code 2  ',
    'exit status: 127',
    'Command failed with exit code: 2',
  ];
  for (const variant of noiseVariants) {
    assert.strictEqual(isPureExitStatusNoise(variant), true, `Should identify "${variant}" as noise`);
  }
});

// ---------------------------------------------------------------------------
// Case 3: Short real errors are not killed
// ---------------------------------------------------------------------------
test('Case 3: Short real errors are not killed', () => {
  const realErrors = [
    'ENOENT',
    'EACCES',
    'Killed',
    'not found',
    'SIGTERM',
    'Error: ENOENT',
  ];
  for (const error of realErrors) {
    assert.strictEqual(isPureExitStatusNoise(error), false, `Should NOT identify "${error}" as noise`);
  }
});

// ---------------------------------------------------------------------------
// Case 4: Multiline with noise template and real error is not killed
// ---------------------------------------------------------------------------
test('Case 4: Multiline with noise template and real error is not killed', () => {
  const errorText = "Exit code 1\nTypeError: foo is undefined";
  assert.strictEqual(isPureExitStatusNoise(errorText), false, 'Should NOT identify multiline with real error as noise');
});

// ---------------------------------------------------------------------------
// Case 5: Class B cross-file aggregation
// ---------------------------------------------------------------------------
test('Case 5: Class B cross-file aggregation', () => {
  const errors = [
    { errorText: 'File has not been read yet', file: 'src/a.js' },
    { errorText: 'File has not been read yet', file: 'src/b.js' },
    { errorText: 'File has not been read yet', file: 'src/c.js' },
    { errorText: 'File has not been read yet', file: 'src/d.js' },
    { errorText: 'File has not been read yet', file: 'src/e.js' },
    { errorText: 'File has not been read yet', file: 'src/f.js' },
  ];
  const messages = makeRecoveryMessages('Bash', errors);
  const signals = extractErrorRecoveries(messages);
  
  assert.strictEqual(signals.length, 1, 'Should aggregate to 1 signal');
  assert.strictEqual(signals[0].error, 'File has not been read yet');
  assert.strictEqual(
    signals[0].context.includes('[repeat_count=6 same_session=true files=6]'),
    true,
    `Context should contain correct marker, got: ${signals[0].context}`
  );
});

// ---------------------------------------------------------------------------
// Case 6: count === 1 has no marker
// ---------------------------------------------------------------------------
test('Case 6: count === 1 has no marker', () => {
  const errors = [{ errorText: 'File has not been read yet', file: 'src/a.js' }];
  const messages = makeRecoveryMessages('Bash', errors);
  const signals = extractErrorRecoveries(messages);
  
  assert.strictEqual(signals.length, 1);
  assert.strictEqual(signals[0].context || '', '', 'Context should remain clean or unchanged without repeat marker');
});

// ---------------------------------------------------------------------------
// Case 7: Long common prefix different errors are not false-merged
// ---------------------------------------------------------------------------
test('Case 7: Long common prefix different errors are not false-merged', () => {
  const rawError1 = "failed to run custom build command for crate-A and it exited with some detailed rust compiler error because of lifetime issue";
  const rawError2 = "failed to run custom build command for crate-B and it exited with some detailed rust compiler error because of lifetime issue";
  const sig1 = recoverySignature('Bash', rawError1);
  const sig2 = recoverySignature('Bash', rawError2);
  assert.notStrictEqual(sig1, sig2, 'Signatures should differ for different crates');
});

// ---------------------------------------------------------------------------
// Case 8: Error code tokens are preserved
// ---------------------------------------------------------------------------
test('Case 8: Error code tokens are preserved', () => {
  assert.notStrictEqual(
    recoverySignature('Bash', 'HTTP 500 Internal Server Error'),
    recoverySignature('Bash', 'HTTP 404 Not Found'),
    'HTTP 500 and 404 should have different signatures'
  );
  assert.notStrictEqual(
    recoverySignature('Bash', 'error: E0277 trait bound not satisfied'),
    recoverySignature('Bash', 'error: E0308 mismatched types'),
    'E0277 and E0308 should have different signatures'
  );
});

// ---------------------------------------------------------------------------
// Case 9: Same error with different path/line numbers should merge
// ---------------------------------------------------------------------------
test('Case 9: Same error with different path/line numbers should merge', () => {
  const sig1 = recoverySignature('Bash', 'error at /a/foo.rs:12:3: compiler crash');
  const sig2 = recoverySignature('Bash', 'error at /b/foo.rs:88:1: compiler crash');
  assert.strictEqual(sig1, sig2, 'Should normalize path and line numbers and merge');
});

// ---------------------------------------------------------------------------
// Case 10: Different tools do not merge
// ---------------------------------------------------------------------------
test('Case 10: Different tools do not merge', () => {
  const sig1 = recoverySignature('Read', 'some error');
  const sig2 = recoverySignature('Bash', 'some error');
  assert.notStrictEqual(sig1, sig2, 'Signatures should include tool name');
});

// ---------------------------------------------------------------------------
// Case 11: Filtering happens before aggregation
// ---------------------------------------------------------------------------
test('Case 11: Filtering happens before aggregation', () => {
  const errors = [
    { errorText: 'Exit code 2', cmd: 'node run.js' },
    { errorText: 'Exit code 2', cmd: 'node run.js' },
    { errorText: 'TypeError: undefined is not a function', cmd: 'node test.js' }
  ];
  const messages = makeRecoveryMessages('Bash', errors);
  const signals = extractErrorRecoveries(messages);
  
  assert.strictEqual(signals.length, 1);
  assert.strictEqual(signals[0].error, 'TypeError: undefined is not a function');
  assert.strictEqual(signals[0].context || '', '', 'Filtered errors should not contribute to repeat count');
});

// ---------------------------------------------------------------------------
// Case 12: Signature uses raw error, not truncated error
// ---------------------------------------------------------------------------
test('Case 12: Signature uses raw error, not truncated error', () => {
  const base = 'a'.repeat(300);
  const error1 = base + 'x';
  const error2 = base + 'y';
  const sig1 = recoverySignature('Bash', error1);
  const sig2 = recoverySignature('Bash', error2);
  assert.notStrictEqual(sig1, sig2, 'Signatures must differ because tail character is different in raw text');
});

// ---------------------------------------------------------------------------
// Case 13: Path detector does not eat slash phrases like read/write
// ---------------------------------------------------------------------------
test('Case 13: Path detector does not eat slash phrases like read/write', () => {
  const sig1 = recoverySignature('Bash', 'read/write permission denied');
  const sig2 = recoverySignature('Bash', 'read/execute permission denied');
  assert.notStrictEqual(sig1, sig2, 'read/write and read/execute must not be normalized to <path> and merged');
});

// ---------------------------------------------------------------------------
// Case 14: Relative paths are normalized and merged
// ---------------------------------------------------------------------------
test('Case 14: Relative paths are normalized and merged', () => {
  const errors = [
    { errorText: 'src/foo.rs:1:1 error X', file: 'src/foo.rs' },
    { errorText: 'lib/foo.rs:9:9 error X', file: 'lib/foo.rs' },
  ];
  const messages = makeRecoveryMessages('Bash', errors);
  const signals = extractErrorRecoveries(messages);

  assert.strictEqual(signals.length, 1, 'Should merge relative paths');
  assert.strictEqual(
    signals[0].context.includes('[repeat_count=2 same_session=true files=2]'),
    true,
    'Context should indicate repeat count of 2 and files count of 2'
  );
});

// ---------------------------------------------------------------------------
// Case 15: _rawError must not leak in the output signals
// ---------------------------------------------------------------------------
test('Case 15: _rawError must not leak in the output signals', () => {
  const errors = [
    { errorText: 'File has not been read yet', file: 'src/a.js' },
    { errorText: 'File has not been read yet', file: 'src/b.js' },
  ];
  const messages = makeRecoveryMessages('Bash', errors);
  const signals = extractErrorRecoveries(messages);

  assert.strictEqual(signals.length, 1);
  assert.strictEqual(signals[0]._rawError, undefined, 'Output signal must not contain _rawError');
});

// ---------------------------------------------------------------------------
// Case 16: 主流程聚合用 raw _rawError，非 truncated error（gpt-5.5 impl review）
// 兩筆 error 前 300 字相同、第 301+ 字不同：truncate(300) 後 error 欄相同，
// 但 _rawError 不同 → signature 不同 → 不誤併（若 bug 用 truncated 會併成 1）。
// ---------------------------------------------------------------------------
test('Case 16: aggregation uses raw _rawError not truncated error', () => {
  const common = 'X'.repeat(300);
  const errors = [
    { errorText: common + 'AAA-distinct-tail', file: 'src/a.js' },
    { errorText: common + 'BBB-distinct-tail', file: 'src/b.js' },
  ];
  const messages = makeRecoveryMessages('Bash', errors);
  const signals = extractErrorRecoveries(messages);
  assert.strictEqual(signals.length, 2,
    'Must NOT merge: first 300 chars equal but raw tails differ — proves signature uses _rawError');
});

// ---------------------------------------------------------------------------
// Case 17: count===1 路徑也 delete _rawError（out===原 signal 參考）
// ---------------------------------------------------------------------------
test('Case 17: _rawError deleted on count===1 path', () => {
  const messages = makeRecoveryMessages('Bash',
    [{ errorText: 'Some real singular error here', file: 'src/x.js' }]
  );
  const signals = extractErrorRecoveries(messages);
  assert.strictEqual(signals.length, 1);
  assert.strictEqual(signals[0]._rawError, undefined,
    'count===1 output signal must not contain _rawError');
});

// ---------------------------------------------------------------------------
// Case 18: 同檔重複（fileCount=1）marker 無 files= 段（plan 刻意設計）
// ---------------------------------------------------------------------------
test('Case 18: same-file repeat marker omits files= segment', () => {
  const errors = [
    { errorText: 'Repeated identical error', file: 'src/dup.js' },
    { errorText: 'Repeated identical error', file: 'src/dup.js' },
    { errorText: 'Repeated identical error', file: 'src/dup.js' },
  ];
  const messages = makeRecoveryMessages('Bash', errors);
  const signals = extractErrorRecoveries(messages);
  assert.strictEqual(signals.length, 1);
  assert.ok(signals[0].context.includes('[repeat_count=3 same_session=true]'),
    'marker must carry repeat_count=3');
  assert.ok(!signals[0].context.includes('files='),
    'fileCount=1 must omit files= segment (deliberate plan design)');
});

// ---------------------------------------------------------------------------
// Case 19: PreToolUse hook denials and zsh nomatch are filtered (PM 01M7C8NM)
// ---------------------------------------------------------------------------
test('Case 19: PreToolUse hook denials and zsh nomatch are filtered', () => {
  const hookErrors = [
    'PreToolUse:Bash hook error: blocked bare ls',
    'Blocked by bash-footgun-guard: pkill -f matches self',
    'bash-launch-guard denied backgrounded command',
    'depth0-delegate-gate: depth-0 agent cannot edit directly',
    'zsh:1: no matches found: *.rs',
  ];
  for (const errorText of hookErrors) {
    assert.strictEqual(
      isHookDenialError(errorText),
      true,
      `Should identify "${errorText}" as hook denial / shell nomatch`
    );
  }
  const messages = makeRecoveryMessages(
    'Bash',
    hookErrors.map(errorText => ({ errorText, cmd: 'ls' }))
  );
  const signals = extractErrorRecoveries(messages);
  assert.strictEqual(signals.length, 0, 'Hook denials must not be extracted as error-recovery');

  assert.strictEqual(
    isHookDenialError('error[E0308]: mismatched types in src/main.rs'),
    false,
    'Real compiler error must not be treated as hook denial'
  );
});

// ---------------------------------------------------------------------------
// Case 20: extractSessionMetadata & resolveSeat (P1 L0 metadata)
// ---------------------------------------------------------------------------
test('Case 20: extractSessionMetadata extracts session_id, time range, and model', () => {
  const entries = [
    { sessionId: 'sess-from-transcript', timestamp: '2026-11-23T02:10:00Z' },
    { timestamp: '2026-11-23T02:00:00Z', message: { role: 'user', content: [] } },
    { timestamp: '2026-11-23T02:25:30Z', message: { role: 'assistant', model: 'claude-sonnet-4-5', content: [] } },
    { timestamp: 'not-a-date', message: { role: 'assistant', model: '<synthetic>', content: [] } },
  ];
  const meta = extractSessionMetadata(entries, undefined);
  assert.strictEqual(meta.session_id, 'sess-from-transcript');
  assert.strictEqual(meta.time_start, '2026-11-23T02:00:00Z');
  assert.strictEqual(meta.time_end, '2026-11-23T02:25:30Z');
  assert.strictEqual(meta.model, 'claude-sonnet-4-5');

  const withStdinId = extractSessionMetadata(entries, 'sess-from-stdin');
  assert.strictEqual(withStdinId.session_id, 'sess-from-stdin');

  assert.strictEqual(resolveSeat({ CODEFORGE_SEAT: 'seat-alpha.local', FLEET_ADDRESS: 'other' }), 'seat-alpha.local');
  assert.strictEqual(resolveSeat({ FLEET_ADDRESS: 'lane-beta.local' }), 'lane-beta.local');
  assert.strictEqual(resolveSeat({}), null);
});

// Digest root (PM 01M888T3SD / 01M888TFHT): same rule as db::resolve_project_dir.
function tmpHome() {
  const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'cf-root-')));
  const home = path.join(base, 'home');
  fs.mkdirSync(path.join(home, '.codeforge', 'brain'), { recursive: true });
  return home;
}

function gitIn(dir, args) {
  const env = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' };
  for (const k of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_COMMON_DIR']) delete env[k];
  execFileSync('git', ['-C', dir, ...args], { env, stdio: 'ignore' });
}

test('digest root: no own .codeforge -> no digest, never the home brain dir', () => {
  const home = tmpHome();
  const proj = path.join(home, 'projects', 'plain');
  fs.mkdirSync(proj, { recursive: true });
  assert.strictEqual(findCodeforgeRoot(proj, { home }), null);
});

test('digest root: a sandbox HOME beside the project never reaches a .codeforge above it', () => {
  const base = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'cf-root-')));
  const home = path.join(base, 'home');
  const proj = path.join(base, 'proj');
  fs.mkdirSync(path.join(base, '.codeforge', 'brain'), { recursive: true });
  fs.mkdirSync(home, { recursive: true });
  fs.mkdirSync(proj, { recursive: true });
  assert.strictEqual(findCodeforgeRoot(proj, { home }), null);
});

test('digest root: own .codeforge found from the root and from a subdir', () => {
  const home = tmpHome();
  const proj = path.join(home, 'projects', 'app');
  fs.mkdirSync(path.join(proj, '.codeforge'), { recursive: true });
  fs.mkdirSync(path.join(proj, 'src', 'deep'), { recursive: true });
  assert.strictEqual(findCodeforgeRoot(proj, { home }), proj);
  assert.strictEqual(findCodeforgeRoot(path.join(proj, 'src', 'deep'), { home }), proj);
});

test('digest root: a worktree uses its main clone .codeforge', () => {
  const home = tmpHome();
  const main = path.join(home, 'projects', 'app');
  const wt = path.join(home, 'projects', 'app-wt');
  fs.mkdirSync(main, { recursive: true });
  gitIn(main, ['init', '-q', '-b', 'develop']);
  gitIn(main, ['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '--allow-empty', '-m', 'init']);
  gitIn(main, ['worktree', 'add', '-q', wt, '-b', 'wt']);
  assert.strictEqual(findCodeforgeRoot(wt, { home }), null, 'main clone has no .codeforge yet');
  fs.mkdirSync(path.join(main, '.codeforge'));
  assert.strictEqual(findCodeforgeRoot(wt, { home }), main);
});

// B17: writeQueue 改原子寫(temp + rename)後,寫入讀回一致且不留 .tmp 殘留。
test('Case 16: writeQueue atomic write - content lands, no tmp leftover', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'b17-queue-'));
  const queuePath = path.join(tmp, 'improvement-queue.json');
  writeQueue({ version: 1, items: [{ id: 'a' }] }, queuePath);
  const onDisk = JSON.parse(fs.readFileSync(queuePath, 'utf8'));
  assert.strictEqual(onDisk.version, 1);
  assert.strictEqual(onDisk.items.length, 1);
  assert.strictEqual(onDisk.items[0].id, 'a');
  const leftovers = fs.readdirSync(tmp).filter(f => f.endsWith('.tmp'));
  assert.deepStrictEqual(leftovers, [], 'no .tmp residue after successful write');
});

// B17: hasCodeforgeDir 對 ENOENT(非 repo 目錄)回 false;真實存在且為目錄才回 true。
test('Case 17: hasCodeforgeDir ENOENT vs present', () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'b17-cfd-'));
  assert.strictEqual(hasCodeforgeDir(tmp), false, 'no .codeforge dir = false (ENOENT, silent)');
  fs.mkdirSync(path.join(tmp, '.codeforge'));
  assert.strictEqual(hasCodeforgeDir(tmp), true, 'real .codeforge dir = true');
});

console.log(`\nTests completed: ${passedTests}/${totalTests} passed.`);
if (passedTests === totalTests) {
  console.log('ALL TESTS PASSED!');
  process.exit(0);
} else {
  console.error('SOME TESTS FAILED!');
  process.exit(1);
}
