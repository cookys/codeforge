---
id: 01M8M8WHPTCYTCKJVZE1NTVBKZ
kind: issue
created: 2026-11-29T18:25:42.618Z
---
- **Problem**: 操作員裁定（經 PM 轉呈，訊息 01M8M8EVGR91VYNPHJD307AZNJ，2026-11-30）：待決頁按鍵提示文字改為「空白鍵:送出・j/k:選卡片・其余鍵:選答案」，並建議連同選答機制一起改；操作員傾向直接重構，不做過渡性小修。
- **Impact**: 現行按鍵提示文字與操作員要的使用方式不符；且 hotkey 字元著色屬 CC Button 自繪、mod 改不動（B116 實測定案），要消除對比豁免需走自繪文字＋零尺寸 Button 收鍵的結構，適合在本重構一併處理。
- **Trigger**: ready
- **Effort**: L
- **Source**: 操作員裁定經 PM 轉呈（fleet 訊息 01M8M8EVGR91VYNPHJD307AZNJ）
- **Pointer**: 實作在 autopilot repo mods/live（decide/pane）；規格與驗收在本 repo
- **Context**: 畫面改動以 ux-v7／v7.4 為底，先讀 doc/design/pane-design-language.md 操作員固定準則 R1–R7；交件逐頁與設計稿並排（PM 01M7WKQJ）。develop 現況已有 prompt.help 與操作員手改的 pane 按鍵提示（PM 訊息同前）。相關：B116（hotkey 著色機制結論、豁免去留的連動案）。
