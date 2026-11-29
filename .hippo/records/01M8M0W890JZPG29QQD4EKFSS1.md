---
id: 01M8M0W890JZPG29QQD4EKFSS1
kind: issue
created: 2026-11-29T16:05:44.352Z
---
- **Problem**: pane 按鍵提示（[s]/[b] 等單字）走語意 ThemeKey remember，CC 淺色主題把它配成 #8787ff（對比 3.03:1），只能靠對比閘的豁免清單放行。色值是 CC 主題的、不是我們的，但選哪個 key 是我們的事。
- **Impact**: 淺色模式按鍵提示長期低於正文門檻，豁免清單越長越没人看；操作員可能看不清可按键。
- **Trigger**: ready
- **Effort**: S
- **Source**: B114 雙主題閘落地時的殘留（豁免條目 cc-remember-light 已寫明要收斂由本 repo 決定）
- **Pointer**: scripts/contrast-exemptions.json 與 scripts/contrast-fixtures
- **Context**: 驗收＝換一個淺色 ≥4.5 的 ThemeKey（候選 inert，深 0x6C798F／淺 0x6C798F）、雙主題金樣重採全綠、刪除豁免條目；反向探針：換回 remember 閘門紅。
