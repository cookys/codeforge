---
id: 01M8M0RC3X7N2YTG4HM83MFBVC
kind: issue
created: 2026-11-29T16:03:37.213Z
---
Problem: B99 把 pane 讀側改成把哨兵時間戳當 unknown，但 pane 側只有 contract 測試、沒有顯示層 golden，日後改 side.ts 顯示不會被測試擋住哨兵回潮。
Impact: 哪天顯示側又直接格式化哨兵值，操作員會再看到怪日期，而且 check-all 不會紅。
Trigger: ready
Trigger-Type: ready
Effort: S
Source: B99 交件收尾自記
Pointer: plugins/forge-stats（pane 讀側與既有 goldens）
Context: 驗收＝加一條 golden：餵含哨兵（>=4102445100）的快照，渲染結果與 unknown 分支逐字相同；反向探針（改回直譯哨兵）測試紅。
