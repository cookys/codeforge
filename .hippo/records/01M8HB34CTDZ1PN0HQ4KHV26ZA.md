---
id: 01M8HB34CTDZ1PN0HQ4KHV26ZA
kind: issue
created: 2026-11-28T15:06:32.218Z
---
## 為什麼

`scripts/backlog-restore.py` 是 hippo repo `scripts/backlog-restore.py` 的複本（codeforge 沒有 hippo 依賴，產生器隨 repo 走）。上游更新時複本會靜默漂移：兩邊各自改、產出格式分歧，`--check` 在不同 checkout 對同一 store 給不同答案。目前兩檔 md5 一致（762da069）；B91 的防護放在 backlog-view.sh 包裝層正是為了不動這個複本。

## 做法

在 `scripts/backlog-view.sh`（或其 --check 路徑）加一段：`~/projects/hippo/scripts/backlog-restore.py`（或 `HIPPO_UPSTREAM_SCRIPT` env override）存在時比對 md5，不一致就大聲失敗並指出兩個路徑；上游不存在的主機（hangar 從 bundle clone）靜默跳過——防護只對有上游的開發機生效，不在信任邊界外加防禦。

## 驗收

- behavioral 測試（backlog-view.test.sh）蓋住：改一邊 → --check 失敗訊息含兩個路徑；無上游 → 照常通過。
- check-all 綠。
