---
id: 01M8H9M8X3WQV5ED5WDEV213EB
kind: issue
created: 2026-11-28T14:40:56.739Z
---
B46（develop 19de94d）收掉五個模組；倉庫裡剩下的行程環境 mutation 測試：

- src/lessons/mod.rs:457-484 — CODEFORGE_DATA_DIR/CODEFORGE_DIR 一組 7 處，已有離場還原 guard，但 guard 只護自己，平行讀这两個 var 的測試仍可能看到別人的值。
- src/usage/agy.rs:610 與 src/usage/grok.rs:1282-1285 — ENV_DISABLE 開關的 set/remove（grok 側是 self-restoring guard）。
- src/live.rs:323+ — B40 留下的 ENV_LOCK 序列化（PATH 等）；評估殘留 lock 使用點能否也改注入後退役。

做法沿用 B46：能拆純核心的拆純核心餵值；真需要整包環境的測試改顯式傳 env map 或統一 guard。驗收：`grep -rn "set_var|remove_var" src/ --include=*.rs` 只剩無法注入的整合測試白名單（若有），且 flaky-tests.log 無這些模組的新 FLAKY。
