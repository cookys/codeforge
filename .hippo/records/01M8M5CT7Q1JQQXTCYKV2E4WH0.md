---
id: 01M8M5CT7Q1JQQXTCYKV2E4WH0
kind: issue
created: 2026-11-29T17:24:41.335Z
---
- **Problem**: 金樣重採腳本首跑（feat/golden-reshoot scripts/contrast-golden.sh，2026-11-29）在 dark 主題抓到 13 個 FAIL run：row3 提示行與 row40 右側 strip（來源／QC／ϟ／tok/s chip）的次要文字 #767676 on #1e1e1e = 3.67:1，低於正文門檻 4.5。**根因＝金樣是對 live pin 5b27f499a 擷取，而該 pin 不含 B114 修正；非 develop 的代碼缺陷。**（本欄先前一度誤登記為「256 模式單一灰數學上無法雙主題 ≥4.5、需 mod 讀作用中主題」——那結論是讀了過時的 live-pin checkout 得出的，作廢。）
- **Impact**: 若 live 跑舊 pin，操作員深色模式 strip／提示行次要文字仍 3.67 未達 AA。但**程式碼修正已在 develop**：B114（7ef333854）把 pane 淡灰改送 inactive theme key，由 CC 依作用中主題量化——dark 246 #949494=5.50、light 241 #626262=6.10，雙主題都過（mods/live/color256.test.ts:44-47 明測；舊固定灰 #767676 已刪）。靜態稽核（develop tip）：strip chips 走 PALETTE.idle、無固定灰繞過 drawSeg，ui-lint L8 全域禁止 PALETTE 外色彩字面值。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B115 金樣重採腳本首跑（chair 席暫存 ~/.tmp/b115-golden-run1）；根因與修正確認經 autopilot（mod owner）核實（comment 01M8MC6255 ↔ 回覆 01M8MCJGA）
- **Pointer**: 代碼修正＝autopilot develop 7ef333854（B114）；本 repo 剩餘動作＝scripts/contrast-fixtures/decide-dark.ansi（現行金樣**不含** strip／提示行 run，故對比閘之前漏抓才綠）
- **Context**: 兩件收尾（都不是改代碼，代碼已由 B114 修好）：(1) **金樣補蓋**——請 autopilot 在 develop tip 重採雙主題金樣後把 .ansi 給我，折進 scripts/contrast-fixtures 讓對比閘真的蓋住 strip／提示行 row（否則同類回歸仍會無聲溜過）。done-when：新金樣含這些 row 且對比閘雙主題綠。(2) **live pin bump**——live pin 5b27f499a 尚無 B114；下次換版（PM-gated rollout，hangar 執行）pin 到含 7ef333854 的 develop tip，操作員 live 即修好。此為換版事項、非本欄代碼範圍，已由本 lane 知會 PM。
