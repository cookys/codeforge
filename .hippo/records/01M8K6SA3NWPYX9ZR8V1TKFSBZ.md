---
id: 01M8K6SA3NWPYX9ZR8V1TKFSBZ
kind: issue
created: 2026-11-29T08:29:44.949Z
---
- **Since**: 2026-11-29
- **Problem**: B110 第二輪判定用的證據列 mtime 目前記的是批次範圍（11-28 22:19:38Z–22:21Z），hangar ops 全碼 TSV（blob ref 前 16 碼 c9191d8fefce72f0，全碼待補）有逐台確切值；證據列不逐台釘齊，日後查「該台何時換到 80b2a935 建置」只能靠範圍推。
- **Impact**: 退場前若有任何一台讀回轉紅，無法精確比對換版時刻；契約證據列完整性欠一格。
- **Trigger**: ready（hangar 補全碼 blob ref 後即可做；拿到就能跑，不用等 12-07）
- **Effort**: XS
- **Source**: B110 Result／hangar 讀回單 01M8JTYH97A6KGZGHXHK1G7C1N
- **Pointer**: 本機 tmp/fd-work/b110/inv2.tsv（證據列格式見 doc/specs/codeforge-usage.md「讀回清單列契約」）；blob fetch 後用 sha256 核對
- **Context**: 驗收＝13 列 mtime 全部換成逐台 ISO8601 確切值、在 ops 單回帖貼對照一行；binary sha16 欄不動（判定欄僅在證據列）。
