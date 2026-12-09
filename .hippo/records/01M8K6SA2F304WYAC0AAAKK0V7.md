---
id: 01M8K6SA2F304WYAC0AAAKK0V7
kind: issue
created: 2026-11-29T08:29:44.911Z
---
- **Since**: 2026-11-29
- **Problem**: 配額哨兵 8 天相容防線（Rust 讀側折疊 unknown ＋ pane/side.ts 顯示防線＋對應 goldens）按 B110 判定最早可於 2026-12-07 移除；不撤＝兩側各背一條不會再觸發的死分支與測試。
- **Impact**: reader 契約長期多一條永不觸發的分支，goldens 背舊語意。
- **Trigger**: event（停放，見下方「停放」）
- **Effort**: S
- **Source**: B110 Result（全綠日 2026-11-29，最早移除日 2026-12-07）
- **Pointer**: scripts/sentinel-removal-check.sh；doc/specs/codeforge-usage.md「退場條件」；B110 紀錄
- **Context**: 驗收＝兩側防線與對應 golden 一併移除、check-all 綠、退場 commit 引用本單；移除前重跑檢查確認無新 unknown／FAIL；任一讀回轉紅當日不算，顺延。
- **停放（PM 裁定 2026-12-07，單 01M972G61MR8M6KSMX9FN5XD0D）**: 選 A，兩側哨兵防線留著。12-07 hangar 盤點 17 台跑 sentinel-removal-check：4 台 OK（皆 f2e53f4），13 台 FAIL（cookys 帳號 8 台 not-ancestor，3b9eba503 只是 11-29 clone HEAD、非部署紀錄；5 台 unknown：4 台無部署紀錄、1 台只有 binary sha16 無 git sha，主機名見 hangar 盤點單 01M972GARJ5AK1JNMYCMEKTB03）。**重跑條件**：cookys 帳號的機隊有了自更新路徑，或那 5 台 unknown 補上部署紀錄；任一成立就重跑。清單檔列格式須為 `<host> <git_sha>`（不含行尾註解）。
- **併案（PM 裁定 01M913AK5W）**: B123 方案 C 評估：PM 2026-12-07 指示現在就評估，不等本列重跑。
