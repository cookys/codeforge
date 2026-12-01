---
id: 01M8RS5J0ZKK9GDAC4J54K1J17
kind: issue
created: 2026-12-01T12:27:12.799Z
---
- **Problem**: band fleet 快取（fleet 單 01M8RDFZQ，已併 autopilot develop 557513ce1）決定寫入（approve/reject）走 bandRawRunner 旁路拿新資料，但一般輪詢（knowledge-review 列表、open-decision show）走 30s 快取——另一席或同席在 30 秒內的寫入不在快取裡，剛處理的候選會短暫再冒出來，最長 30 秒自癒。AP 機制審查（fleet 單 01M8RS283J）的後續小項一，明確不擋換版。
- **Impact**: 決定後 30 秒內待決頁可能重複顯示剛處理完的候選，操作員可能重複開同一張卡；資料無損。
- **Trigger**: ready
- **Effort**: S
- **Source**: AP 機制審查回報（fleet 訊息 01M8RS3X20N3KCFFFXA3QD4NG7）
- **Pointer**: mods/live/fleetcache.ts（快取寫回點）；決定寫入的旁路在 register.ts bandRawRunner
- **Context**: 修法二選一：決定寫入成功後把新列表寫回快取；或對 knowledge-review 列表、open-decision show 兩個 argv 用較短 TTL。
