---
id: 01M8K6SA2F304WYAC0AAAKK0V7
kind: issue
created: 2026-11-29T08:29:44.911Z
---
- **Since**: 2026-11-29
- **Problem**: 配額哨兵 8 天相容防線（Rust 讀側折疊 unknown ＋ pane/side.ts 顯示防線＋對應 goldens）按 B110 判定最早可於 2026-12-07 移除；不撤＝兩側各背一條不會再觸發的死分支與測試。
- **Impact**: reader 契約長期多一條永不觸發的分支，goldens 背舊語意。
- **Trigger**: event（2026-12-07 起可動；屆時先重跑 sentinel-removal-check 確認仍全綠）
- **Effort**: S
- **Source**: B110 Result（全綠日 2026-11-29，最早移除日 2026-12-07）
- **Pointer**: scripts/sentinel-removal-check.sh；doc/specs/codeforge-usage.md「退場條件」；B110 紀錄
- **Context**: 驗收＝兩側防線與對應 golden 一併移除、check-all 綠、退場 commit 引用本單；移除前重跑檢查確認無新 unknown／FAIL；任一讀回轉紅當日不算，顺延。
- **併案（PM 裁定 01M913AK5W）**: 本列開工時一併評估已關閉的 B123 方案 C：L2 digest（ctl 走 rule-based）品質是否真的有人在讀；有，才寫「在有引擎的主機代跑回填」的計畫。
