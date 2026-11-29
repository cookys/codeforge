---
id: 01M8JT42J34A1CWKFD7V8TWN9T
kind: issue
created: 2026-11-29T04:48:26.179Z
---
- **Since**: 2026-11-29
- **Problem**: 哨兵語意（resets_at >= 4102444800 ⇒ unknown）與 8 天退場條件目前散在 fleet 單、sentinel-removal-check.sh 註解與記憶檔；doc/specs/codeforge-usage.md 是 usage 契約的單一來源，退場條款卻未入檔。
- **Impact**: 之後執行退場的席照 spec 辦事會漏掉範圍（兩側 reader 防線與發射端語意的差別、threshold 是哪個 commit、8 天從何起算）。
- **Trigger**: ready
- **Effort**: S
- **Source**: B106 交件收尾
- **Pointer**: doc/specs/codeforge-usage.md；scripts/sentinel-removal-check.sh；threshold=d84bcb9
- **Context**: 驗收＝spec 增「哨兵退場條件」小節：threshold commit、檢查腳本用法與 exit 語意、兩側防線本體位置（plugins/forge-stats/hooks/model.ts 與 src/quota 讀側）、8 天起算＝全機讀回全綠之日
