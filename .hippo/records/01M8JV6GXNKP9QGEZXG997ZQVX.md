---
id: 01M8JV6GXNKP9QGEZXG997ZQVX
kind: issue
created: 2026-11-29T05:07:14.997Z
---
- **Since**: 2026-11-29
- **Problem**: 哨兵退場的發射端修復（B88/d84bcb9）之後，Rust 讀側 `real_resets_at`（src/usage/quota.rs:117，`(resets_at < RESET_SENTINEL_S).then_some(..)`）是把 >=4102444800 折成 None 的單一真相源，卻無直接單元測試；quota.rs 的 test mod 只測 merge／identity，沒餵 sentinel 值斷言回 None。TS 側已有 sentinel-display.test.tsx／side.test.ts 覆蓋，Rust 側是對稱缺口。
- **Impact**: 之後重构 quota.rs 或改 threshold 常數時，誤動這層折疊不會被測到，舊版主機寫的哨兵值會被當真數顯示（重置時間顯示 2100 年）。
- **Trigger**: ready
- **Effort**: XS
- **Source**: B107 讀回順帶發現的對稱缺口（TS 有、Rust 無）
- **Pointer**: src/usage/quota.rs:117（real_resets_at）；RESET_SENTINEL_S＝4_102_444_800；比對 plugins/forge-stats/tests/sentinel-display.test.tsx 的断言形態
- **Context**: 驗收＝quota.rs test mod 加兩條：resets_at==RESET_SENTINEL_S 與 > 常數時 real_resets_at 回 None、正常值回 Some；反向探針拿掉 .then_some 折疊（改回 Some(resets_at)）測試必紅；cargo test quota 綠、check-all rc=0。
