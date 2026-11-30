# Environment — CodeForge

<!-- last-verified: 2026-06-22 -->

## rustfmt drift — format via pinned `scripts/fmt.sh`, never bare `cargo fmt`

**Date**: 2026-06-23
**Problem**: 14 files silently drifted out of fmt-compliance. Root cause: both
local default and CI used a *rolling* `stable` rustfmt; code committed under an
older stable was re-wrapped (`format!`/`say()`/`assert_eq!` long-line wrapping)
by a newer stable. RFC 2437 explicitly refuses formatting stability *across*
toolchain versions — only *within* one version. So unpinned stable + "nobody
re-ran fmt" = accumulating drift; CI `fmt` job goes red on the next stable bump.
**Solution**: `scripts/fmt.sh` — single source of the rustfmt toolchain version
(`PIN`), self-installs it, formats via `cargo +$PIN fmt` (`+toolchain` override =
highest rustup precedence → pins ONLY formatting). Build/test/clippy stay on
rolling stable; MSRV stays in `Cargo.toml` `rust-version` (NO `rust-toolchain.toml`
— a `channel` pin there would drag the whole build onto the fixed version, the
thing this repo avoids; and dtolnay/rust-toolchain doesn't read the toml anyway).
CI `fmt` job runs `./scripts/fmt.sh --check` (non-bypassable backstop); S/L/H
quality gates run it too. **Never run a bare `cargo fmt`** — it uses your default
toolchain's rustfmt and re-introduces drift. Bump `PIN` deliberately in a
dedicated commit that re-runs `./scripts/fmt.sh` repo-wide.
**Sibling drift — clippy (handle differently: fix-forward, do NOT pin)**: the same
rolling-stable bump that drifted fmt also surfaced 5 new `cargo clippy -D warnings`
errors on previously-clean code (2× `nonminimal_bool`, 1× `trim_split_whitespace`,
2× `incompatible_msrv`). Unlike fmt, lints must be **fixed forward**, never pinned to
an old clippy — new lints are valuable. clippy reads `rust-version` from Cargo.toml,
so the CI `clippy` job IS the MSRV guard. Build/clippy stay on rolling stable on
purpose — only fmt is pinned.
**MSRV lint flips both ways** (`u64::is_multiple_of` saga): at MSRV 1.85, clippy's
`incompatible_msrv` *forbids* `is_multiple_of` (stable since 1.87) → fixed to `% n == 0`.
Then adding `self_update` pulled `time 0.3.51` (MSRV 1.88) → bumped declared MSRV to
1.88 → clippy's `manual_is_multiple_of` then *requires* `is_multiple_of` back. Lesson:
the same API can be lint-forbidden or lint-required purely by the declared MSRV; keep
code idioms in sync with `Cargo.toml` `rust-version`, and re-run clippy after any MSRV bump.
**Related**: deterministic-gate family — see `gate-patterns.md` (确定性 > 記憶);
fmt is now a script-driven deterministic gate like `check-doc-drift.py` / `check-cjk-safe.sh`.

## 加新 dep 會撞 `cargo deny check licenses`（CI-only gate，本機 local gate 沒跑）

**Date**: 2026-06-23
**Problem**: merge `self_update`（ureq+rustls backend）後 CI `cargo deny` job 紅 ——
ureq 帶進 `webpki-roots`（TLS trust anchors），license 是 `CDLA-Permissive-2.0`，不在
`deny.toml` allowlist。本機 quality gate（fmt/check/clippy/test/doc-drift/cjk-safe）**沒含
cargo-deny**（沒裝），所以本機全綠、CI 才紅 → 紅了 main 一輪。
**Solution**: 加 license 到 `deny.toml` allow（CDLA-Permissive-2.0 是 permissive、
redistribution-safe）。**加任何 dep 後，push 前先本機 `cargo deny check licenses`**
（`cargo install cargo-deny --locked` 一次）。多數 `A OR B` 授權只要有一個 allowed 就過；
真正會卡的是**單一非標準 license**（webpki-roots=CDLA、ring 的自訂 license 等）。
注意：self_update 0.44 的 reqwest backend 要 reqwest 0.13（≠ 專案的 0.12）會拉第二份，
故維持 ureq backend。
**Related**: hosted CI 已在 G38（2026-11-03）退役；`scripts/check-all.sh` 是 merge gate，含 `cargo deny check licenses`。

## `install --all` 在 statusLine 衝突時會整個 bail（hooks 沒裝）

**Date**: 2026-06-23
**Problem**: `install::run` 先 patch statusLine、再 patch hooks，settings 最後才原子寫入。
若使用者已有非-codeforge 的 statusLine 且沒帶 `--force`，`patch_statusline` 會在 hooks
區塊**之前** `bail!` → 整個 `install --all` 中止，**global hooks（dream→ship / recall /
cleanupPeriodDays）一個都沒裝**。`codeforge bootstrap` 第一版直接用 `install --all`，在
這個常見情況下等於沒裝 pipeline，卻只報一個軟 warning（review 抓到的 MAJOR）。
**Solution**: 在 install 上組合時，若要 hooks 一定要落地、又不想 clobber 既有 statusLine：
`install --all` 失敗就 fallback `install --hooks`（hooks-only 不碰 statusLine）。bootstrap
step 1 即如此（`src/cli/bootstrap.rs` step1_lines）。warning + `--force` 只針對 statusLine。
**Related**: best-effort orchestrator 設計 —— 每步錯誤隔離、報告後續跑、最後彙整 needing-attention。

## `~/.cargo/bin` not on PATH for Claude Code spawned shells

**Date**: 2026-05-15
**Problem**: `codeforge statusline` configured in `~/.claude/settings.json`
as `"command": "codeforge statusline"` silently fails for users who
installed rustup with `--no-modify-path` (or whose dotfiles lack a cargo
PATH block). The Bash tool spawns non-interactive shells that don't
fully source `~/.zshrc`, so `~/.cargo/bin` isn't on PATH → `codeforge`
not found → Claude Code shows no statusline at all (no error visible).
**Solution**: `codeforge install` (shipped this session) writes the
binary's absolute path via `std::env::current_exe()` into settings.json.
Works regardless of PATH.

## Hook scripts under `.claude/scripts/` have different scopes

**Date**: 2026-05-15 | **Re-verified/updated**: 2026-06-22
**Problem**: 4 scripts (`emit-session`, `session-digest`,
`check-improvements`, `check-dev-flow`) sit in the same dir but only 2
are project-agnostic. `check-improvements.js` and `check-dev-flow.js`
hardcode codeforge's repo layout and would noise-fail in any
non-codeforge session.
**Solution (as-shipped, verified 2026-06-22 against `src/cli/install.rs`)**:
- `codeforge install --hooks`/`--all` → **global** `~/.claude/settings.json`,
  across **3 hook types**: SessionStart (`emit-session` + `codeforge memory
  context --hook` local-recall injector), SessionEnd (`emit-session` +
  `session-digest` + `codeforge dream --quiet` → `codeforge ship --no-hook`
  memory pipeline), PreCompact (`session-digest`). Also writes top-level
  `cleanupPeriodDays = 3650` (v0.0.7+: only on a local settings.json; a shared
  one — symlink or git-tracked — needs `--cleanup-period-days`). v0.0.7+ hook
  commands are `codeforge hook <name>` (no path/version), marker `codeforge@1`.
- `codeforge install --project-hooks` (**shipped**, not "planned") → the 2
  clone-only dev hooks: `check-improvements` (SessionStart) +
  `check-dev-flow` (PreToolUse), to `$CWD/.claude/settings.json`.
- `codeforge uninstall` reverses both (top-level subcommand, not a flag).

## codeforge init 目錄

**Date**: 2026-04-14
**Problem**: 在 sibling repo（例如 `~/projects/<other-repo>/`）執行 `codeforge init` 會把 `.codeforge/` 建在那個 repo，不是目標專案。
**Solution**: 先 `cd ~/projects/<target-repo>/` 再執行 `codeforge init`，或用 `CODEFORGE_DIR` env var 指定。

## codeforge git repo 需要獨立 git config（⚠️ SUPERSEDED 2026-06-22）

**Date**: 2026-04-14 | **Superseded**: 2026-06-22
**Problem**: 第一次 clone 後 repo 無 `user.email`/`user.name`，`git commit` 報 `Author identity unknown`。
**❌ 舊解（不要用）**: `git config user.email "..."` 改 repo config —— 會跨 session 持續、且 codeforge 需要 noreply email（非個人 email）。
**✅ 現行解**: 用 per-command `-c` override，見下方「Per-command git identity override」條目。codeforge commit 一律 `git -c user.email=<帳號的 GitHub noreply 位址> -c user.name=<GitHub 使用者名稱> commit ...`（GitHub email privacy 會擋操作員的個人信箱）。**不改 config。**

## `gh repo create --push` 含 GitHub Actions workflow 需要 `workflow` scope

**Date**: 2026-05-05 | **Context**: 第一次把 codeforge repo push 到 public GitHub
**Problem**: `gh repo create cookys/codeforge --public --source=. --remote=origin --push` 建好 repo 但 push main 被拒：
```
! [remote rejected] HEAD -> main (refusing to allow an OAuth App to create or update workflow `.github/workflows/ci.yml` without `workflow` scope)
```
gh CLI 預設 OAuth token scopes 是 `repo, gist, read:org` — 沒有 `workflow`。GitHub 對 `.github/workflows/*` 強制要求專用 `workflow` scope。
**Solution**: 互動式刷新加 scope（user 自己跑，因要瀏覽器 + one-time code）：
```bash
gh auth refresh -s workflow
# → 印 one-time code → 開瀏覽器 → 確認 → Authentication complete
git push -u origin main && git push origin <tag>
```
**When this fires**: 任何 repo 含 `.github/workflows/*.yml` 第一次 push 到 GitHub。Repo 已建（即使 push 失敗）— 重 push 即可，不需重 create。

## Per-command git identity override（HARD RULE 合規 commit）

**Date**: 2026-05-15 | **Context**: Mnemos repo（剛 rename 自 personal-knowledge-base）首次 commit 時報 `Author identity unknown`。MEMORY.md HARD RULE「NEVER update the git config」禁止用 `git config user.email "..."` 解。
**Problem**: Fresh clone / 剛 rename 的 repo 沒有 git config，commit 失敗：
```
fatal: unable to auto-detect email address (got 'codepower@hostname.(none)')
```
傳統解法（修 repo-local config）違反 HARD RULE — config 一改就跨 session 持續，且不同 repo 該用不同 identity（PKB 用操作員的公司信箱、codeforge 用帳號的 GitHub noreply 位址）。
**Solution**: 用 `-c` 在 commit 那條 command 上臨時 inject identity，不寫進 config：
```bash
git -c user.name=<名稱> -c user.email=<公司信箱> commit -m "..."
```
每次 commit 都帶 `-c`，hash 出來的 author 就是當下指定的 identity，repo config 始終保持原狀。
**When this fires**:
- 任何剛 clone / 剛 rename / 剛 init 的 repo，**第一次 commit 之前**
- 多 repo 各自不同 identity 的場景（GitHub no-reply email vs personal email vs work email）
- 若 user 明確要求 "set git config for this repo permanently"，才允許 modify config — 預設一律走 `-c` override
**⚠ codeforge 必須用 noreply email**（2026-06-17 踩到）：codeforge push 到 `github.com/cookys/codeforge` 時，GitHub 開了 **email privacy**，用操作員的個人信箱 commit 會在 `git push` 被擋（`push declined due to email privacy restrictions`）。**commit 當下就要帶** `-c user.email=<帳號的 GitHub noreply 位址>`（origin 既有 commit 全用此 email，`git log origin/main --format=%ae` 可確認）。若已用 gmail commit 了才發現，補救：`FILTER_BRANCH_SQUELCH_WARNING=1 git filter-branch -f --env-filter '...gmail→noreply...' origin/main..HEAD` 重寫該範圍 author/committer email 再 push。
**Related**: `codeforge git repo 需要獨立 git config` 條目歷史紀錄；MEMORY.md HARD RULE「NEVER update the git config」

## `git tag v*.*.*` 會觸發 release.yml 發布 pipeline（不可逆對外動作）

> **已過時（G38，2026-11-03）**：`.github/workflows` 已刪除，推 tag 不再觸發任何 pipeline。release 改由
> `scripts/release-local.sh` 建 draft、操作者手動發布。以下保留作為歷史紀錄。

**Date**: 2026-06-22 | **Context**: doc-drift audit 抓到 version-sync drift（Cargo.toml 0.0.5 但無對應 git tag / CHANGELOG section），一度想打 `v0.0.5` tag「對齊」
**Problem**: `.github/workflows/release.yml` 觸發是 `on: push: tags: 'v*.*.*'` —— 推一個 `vX.Y.Z` tag 會**啟動全平台 build + 發 GitHub release**（對外、不可逆）。為了清 doc-audit 的「無 tag」findings 而打 tag，會誤觸發真正的 release。
**Solution**: **不要為了文件一致性打 release tag**。改用 doc 揭露 pending 狀態（CHANGELOG `[Unreleased]` 註明「Cargo.toml 已 bump 到 X.Y.Z、未 tag」）。tag 留給真正發版的刻意動作。autopilot 同理（也 release-on-tag）。
**When this fires**: 任何「想打 tag 對齊版號 / 補歷史 tag」的念頭 —— 先 `grep -A3 "^on:" .github/workflows/release.yml` 確認觸發條件。
**Related**: doc-drift system（auto-memory `reference_doc_drift_system.md`）；`version-sync` 是 `scripts/check-doc-drift.py` 的檢查項

## settings.json symlink atomic write / hook command forwarder subcommand / shared dotfiles settings
**Date**: 2026-11-02 | **Context**: B35 — 一台機器的 `~/.claude/settings.json` 是 symlink 指到進版控、多機共用的 dotfiles；v0.0.6 的 install 對它不安全
**Problem**: (1) tmp + `rename(2)` 寫到 symlink 路徑會把**連結本身**換成一般檔：dotfiles 沒更新、本機悄悄脫鉤（沒有任何錯誤）。(2) hook command 寫 `node <data_local_dir>/codeforge/hooks/<ver>/x.js` → 每台機器（macOS 是 `~/Library/Application Support`）、每個版本都不同；marker `codeforge@<ver>` 讓每次升版都改動共用檔。(3) `Path::exists()` 對 dangling symlink 回 false → dry-run 當空檔印假成功、uninstall 說「沒事可做」。(4) `git ls-files --error-unmatch` 沒設 `Stdio::null()` 會把英文 `fatal:` 漏給使用者；繼承的 `GIT_DIR` 等會讓 `-C` 指錯 repo。
**Solution**: 寫入先 `canonicalize` 到最終 target，tmp 放 target 同目錄、`sync_all`、rename 到 target、失敗刪 tmp；dangling 在讀取前就報錯。hook 改 `codeforge hook <name>` 子命令：binary 內嵌腳本、落地到私有版本快取再 `node` 執行，stdin/exit code 原樣轉發，轉發器自身錯誤一律 exit 1（clap 用法錯誤也要攔，否則是 2 = Claude Code blocking）。global marker 改契約版號 `codeforge@1`（`--project-hooks` 保持帶版號）。共用檔（symlink 或 git 追蹤）不寫 `cleanupPeriodDays`，要 `--cleanup-period-days`。共用檔升級順序：每台先 self-update，再提交改寫後的設定（舊 binary 沒有 `hook` 子命令 → exit 2 會擋 PreCompact）。
**Related**: `src/cli/install.rs`、`src/cli/hook.rs`、`doc/plans/2026-11-01-install-stable-paths.md`

## hippo 是 per-clone store / committed body 不可删 / 私有外洩閘門會掃 .hippo bodies
**Date**: 2026-11-28 | **Context**: B88 backlog 列登記，在 worktree 建紀錄後到主 clone `hippo set` 報 not-found；隨後 pre-push 被私有外洩閘門擋
**Problem**: (1) `.hippo/` 是每個 clone（含 worktree）各自的追蹤目錄：在 worktree 跑 `hippo new`，紀錄落在該 worktree，主 clone 看不到（`hippo set <id>` → not-found，兩邊生成的 BACKLOG 视图也不同）。(2) hippo 無 `delete`；已提交的 body 檔被删時 pre-commit 的 hippo 檢查會擋（"a committed body file was removed or changed"），`hippo doctor --restore-ops` 會把檔還原回來。(3) 私有外洩閘門（pre-push）掃整個 public tree **包含 .hippo bodies**：backlog 內文引用 host 名（denylist token）會整推被擋，且 `hippo edit` 換內文後**舊 hash 的 body 檔仍在 commit 裡**，擋不變。
**Solution**: 紀錄的建立/關閉/修改一律在主 clone 跑。未推送的紀錄提交要撤銷時：`git reset <base>`（紀錄檔變 untracked）→ 刪檔 → 重新 `hippo new` → 重新提交；已推送就發更正提交、別刪 body。寫 backlog 內文引用實例時改寫 host 名（例：「accounts[2] 所在 host 的 snapshot」）。
**hippo new 旗標語意**（2026-11-29 補）：kind 是**位置參數**（`hippo new issue …`），不是 `--kind`；`--trigger`／`--effort`／`--area`／`--pointer` 都不是旗標（會 `unknown flag`）——trigger／effort／origin 走 `--tag trigger:ready --tag effort:s --tag origin:manual`，pointer 寫進 body。provenance 要用 `hippo set <short> provenance --kind autopilot-backlog --value B96 --locator 'doc/BACKLOG.md#B96'`（三個都必填）才會進生成的 BACKLOG；`hippo close <short>` 不帶 `--note`。
**新建紀錄要整份 store 入庫**（2026-11-29 補）：`hippo new` 會同時產生 `.hippo/ops/<id>.jsonl`、`.hippo/bodies/<hash>.md`、`.hippo/records/<id>.md` 三個檔（後兩個 untracked）。提交只 `git add .hippo/ops/` 會被 hippo pre-commit 擋（`body-missing`＋`header-mismatch`）→ store 提交一律 `git add .hippo/`（外加重新生成的 `doc/BACKLOG.md`）。
**私有外洩閘門也掃 Rust 測試碼**（2026-11-29 補）：denylist 收的是 host／org 名等 token 的 hash，**整棵 public tree 都掃**，不只 .hippo bodies。Rust 測試 fixture 把 org 寫成某個真實 host 名（本身即 denylist token）會讓 `check-private-leaks` 報 `denylisted token`、check-all 紅。修法：fixture 用中性字串（`"acme"`），別拿真實 host／org 名當時段值。
**When this fires**: 在 worktree 裡碰 hippo、想刪 hippo 紀錄、`hippo new`/`hippo set` 報 unknown flag 或 not-found、store 提交被 body-missing 擋、pre-push 私有外洩檢查指到 `.hippo/bodies/*` **或 `src/**.rs:NNN`**、或 check-all 的 private-leaks 指到測試檔。
**Ready 列計數**（2026-11-29 補）：生成的 `doc/BACKLOG.md` 欄位是粗體 `**Status**: open`／`**Trigger-Type**: ready`，逐 block（`\n### ` 切）解析要比對 `\*\*Status\*\*:\s*open`，用裸 `Status:\s*open` 會恆為 0。
**Related**: `doc/BACKLOG.md` 由 `scripts/backlog-view.sh` 生成；下條 worktree `cd` 殘留

## Bash 工具的 `cd` 會跨呼叫殘留 → 合併後的 close commit 錯落到 worktree 分支
**Date**: 2026-11-29 | **Context**: B95 結案鏈，主 clone `merge --no-ff` 後要在 develop 提交 close commit
**Problem**: Claude Code 的 Bash 工具在主 session 內 `cd` 成功且結束於工作目錄時，cwd 會**帶到下一次呼叫**。一輪 `cd .claude/worktrees/<slug> && …doc-drift…` 之後，沒帶 `-C` 的 `git add && git commit`（close commit）跑在**該 worktree 分支**上、不是 develop。結果 `git push origin develop` 推的是主 clone 的 develop（不含 close commit），close 內容滯留在已合併的功能分支上，origin/develop 短了一筆、store 與 view 暫時不一致。
**Solution**: 對主 clone 的每個 git 操作一律用 `git -C ~/projects/codeforge …`，不靠前一次 `cd` 的殘留 cwd；commit 前先 `git -C <主clone> branch --show-current` 確認在 develop。已經錯落功能分支時：主 clone `git cherry-pick <close-sha>` 回到 develop，再推（close commit 內容與已合併的 merge 不衝突）。
**When this fires**: 合併後要在 develop 提交、但前一個呼叫 `cd` 進了 worktree；或 push 後發現 origin/develop 少了 close／登記那筆。
**Related**: 上條 hippo store；repo 規則「主 clone 永遠停 develop」

## lane-run.sh dispatch 只認三個旗標，引擎在腳本內寫死
**Date**: 2026-11-29 | **Context**: B39/k39ykbz 派 codex 實作
**Problem**: `lane-run.sh dispatch <brief> --branch B --base BASE` 只接受這三個選項，多傳 `--runner`/`--model`/`--pin-reason` 會 `unknown dispatch option` rc=2 **秒敗**；背景包裝的 exit 碼若被 `; echo` 吃掉看起來像成功，結果一個小時「等引擎」其實引擎從未開跑。
**Solution**: dispatch 子命令不要傳引擎旗標——lane-run 內部（:99）已寫死 `--runner codex --model gpt-6.1-sol --effort high --no-verify-tip --no-campaign`。要換引擎/模型就直接繞過 lane-run 直呼 dispatch-hetero.sh（自帶 worktree 管理）。派工送出後用**完成通知**確認存活，首次失敗通常秒死、通知會立刻到。
**When this fires**: 呼叫 lane-run dispatch 帶任何非白名單旗標時。
**Related**: memory [[dispatch-hetero-and-gate-gotchas]]

## lane-run dispatch 的兩個隱藏前提：CODEFORGE_LANE_DISPATCH 與 brief 行首 `Lane:`
**Date**: 2026-11-30 | **Context**: B115 派 codex（fleet 01M8M0Z5FF，連兩次 rc=2）
**Problem**: ① `dispatch-hetero.sh` 不在 PATH 時 lane-run 秒敗 rc=2「not on PATH; set CODEFORGE_LANE_DISPATCH」。② 補上 PATH 後仍 rc=2：`precondition_failed … data-class-lane: private lane "(missing)" refused gpt-6.1-sol family=openai (Claude-only)`。data-class-policy.js 抓 lane 只認 brief 前 20 行**行首**的 `Lane: <slug>`（regex 允許 `- `/`* `／粗體前綴），管線式標頭「Engine: … | Lane: x | …」不 match → lane 空＝未註冊＝**fail-closed private**＝只准 Claude 家族，codex/gpt 全拒。自創 slug（例 b115-golden）也照拒：閘門查的是 autopilot 註冊表（routing table lanes），不是 brief 自報。
**Solution**: ① 派工前 `export CODEFORGE_LANE_DISPATCH=~/projects/autopilot/scripts/dispatch-hetero.sh`。② brief 第 2 行獨立寫 `Lane: codeforge`。已註冊且准 openai 家族的 lane：codeforge/autopilot/fleet/hangar/hippo/alfred/lab（internal）、*-glm（internal local GLM）；308＝private Claude-only。派工前預檢（秒回、免等派工秒死）：`node ~/projects/autopilot/scripts/lib/data-class-policy.js check-lane --prompt-file <brief> --engine gpt-6.1-sol` rc=0 才發。
**When this fires**: 首次在本機用 lane-run/dispatch-hetero 派 non-Claude 引擎、把 brief 標頭改成單行管線式、或換自創 lane slug 時。
**Related**: 上條「lane-run dispatch 只認三個旗標」；memory [[dispatch-hetero-and-gate-gotchas]]

## hippo close 要 ULID/短 id 不是顯示別名；交付結單要同批重生成 view
**Date**: 2026-11-30 | **Context**: B63/B115 backlog 對帳（courier dry-run 一直再 ping）
**Problem**: `hippo show B63`／`close B63` 被拒——"neither a ULID nor an id suffix of at least 6 characters"（view 裡的 `B63` 是顯示別名，不是紀錄 id）。另一面：交付完成沒關紀錄列，ready 列會一直掛著，courier 的 backlog dry-run 每輪都再催，下一個人誤會還沒開工（B63、B115 都是「早做完沒關單」）。
**Solution**: `hippo close <8 碼短 id> done`（短 id 在 `hippo list` 每行行首；第二參數 done|cancelled|superseded|archived，`--replace` 修誤關）。關完必跑 `bash scripts/backlog-view.sh` 重生 doc/BACKLOG.md，`.hippo/ops/*.jsonl` op log 與 view 同批 commit（check-all 擋 view 手改）。把「關列＋重生 view」當成驗收最後一步，不是事後維護。
**When this fires**: hippo show/close 拒絕 `Bxx` 別名、或 backlog dry-run 對同一列反覆催時。
**Related**: 11-28/11-29 hippo 補遺條；memory [[fleet-task-result-affected-format]]

## check-test-outcome 跨 repo 要 --root；含未被套件引用的資料檔時 unjudged_full 不判
**Date**: 2026-11-30 | **Context**: dev-flow 收尾（寫 qc-gate 節點）
**Problem**: ① `check-test-outcome.js --range base..head` 的預設評量 repo 是**腳本所在 repo**（autopilot），對 codeforge 的 sha 會 rev-parse unknown revision（verdict=checker_error，exit 2）。② 加 `--root <codeforge>` 後，range 若含任何測試套件都不引用的改動（`.hippo/ops/*.jsonl`），selector 回 `unjudged_full`：selected=0、不給 verdict（"whole suite stays a pre-merge duty"），qc 節點不寫、walk 卡 qc-gate。
**Solution**: 跨 repo 必帶 `--root <目標 repo>`（head 要是該 repo 乾淨 HEAD 才原地跑，否則 detach worktree）。unjudged_full 不是紅，是「無法判定」：先讓 tip 過全量 check-all（codeforge push 的 pre-push 閘本身就跑整套 check-all，綠輸出即證據），再手動 `stage-advance --to qc-gate`／`--to finish`，並用 decision-ledger 記偏離（哪幾個節點手推、憑什麼證據）。
**When this fires**: 跨 repo（codeforge 工作、AP 工具收尾）session 寫 qc-gate 節點，或 range 含 .hippo／資料檔時。
**Related**: memory [[dispatch-hetero-and-gate-gotchas]]
