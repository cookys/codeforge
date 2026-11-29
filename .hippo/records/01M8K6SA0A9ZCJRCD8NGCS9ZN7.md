---
id: 01M8K6SA0A9ZCJRCD8NGCS9ZN7
kind: issue
created: 2026-11-29T08:29:44.842Z
---
- **Since**: 2026-11-29
- **Problem**: B107 第一輪讀回只有 2/9 台有 git sha 證據；hangar ops 二輪讀回（單 01M8JTYH97A6KGZGHXHK1G7C1N，Oplog 0c5676d6＋0c01dc56）交件後已跑完第二輪，見 Result。
- **Impact**: 判定已成立，8 天退場時鐘已起算（本單 close，退場執行另單 2026-12-07 後開）。
- **Trigger**: event（hangar ops 單交件）
- **Effort**: XS
- **Source**: B107 交件
- **Pointer**: scripts/sentinel-removal-check.sh；ops 單 01M8JTYH97A6KGZGHXHK1G7C1N；判定清單存本機 tmp/fd-work/b110/inv2.tsv（非 repo）
- **Context**: 驗收＝收到清單後重跑腳本、判定貼 ops 單；HEAD 不含 d84bcb9 但有建置證據的台逐台寫依據再判；全綠當日在單上記「最早移除日＝當日＋8d」。
- **Result**（2026-11-29）: 部署 pin＝80b2a935（hangar 換版回報 dispatch 01M8J44XPN0「codeforge 80b2a935 換版…做完了」；d84bcb9 ⊆ 80b2a935 ANCESTRY OK）。13 帳號同一 binary（sha16 247d04629db80109，mtime 11-28 22:19:38Z–22:21Z；其中兩台為 hangar 本機補讀＋本席自讀）。sentinel-removal-check --expect 13 → 13/13 OK、exit 0。全綠日 2026-11-29，最早移除日 **2026-12-07**。各台 checkout HEAD（3b9eba503／本機 c3330d8）為舊 checkout，僅 evidence 不作 pin（HEAD≠部署契約）。退場執行＝拿掉兩側 reader 防線＋golden 退場，另單 12-07 後開。
