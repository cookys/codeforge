---
id: 01M8V63CVK4J8Q2YEFQ56VHNQC
kind: handoff-note
created: 2026-12-02T10:51:42.323Z
---
## 目標
交回 seat-op P1 R3 審查（fleet 單 01M8V5ZBCSBR0HD2T5CHWKZEWA，期限 12-02 22:30Z）；卡可見性 patch（01M8V347W）等 PM 第二輪診斷。

## 現況
- branch develop @ 180c660，乾淨。D1 drain：不接新單、不做 codeforge 部署、不刪東西。
- R3 審查：staging 完成（~/.tmp/seatop-p1-r3/：reviewer-prompt.md、review-p1-r2.md、p1-claim-r3-fixes.diff、tree/ 已解壓）；codex gpt-6.2-astra 背景跑中（R3 prompt 已寫好：Part 1 對 R2 十四項＝5 PARTIAL #1/#3/#4/#6/#11＋9 blocking 逐項 FIXED/PARTIAL/UNFIXED；Part 2 對 grant-id＋臨界區新設計 (a)-(h) 對抗審查），輸出 review3.md。R2 已交 done（01M8V4D1THP）等 fleet--claude accept。
- 01M8V347W（卡可見性）：第二輪診斷已貼單上等 PM 回（A 發佈檔含三卡？B pm repo project_key 在 runs/ 兩 key 中？C paths 映射？D watcher 活性？另問 decisions.toml key 名）。PM 診斷輸出附件 blob 84a6fe3a 已讀：三卡正本在（==3）、live-pointer /run/user/1002/autopilot（==4）、runs/ 只有 fbb2b6b9734d5b38 與 d365a8f24197bf80 兩 key（==4）、core-pm cwd=<infra_home>/live/hangar 非 repo（==5）。worktree ~/.tmp/ap-worktrees/decision-card（fix/decision-card-canonical-path，從 origin/develop d0428563a）已備、乾淨。

## 已決事項(不重議)
- done_when 視圖分歧不再盲試 attach——等對方 re-check 或走 cancel 路。
- 審查 workflow：task_result accepted → fetch 附件 → ~/.tmp/<slug>/ 隔離 → codex exec 背景 → 結構驗證 → 親讀 → 行號抽驗 → reply 附件＋task_result done。
- P1b 外審到 R4 為止，之後 depth-0 歸 fleet--claude。

## 下一步
1. codex（背景 task b8lh832rg，log ~/.tmp/seatop-p1-r3/codex-run.log）完成後驗 review3.md 結構：三節「## 逐項核對（R2 十四項）」「## 新設計對抗審查」「## Notes」＋最後一行 VERDICT: PASS|FIX。
2. 親讀全文；抽驗 2-3 處 file:line（對 tree/）。
3. reply 原單（01M8V5ZBCSBR0HD2T5CHWKZEWA）帶 review3.md 附件＋task_result done（含 Used: n/a 行）。
4. PM 回第二輪診斷 → 定位情境 A/B/C/D → 在 decision-card worktree 寫 patch＋正反測試 → bundle 交 hangar 合併，14:00Z 前交件。

## 驗證方式
review3.md 存在、三節齊、最後一行 VERDICT；reply 回執＋task_result done 回執。

## Read-order
1. ~/.tmp/seatop-p1-r3/reviewer-prompt.md — R3 任務定義與輸出格式
2. ~/.tmp/seatop-p1-r2/review2.md — R2 原文（14 項核對對象）
3. 記憶 autopilot-card-visibility-chain、codeforge-lane-state — 卡可見性機制＋lane 現況

## 陷阱
- 見記憶：fleet-done-when-attach-rules、fleet-message-hex-sentinel（附件帶絕對路徑即可）、dispatch-hetero-and-gate-gotchas。
- codex 背景跑完不一定是成功：先看 codex-run.log 尾與 review3.md 是否存在再驗結構。
