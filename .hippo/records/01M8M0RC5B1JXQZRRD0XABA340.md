---
id: 01M8M0RC5B1JXQZRRD0XABA340
kind: issue
created: 2026-11-29T16:03:37.259Z
---
- **Problem**: 真 CC 雙主題金樣的拍片配方（沙箱 HOME＋stubbin＋tmux 步驟）只存在於拍當次的 session 暫存目錄；金樣過時後無人能重現重拍，等於一次性。
- **Impact**: statusline／palette 一改金樣就失效，下次要從頭摸索，交件準則（真主題實拍）名存實亡。
- **Trigger**: 隨時可開工（配方剛摸熟，趁熱搬進 repo）
- **Effort**: M
- **Source**: B114 收尾自記
- **Pointer**: scripts/contrast-fixtures 與 scripts/contrast-check.js
- **Context**: 驗收＝scripts/ 一支可重入腳本（深淺兩份沙箱 HOME、合成 fixture、拍完跑 check-contrast 全綠）、跑兩次產物一致、不碰真 ~/.claude；亂改 palette 後重採的金樣必須被閘門判紅。
