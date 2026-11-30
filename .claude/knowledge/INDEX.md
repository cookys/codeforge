# Knowledge Index — CodeForge

## Recent Learnings

| Date | Category | Title | File |
|------|----------|-------|------|
| 2026-11-30 | env | lane-run 派工兩個隱藏前提：`CODEFORGE_LANE_DISPATCH` 要指到 dispatch-hetero.sh；data-class 閘只認 brief **行首** `Lane: <註冊slug>`（管線式標頭不 match＝fail-closed private＝拒 codex）；發前用 data-class-policy.js check-lane 預檢 | `environment.md` |
| 2026-11-30 | env | hippo close/show 只認 ULID 或 ≥6 碼短 id（`B63` 別名被拒，短 id 看 `hippo list` 行首）；交付驗收最後一步＝關紀錄列＋`backlog-view.sh` 重生 view＋.hippo 同批 commit，否則 courier dry-run 反覆催 | `environment.md` |
| 2026-11-30 | env | check-test-outcome 預設評腳本所在 repo（跨 repo 必帶 `--root`）；range 含未被套件引用的資料檔（.hippo jsonl）→ `unjudged_full` 不寫 qc 節點＝以 pre-push 全量 check-all 綠為證據手推 stage-advance＋decision-ledger 記偏離 | `environment.md` |
| 2026-11-30 | harness | CC 作用中主題落在 `~/.claude/settings.json` top-level `"theme"`（`.claude.json` 是 legacy、啟動遷移會跟 mod 第一 tick 賽跑→拍片直接 seed settings.json）；公開金樣卡面走 PATH shim 餵合成卡（hub feed 不吃沙箱隔離）；mod 別對每 tick 已讀的檔開第二讀者（讀次被帳號測試點名、節流是治標） | `harness-patterns.md` |
| 2026-11-29 | harness | CC statusline 把真彩前景按 round(v/51) 重寫成 xterm cube（非 nearest！94→136）；只發 51 倍數才畫得準；真主題拍片走沙箱 HOME，`--settings theme` 無效（落檔處 11-30 更正為 settings.json，見上一列） | `harness-patterns.md` |
| 2026-11-29 | env | lane-run dispatch 只認 --branch/--base/--timeout，多傳 --runner 秒敗 rc=2（引擎已寫死 codex gpt-6.1-sol high）；背景包裝別用 `; echo` 吃 exit 碼 | `environment.md` |
| 2026-11-29 | debug | 配額顯示「形狀」→ surface 對照表（「後重置」只在 forge-stats side.ts／autopilot band；statusline 只印 d/h-m、「剩」只在 credits 行）；先比字形鎖 surface 再要原始檔，別從 pct 數字反推 | `debug-patterns.md` |
| 2026-11-29 | env | Bash `cd` 跨呼叫殘留 → 合併後 close commit 錯落 worktree 分支（develop 推了但少一筆）；主 clone git 操作一律 `git -C`、commit 前查 branch；錯落就 cherry-pick 回 develop | `environment.md` |
| 2026-11-29 | env | hippo 補遺：`new` kind 是位置參數、trigger/effort/origin 走 `--tag`、provenance 三旗標必填；新建紀錄要 `git add .hippo/` 整份（body/record untracked）；私有外洩閘門也掃 Rust 測試 fixture（host 名是 denylist token→用中性字串）；ready 列欄位是粗體要比對 `\*\*Status\*\*:` | `environment.md` |
| 2026-11-28 | env | hippo per-clone store / committed body 不可删（用 reset 未推的 commit 撤銷）/ 私有外洩閘門掃 .hippo bodies（host 名是 denylist token） | `environment.md` |
| 2026-11-02 | env | settings.json symlink atomic write / hook command forwarder subcommand / shared dotfiles settings：rename 會把 symlink 換成一般檔 → 先 canonicalize 寫 target；hook 用 `codeforge hook` 子命令不帶路徑版號、轉發器錯誤 exit 1 不是 2；共用檔偵測（git 子行程 stdio null、清 GIT_*） | `environment.md` |
| 2026-10-31 | arch | AbovePrompt band layout / statusline heartbeat detection：band 一實例、上層不呼叫 next 就輪不到；mod 心跳檔讓 statusline 縮成 2 行 | `harness-patterns.md` |

## Knowledge Files

| File | Category | Entries |
|------|----------|--------|
| `rust-patterns.md` | Rust 語言特性、常見陷阱 | 5 |
| `environment.md` | 環境設定、路徑、git config、GitHub auth、toolchain/fmt、install/hooks、cargo-deny、hippo store、worktree cd 殘留 | 10 |
| `harness-patterns.md` | Claude Code / Anthropic API harness 行為、mod（Raster 像素畫、載入位置、測試替身、band 與心跳、主題落檔、金樣 shim、第二讀者） | 9 |
| `gate-patterns.md` | 確定性 gate script（grep/awk）寫法陷阱 | 3 |
| `debug-patterns.md` | 除錯技巧、顯示形狀→surface 對照、崩潰模式 | 1 |

## Usage

- **Session start**: skim Recent Learnings to avoid re-discovering known issues
- **After fixing**: invoke `autopilot:learn` to record
- **Keep top 10**: rotate older entries out of Recent Learnings (stay in category files)
