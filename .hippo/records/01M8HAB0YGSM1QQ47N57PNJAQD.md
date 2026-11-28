---
id: 01M8HAB0YGSM1QQ47N57PNJAQD
kind: issue
created: 2026-11-28T14:53:22.256Z
---
B46 推升教訓（資料修正 8f14595）：hippo 允許同一筆紀錄同時掛 `tags/trigger:event` 與 `tags/trigger:ready`（B46 自 11-18 匯入就帶 event，推升後生成器仍選 event），`doc/BACKLOG.md` 的 ready 列就靜默少一筆；auto-dispatch 只回報 `no_ready_rows`，查不到原因，白燒一個排程迴圈。

修法：`scripts/backlog-view.sh` 對同一紀錄掛超過一個 `trigger:*` tag 時大聲失敗（要撿哪個是人的決定，不是生成器的）。

驗收：沙箱 store fixture 做一筆雙 tag 紀錄 → `--check` 非零結束並點名紀錄 id；單 tag 不受影響（現有 fixture 照綠）。
