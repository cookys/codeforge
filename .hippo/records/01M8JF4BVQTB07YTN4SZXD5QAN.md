---
id: 01M8JF4BVQTB07YTN4SZXD5QAN
kind: issue
created: 2026-11-29T01:36:21.367Z
---
- **Since**: 2026-11-29
- **Problem**: scripts/rollout-bundle.sh 產出的驗證指令寫死 ${CARGO_HOME:-$HOME/.cargo}/bin/codeforge；部分主機的 codeforge 裝在 ~/.local/bin，交付時要手改指令。
- **Impact**: 每次換版交付多一步手改，容易貼錯路徑。
- **Trigger**: 下次用 rollout-bundle.sh 交付時處理
- **Source**: B102（k39）審查備註，本輪登記
- **Pointer**: scripts/rollout-bundle.sh（verify 行組版）；各主機安裝路徑清單在 hangar inventory
- **Context**: 驗收＝rollout-bundle.test.sh 新增控制項綠（指定自訂目錄時 verify 行用該目錄）；既有 8 控制項不動；只動 scripts/rollout-bundle.sh(.test.sh)
