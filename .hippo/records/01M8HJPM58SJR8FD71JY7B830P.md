---
id: 01M8HJPM58SJR8FD71JY7B830P
kind: issue
created: 2026-11-28T17:19:30.984Z
---
**問題**：兩台主機各有兩份 `summary.json`（一份在 `/run/user/<uid>/autopilot/...`、一份在 `/dev/shm/autopilot-<uid>/...`，hangar 唯讀讀回 2026-11-29），其中一台 `XDG_RUNTIME_DIR` 未設：writer（usage collect）依 live.rs 的 fallback 鏈落到 `/dev/shm`，另一條寫入路徑卻寫在 `/run/user`。兩個 writer 寫出不同讀數，讀取端（statusline、forge-stats pane、quota_mirror_read 的多候選）只認各自路徑解析到的那一份。線索來源：PM 01M8HJH1AQYGWVKF2YKNAKSGWQ 轉 hangar 讀回（01M8HJGS4P），指認这可能是操作員「? 後重置」與 43% 讀數的來源之一（B99 調查）。

**做法**：讀取端只認一份——把「live dir 解析」收斂成 writer 與所有 reader 共用的單一確定性函式；同機發現多份 summary.json 時發 warning（沙箱可重現：`AUTOPILOT_LIVE_DIR` 分別指兩個目錄做出分歧檔），並明定取用規則（建議 mtime 新者勝＋來源可追溯）。兩份合併去重為備選（需同 acct-id 的取勝規則）。配套：請 hangar 評估該機設 `XDG_RUNTIME_DIR`（屬 host 側，另議）。

**驗收**：沙箱中兩份分歧存在時，statusline 與 pane 讀同一份且有 warning 行；反向探針——把 warning 移除後探測測試必須紅。受影響測試全綠、merge gate 過。
- **Report**: 01M8HJH1AQYGWVKF2YKNAKSGWQ
- **Reply**: 2026-11-29 01M8HPCKBD5D53AFZ57PN1T5WK
