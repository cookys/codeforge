---
id: 01M8HRS5ZNWKSQ1W6G20WT59E9
kind: issue
created: 2026-11-28T19:05:46.229Z
---
- **Since**: 2026-11-29
- **Problem**: B100 發現某機同時有兩份 summary.json（XDG_RUNTIME_DIR 未設時 writer 落 /dev/shm/autopilot-<uid>/）。讀側已由 B100 收斂正確，但舊 /dev/shm 複本持續觸發 B100 分歧 warning（假分歧），且該機 XDG 未設前刪了會被 writer 重建。
- **Impact**: export/push 在该機每次都吐假 warning，遮住真分歧。
- **Trigger**: hangar 在该機設好 XDG_RUNTIME_DIR 之後
- **Source**: hangar 透過 PM 01M8HRNSDZYCQBSZ8P67TYWWDM 問「/dev/shm 舊 summary.json 要不要清」；本席裁定：要清，配 XDG 一起，不單清（lane 回覆 01M8HRPM3G40C5HX0SEZKYFGV0）
- **Pointer**: hangar 執行。順序：(1) 該機設 XDG_RUNTIME_DIR；(2) 讀回確認 writer（usage collect）只寫 run/user；(3) 刪舊 /dev/shm/autopilot-<uid>/codeforge/usage/summary.json；(4) 回報本席關單
- **Context**: 讀側 B100 已上 live（c11a957 已併、ops 換版帶 186a9ac）。本件只追蹤 host 側清理，非 code 改動。
- **Report**: hangar 透過 PM 01M8HRNSDZYCQBSZ8P67TYWWDM 轉問（18:24Z 前後）；lane 決定「配 XDG 一起清」
- **Reply**: lane 回覆 PM 01M8HRPM3G40C5HX0SEZKYFGV0（本件登記即回覆內容）
