# Debug patterns

## 配額顯示「形狀」→ surface 對照表（B99 renderer map）
<!-- last-verified: 2026-11-29 -->
**Date**: 2026-11-29 | **Context**: B99，操作員回報「7d 剩 43% · ? 後重置」，全鏈掃描定位
**Problem**: 操作員回報的顯示行字面形狀，現行三個 renderer（codeforge statusline、forge-stats pane、autopilot band）都產不出來；靜態定位花了整輪全鏈 grep。
**Solution**: 對照表（下次先按形狀直接鎖 surface，再要原始資料取樣）：
- 「後重置」字串只存在兩處：forge-stats `side.ts`（`sideReset: '{t} 後重置'`，unknown 印 `—`，sentinel 印長天數）與 autopilot band（`ui.reset`，age null 整段省略）。
- codeforge statusline 全路徑（own bars `fmt_remaining_at`、others_segment、mirror chips `quota_view::countdown/age_text`）**只印 d/h/m**，無任何 `?`；「剩」字只在 credits 行（`quota.left`/`left_band`）。
- autopilot `worstPool` 印「已用 N%」，非「剩」；pool 行格式 `額度 [✗] <池名> <句子>`。
- 判斷順序：先比對字形（`—`/`·`/長數字被截斷 → forge-stats；`已用` → autopilot band；`◷`/純 d/h/m → codeforge），再要該機原始檔（summary.json / quota view）與 `codeforge --version`。
**Failed attempts**: 從 pct 數字反推資料源（43 恰好是 fixture 值，誤導）；先查 sentinel 假說再驗證字形（順序倒置多花 2 輪）。
**Related**: B88/B89 sentinel 讀側語意（spec doc/specs/codeforge-usage.md：發射端不輸出、讀側一律當 unknown）；B99 已把此語意補齊到 forge-stats TS 讀側（contract `reset_sentinel_s`）。
