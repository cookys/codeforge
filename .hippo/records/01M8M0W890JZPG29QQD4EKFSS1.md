---
id: 01M8M0W890JZPG29QQD4EKFSS1
kind: issue
created: 2026-11-29T16:05:44.352Z
---
- **Problem**: 淺色模式待決頁的單字 hotkey（[s]/[b] 等）對比不及格，只能靠對比閘的豁免條目 cc-remember-light 放行。實測定案：該字元由 CC Button 元件自繪（#8787ff，3.03:1），色值與著色權都屬 CC 主題。
- **Impact**: 豁免清單越長越沒人看；操作員可能看不清可選鍵。
- **Trigger**: ready
- **Effort**: S
- **Source**: B114 雙主題閘落地時的殘留；本票原前提（換 ThemeKey 可撤豁免）已證偽（見 Context）
- **Pointer**: scripts/contrast-exemptions.json（豁免條目）、doc/specs/codeforge-mod-ui.md §3（Button 能力邊界）
- **Context**: 機制定案（真 CC light 209x49 金樣，@autopilot develop dd8129585）：hotkey 字元固定 38;5;105，mod 的 seg color 只到得到 label 文字（label 已實測隨 action 變藍）；Button API 無 hotkey 著色參數；原候選鍵 inert 不存在（已證，細節見 fleet 單 01M8M0W890JZPG29QQD4EKFSS1 對應討論單 01M8M0Z5GFMGE9N6YY5KS3J5SA）；remember 本身淺色實測 8.59 及格。故本票收斂改為二擇一（待 PM 裁定）：A. 保留豁免、歸因改正為 CC chrome（同 cc-bottom-row-dark 類）後結案；B. 併入 keyhint 重構新列一併處理。
