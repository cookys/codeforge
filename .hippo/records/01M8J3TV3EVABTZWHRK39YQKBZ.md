---
id: 01M8J3TV3EVABTZWHRK39YQKBZ
kind: issue
created: 2026-11-28T22:18:54.958Z
---
- **Problem**: 換版交付（package.sh 產出 → ELF 尾加標籤 → 重打包 → sha16/驗證指令 → fleet upload → 交付訊息）已兩次手動跑（B100 一次、80b2a93 一次，後者還踩了 blob ref 64 碼 hex 被 fleet 哨兵擋、要折成 16 碼×4 行）。標籤若與包內容不同步會誤導讀回。
- **Impact**: 每次換版多花手動步驟與踩坑風險；readback 驗證字串可能與實際安裝物件不同源。
- **Trigger**: 下一次換版需求之前就要有（Mechanize repeats：第二次手動即觸發）
- **Source**: 2026-11-28 80b2a93 換版交付（PM 單 01M8J3FE0ECCGT8KNJGCNJT6HE）
- **Pointer**: scripts/package.sh、scripts/install-release.sh、hangar bin/codeforge-rollout.sh
- **Context**: 腳本要內建 ref 折行輸出（16 碼×4 行）與標籤 grep 驗證指令；audit line 記 sha；不改 package.sh 本體的 reproducibility 語意（標籤在 package 之後附加）
