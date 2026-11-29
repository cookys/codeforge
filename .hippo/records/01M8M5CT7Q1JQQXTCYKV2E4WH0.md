---
id: 01M8M5CT7Q1JQQXTCYKV2E4WH0
kind: issue
created: 2026-11-29T17:24:41.335Z
---
- **Problem**: 金樣重採腳本首跑（feat/golden-reshoot scripts/contrast-golden.sh，2026-11-29）在 dark 主題抓到 13 個 FAIL run：row3 提示行與 row40 右側 strip（來源／QC／ϟ／tok/s chip）的次要文字 #767676 on #1e1e1e = 3.67:1，低於正文門檻 4.5。舊金樣 decide-dark.ansi 沒有這些 run（0 fail），所以對比閘之前都是綠的——是金樣覆蓋缺口，不是新引入的色。
- **Impact**: 深色模式 strip 與提示行次要文字長期低於 AA；同類改動可以無聲溜過閘門。與已回報 PM 的淺色 remember #8787ff（B116）同類：色值經 ThemeKey 來自 CC 主題，選哪個 key 是我們的責任。
- **Trigger**: ready
- **Effort**: S
- **Source**: B115 金樣重採腳本首跑（chair 席暫存 ~/.tmp/b115-golden-run1，含 13 FAIL 清單）
- **Pointer**: scripts/contrast-check.js、scripts/contrast-exemptions.json、mods/live strip 渲染（autopilot 端）
- **Context**: 收斂路子同 B116：換 dark ≥4.5 的 ThemeKey（或屬 CC chrome 的走 cc-* 豁免＋寫明歸屬），換完用 scripts/contrast-golden.sh 重採雙主題金樣全綠才算收；反向探針：換回原 key 閘紅。
