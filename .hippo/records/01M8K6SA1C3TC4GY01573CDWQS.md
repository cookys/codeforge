---
id: 01M8K6SA1C3TC4GY01573CDWQS
kind: issue
created: 2026-11-29T08:29:44.876Z
---
- **Since**: 2026-11-29
- **Problem**: 哨兵退場讀回的清單格式（host TAB git_sha、unknown 如何標、HEAD 與實際部署版本不一致時附什麼證據）目前只活在 fleet 單與本席手上的 inv.tsv；B107 ops 單要求每列附 HEAD＋執行檔 sha16/mtime 兩個值，判讀依據無檔可循，下一次讀回（第二輪、8 天後退場輪）格式會漂移。
- **Impact**: hangar ops 或之後接手的席交錯格式→判讀靠猜，誤判「全綠」＝提前拆防線（舊機哨兵值被當真數顯示）。
- **Trigger**: ready
- **Effort**: XS
- **Source**: B107 第一輪讀回流程
- **Pointer**: doc/specs/codeforge-usage.md（哨兵退場條件小節）；scripts/sentinel-removal-check.sh 頭部契約；單 01M8JT6M5CPWYV36T90DXEZ995
- **Context**: 驗收＝退場小節增「讀回清單列契約」：欄位（host、git_sha 或 unknown、可選 HEAD≠部署時的建置證據列）、unknown 的合法來源（binary-only 或無記錄）、全綠日＝起算日；腳本頭部註解與 spec 互指；doc-drift rc=0。
