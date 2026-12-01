---
id: 01M8RS5J6TX80QZ9ZWK4BNERTH
kind: issue
created: 2026-12-01T12:27:12.986Z
---
- **Problem**: band fleet 快取的 XDG_RUNTIME_DIR 後備路徑 /tmp/autopilot-band-fleet-<uid>：mkdir -p -m 700 對已存在的目錄不會改權限或確認屬主，他人預先建立的目錄會被接受，能餵假快取給 band 顯示。AP 機制審查（fleet 單 01M8RS283J）的後續小項二，明確不擋換版。
- **Impact**: 只影響 band 顯示、且只在沒有 XDG_RUNTIME_DIR 的主機；目前機隊主機都有 XDG，實際暴露面趨近零。
- **Trigger**: ready
- **Effort**: S
- **Source**: AP 機制審查回報（fleet 訊息 01M8RS3X20N3KCFFFXA3QD4NG7）
- **Pointer**: mods/live/fleetcache.ts（後備目錄建立處）
- **Context**: 修法二選一：mkdir 後加屬主檢查（uid 對上才用）；或移除 /tmp 後備（無 XDG 就直跑不快取）。
