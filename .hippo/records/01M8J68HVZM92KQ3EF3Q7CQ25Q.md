---
id: 01M8J68HVZM92KQ3EF3Q7CQ25Q
kind: issue
created: 2026-11-28T23:01:21.407Z
---
- **Since**: 2026-11-29
- **Problem**: 窄 pane 下寵物分頁的屬性列被截斷（G36 第 1 階段四席審查後續、自 B39 第⑤項拆出；forge-stats 側）。
- **Impact**: 窄視窗寵物頁屬性名稱或數值被切，誤讀；不擋使用。
- **Trigger**: 下次動寵物分頁或 forge-stats 摘要列時處理（畫面改動須先過 UX 閘門）
- **Source**: G36 四席審查 g2（SHIP-AS-IS，f6baef59）→ B39（01M8J1YN5FKEE3TFJHZWK1SF2T 單上拆分留言）
- **Pointer**: plugins/forge-stats（寵物分頁渲染）
- **Context**: 先在 <=80 欄重現截斷位置再修；draw 變動過 doc/specs/forge-stats-ux-gate.md
