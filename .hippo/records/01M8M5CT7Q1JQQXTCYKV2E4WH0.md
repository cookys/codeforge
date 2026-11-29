---
id: 01M8M5CT7Q1JQQXTCYKV2E4WH0
kind: issue
created: 2026-11-29T17:24:41.335Z
---
- **Problem**: 金樣重採腳本首跑（feat/golden-reshoot scripts/contrast-golden.sh，2026-11-29）在 dark 主題抓到 13 個 FAIL run：row3 提示行與 row40 右側 strip（來源／QC／ϟ／tok/s chip）的次要文字 #767676 on #1e1e1e = 3.67:1，低於正文門檻 4.5。實測＋腳本證（node 掃全部灰階）：**沒有任何單一灰色能同時過白底與 #1e1e1e 的正文 4.5**——最佳單一灰 #7e7e7e 也只有 light 4.06／dark 4.11；現行 256 模式固定灰 INACTIVE_256 #767676（mods/live/ui.ts:1109）＝淺 4.54 過、深 3.67 輸。ui.ts:1107 註解「4.54 light, 4.4 dark」是拿錯底色算的。故原路子「換一個 ≥4.5 的 ThemeKey」對單一固定色在數學上不可能成立（與 B116 同型前提證偽）。
- **Impact**: 深色模式 strip 與提示行次要文字長期低於 AA；同類改動可以無聲溜過閘門。不是 CC chrome——#767676 是 mod 自己在 256 模式下選送的 exact-cube 灰，歸屬我們。
- **Trigger**: blocked
- **Trigger-Type**: blocked
- **Effort**: S（若主題訊號可得）／範圍裁定（若不可得）
- **Source**: B115 金樣重採腳本首跑（chair 席暫存 ~/.tmp/b115-golden-run1，含 13 FAIL 清單）
- **Pointer**: mods/live/ui.ts:1107-1116（256 灰表 drawSeg/ink/INACTIVE_256）、scripts/contrast-check.js（BAR text 4.5）、scripts/contrast-golden.sh
- **Context**: 正確修法＝256 模式下按主題挑 cube 灰（深底用較亮灰、淺底留 #767676，各過自己底的 4.5），而非單一固定色。這需要 mod 在畫的時候知道 CC 作用中主題；mod 目前只在 session.start 讀 COLORTERM（register.ts:3233），無主題 accessor。**已把介面事實問題問 autopilot（mod／CC mod host owner）：CC 是否對 mod 暴露作用中主題，或 COLORFGBG 等 env 訊號是否足以判定（fleet 單 01M8M9ABR8GKKKB4X88DPV44KR comment 01M8MC6255）。** 依答覆分岔：A/B（訊號可得）→ 做主題化灰表＋雙主題金樣全綠＋反向探針（換回舊灰即紅）；C（不可得）→ 改走範圍裁定（strip chips／提示行歸非文字 UI 走 3.0，或 cc-* 豁免＋寫明歸屬），另開單。驗收：scripts/contrast-golden.sh 重採雙主題金樣全綠。
