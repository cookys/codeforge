---
id: 01M8JPFM7C09EWBH9DFJ09MHEC
kind: issue
created: 2026-11-29T03:44:50.412Z
---
- **Since**: 2026-11-29
- **Problem**: 配額哨兵兼容防線（reader 端把 resets_at >= 4102444800 當 unknown）設了 8 天退場條件：各台都升級到會寫正值的 build 後才拿掉。目前要人工逐台讀回 sha 才能判斷，容易漏台。
- **Impact**: 防線拿不掉會一直拖著；誤拿掉則舊版主機寫的哨兵值會被當真數顯示。
- **Trigger**: ready（預先寫好腳本，各台升級讀回時直接跑）
- **Effort**: S
- **Source**: B99（單 01M8HJ1KXVDJAKQBCMQKGCXG36）收尾與 handoff 外待列
- **Pointer**: scripts/rollout-bundle.sh 的 verify 行模式；主機清單向 hangar 要（read-only）；防線本體在 plugins/forge-stats/hooks/model.ts 與 src/quota 兩側
- **Context**: 驗收＝新腳本對給定主機清單輸出每台 codeforge sha 與是否 >= 修復版，全部達標時印「可移除」；測試用本地 fake host 清單跑通（不碰各主機）
