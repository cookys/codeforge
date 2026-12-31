# CLAUDE.md — CodeForge

## Goal
- End goal: operator 的 CLI dashboard：Claude Code 的 statusline 和 mod，不用切視窗就看得到用量、配額、fleet、記憶狀態。
- Current milestone: pane 在操作員實際使用中通過（待決頁 C 雙欄、forge 頁每個 agent 的 tok/s、★ 捲軸）；驗收是 hangar 開新視窗實拍，加操作員日常使用沒問題。
- 分工：codeforge 管操作員看得到的畫面和操作；autopilot 管背後機制，程式碼在它的 plugin 裡，合併前由它審。
- Not goals now: MUD 後段、自己產生配額資料、hosted CI。
- 願景、單號、來源：[working-rules](doc/agent/working-rules.md)。功能狀態只記在 [ARCHITECTURE.md](ARCHITECTURE.md)。

## 開工前
1. 先叫 `autopilot:dev-flow`，再看 `.claude/knowledge/INDEX.md` 和 `doc/projects/INDEX.md`；有未處理的 digest 就叫 `autopilot:learn`。
2. 照下表讀；Codex、agy 不會自動載入子目錄的檔，派工單要寫明檔名。

| 要做什麼 | 先讀 |
|---|---|
| 改檔、開分支、合併、換版、交件、回報 | [doc/agent/working-rules.md](doc/agent/working-rules.md) |
| 編譯、測試、打包、找 spec、專案背景 | [doc/agent/project-guide.md](doc/agent/project-guide.md) |
| `src/`；`src/cli/`；ship 和 mnemos | 各目錄的 `CLAUDE.md`（`src/`、`src/cli/`、`src/mnemos/`） |
| 改畫面 | [操作員固定準則 R1–R7](doc/design/pane-design-language.md#操作員固定準則唯一歸屬檔)、`doc/specs/forge-stats-ux-gate.md` |
| Roadmap | `doc/CLAUDE.md` |

## 界線（全文在 working-rules）
- 主 clone 永遠停在 develop，不在裡面改檔；一件工作一個 worktree（`.claude/worktrees/<slug>`），commit 帶 `Fleet-Task:`。
- origin 是公開 repo：只推 develop；main 要 PM 本人的 go。禁止 force-push 和改寫共用歷史。
- 合併前單獨跑 `./scripts/check-all.sh` 看結束碼，再 `--no-ff` 併 develop。格式化只用 `./scripts/fmt.sh`。
- live 只跑 pin 住的 sha 或 tag；換版先備份、記 sha16、寫回滾指令。
- 測試用沙箱 HOME；手跑 `codeforge statusline` 要設沙箱 `AUTOPILOT_LIVE_DIR` 和 `CODEFORGE_DATA_DIR`，否則會寫 live 配額檔。
- 做到驗收才停：已合併、live 已 pin、真實使用者走過核心路徑並附一行證據。畫面類要逐頁和設計稿並排，PM 看過才算。

## 會造成損害的規則（要動到其中一條，先讀 working-rules 全文）
- 使用者字串只用 `.chars().take(N).collect::<String>()` 截，不用 `&s[..N]`。
- statusline 每個專案都在跑：永遠剛好一行，不畫寵物；顯示規則由操作員定，不自行加保護改掉。
- SessionEnd 鏈是全域的：`--quiet` 必帶，`ship --no-hook` 不得讓它失敗。dream、ship 只放全域安裝，不進 `--project-hooks`；重裝要冪等。
- ship 是 production critical path：保留重試和 `~/.codeforge/ship-failed/` 補送；Mnemos 契約只以對方 repo 為準。
- `pet_snapshot` 只有 daemon 能寫。記憶各專案分開，`CODEFORGE_DIR` 有設才共用。
- LLM 金鑰永遠是選填。不和 CodePower 互相引用程式碼。
- `cleanupPeriodDays` 只在帶 `--cleanup-period-days` 時才寫進共用 settings.json。
