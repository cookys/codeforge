---
id: 01M8HMJJZ4Q8PQ1XN61XSXPPZS
kind: issue
created: 2026-11-28T17:52:15.844Z
---
**問題**：B99 的哨兵修復（sentinel resets_at 當 unknown）只有讀點層（quota.ts mergeQuota、model.ts usageWindow）的單元斷言，side.ts 渲染層的最終顯示形狀沒有 golden 鎖住——日後改渲染措辭或排版時，可能把 sentinel 長成長倒數而測試不紅（B99 調查的原始症狀正是「長倒數經截斷像 `? 後重置`」）。

**做法**：在 plugins/forge-stats/tests 為 side.ts 補 golden 測試：sentinel 值（4102444800）與 resets_at 缺欄兩種輸入，鎖住重置欄位的輸出形狀（無重置／unknown 表示法）；與既有 D4b 讀點測試互補。

**驗收**：`claude plugin test plugins/forge-stats` 全綠；反向探針——把 golden 的預期形狀篡改成「N 後重置」長倒數探測必須紅。
