---
id: 01M8H87CE4W72QAMV7EFBHNSQ2
kind: issue
created: 2026-11-28T14:16:25.796Z
---
B88 的配對件（B88 併 develop d84bcb9）：summary.json 已不輸出哨兵 resets_at（4102444800＝2100-01-01），但配額書（quota.rs 寫入側）仍可能存著哨兵，讀側不認得：quota_view.rs 把 `resets_at_local` 原樣帶出，pane 配額頁與 band 會畫出約 73 年的倒數（quota_view.rs:389、:536、:789 `countdown(r, now_f)`）。hangar 的實例就是這本書的讀數。

修法：讀側把 `resets_at >= RESET_SENTINEL_S`（quota.rs 已有常數）一律當 None（不知重置），倒數改畫「—」；statusline 只做 live 判斷、不顯示倒數，MAX_AGE_MS 已兜底，其行為不動。紅測先行：書含哨兵 → view 的 reset 為 None、不畫長倒數。

驗收：紅測先紅後綠＋tip check-all EXIT=0＋併 develop 附 sha＋知會 hangar（與 summary 端語意一致：缺＝不知，非壞值）。
