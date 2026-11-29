---
id: 01M8JF4BTZCKNH6Q2PKV94NJ5V
kind: issue
created: 2026-11-29T01:36:21.343Z
---
- **Since**: 2026-11-29
- **Problem**: B99 把配額哨兵（>= 4102444800 一律當 unknown）在 Rust 與 pane 兩側讀點收斂，但 pane 側顯示路徑沒有 golden 測試釘住「哨兵值不顯示百分比、一律 unknown」；下次改顯示可能靜默回退。
- **Impact**: 配額顯示誤讀的回歸偵測缺口；不擋使用。
- **Trigger**: 下次動 forge-stats 用量顯示時處理
- **Source**: B99（單 01M8HJ1KXVDJAKQBCMQKGCXG36）收尾留言登记的殘留債
- **Pointer**: plugins/forge-stats/tests（照 quota.test.tsx 先例）；語意見 doc/specs/codeforge-usage.md
- **Context**: 驗收＝新測在 HEAD 綠、把 unknown 處理拿掉後紅（反向探針）；只動 tests/（必要時 side.ts 僅讀點）
