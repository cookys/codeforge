FIX-THEN-SHIP

- 阻擋：`src/cli/statusline.rs:2251` 對 `own_pool_label` 一律保留開頭、以 `…` 取代尾端；當 pool 無法確認而使用長 org 名時，`src/cli/statusline.rs:2105` 附加的 `⚠` 被截掉。80 欄且有 5h 資料即可走到此情境，畫面因此把未確認的 org 顯示成無警示的 pool 名，違反 `src/cli/statusline.rs:2235` 區分確認與否的目的。最小修正：對 org fallback 保留尾端 `⚠`（預算中預留其欄寬），並新增長 org、無 own_pool 的窄列測試，同時確認 5h 欄位完整。
- 附註：`src/cli/statusline.rs:2191` 過期提示先於 5h，`src/cli/statusline.rs:2249` 僅為第一個欄位保留空間，因此過期讀數不保證保留 5h；此情境已有的尾端裁切非本次引入，且過期資料不使用新時鐘格式。
- 測試：已重跑新增單支測試，1 passed，exit 0；未跑整套。第一次篩選使用 `--exact`，exit 0 但執行 0 支；第二次沙箱 HOME 的 cargo 呼叫因 rustup 設定缺失 exit 1，改以已編譯測試執行檔重跑成功。
