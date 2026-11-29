---
id: 01M8M8WHPTCYTCKJVZE1NTVBKZ
kind: issue
created: 2026-11-29T18:25:42.618Z
---
- **Problem**: 操作員裁定（經 PM 轉呈，訊息 01M8M8EVGR91VYNPHJD307AZNJ，2026-11-30）：待決頁按鍵提示文字改為「空白鍵:送出・j/k:選卡片・其余鍵:選答案」，並建議連同選答機制一起改；操作員傾向直接重構，不做過渡性小修。PM 11-30 收斂裁定再加門檻：開工前先交一頁設計，自繪 keyhint 在淺色和深色兩個主題的對比都要 ≥4.5，用腳本量出來。
- **Impact**: 現行按鍵提示文字與操作員要的使用方式不符；且 hotkey 字元著色屬 CC Button 自繪、mod 改不動（B116 實測定案）。對比閘的豁免 cc-button-hotkey-light 已註明到期條件＝本列落地（PM 裁定 01M8M95K1FTH7A1WHB0CDYYMFR），落地後豁免要移除。
- **Trigger**: ready
- **Effort**: L
- **Source**: 操作員裁定經 PM 轉呈（fleet 訊息 01M8M8EVGR91VYNPHJD307AZNJ）；PM 收斂裁定 01M8M95K1FTH7A1WHB0CDYYMFR 指定本列排 READY 最前（view 行序為 id canonical，無法物理前置——派工優先序由本 lane 執行：先 dispatch 本列）
- **Pointer**: 實作在 autopilot repo mods/live（decide/pane）；對比量測沿用 scripts/contrast-check.js 同尺度（文字 ≥4.5）；規格與驗收在本 repo
- **Context**: 兩段式：先交一頁設計（自繪 keyhint：文字＋零尺寸 Button 收鍵，雙主題對比腳本實測 ≥4.5）過 PM，再動工。待決頁形式連動：雙欄 209x49 gap 修正已按操作員 11-30 新裁定轉 autopilot（subtask 掛 01M8KBE30，不另開單）。畫面改動以 ux-v7／v7.4 為底，先讀 doc/design/pane-design-language.md 操作員固定準則 R1–R7；交件逐頁與設計稿並排（PM 01M7WKQJ）。develop 現況已有 prompt.help 與操作員手改的 pane 按鍵提示（PM 訊息同前）。相關：B116（hotkey 著色機制結論、豁免去留案，已以改正豁免結案）。
