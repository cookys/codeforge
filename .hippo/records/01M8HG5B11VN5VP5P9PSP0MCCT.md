---
id: 01M8HG5B11VN5VP5P9PSP0MCCT
kind: issue
created: 2026-11-28T16:35:07.425Z
---
**問題**：B96 的合併拒絕提示（`merge_snapshot_with_warn` 呼叫端傳入的那行「該帳的 org 已知，本次讀取無 org_id，合併已略過」）是硬編碼正體中文，沒走 `locales/*.yaml`。repo 慣例是 UI 字串進 locales 兩檔（Conventions/I18n）；usage 顯示層的既有字串都經 `quota_view::Tr::current()`，這行是 quota 路徑上第一條漏掉的。

**影響**：`CODEFORGE_LOCALE=en` 的操作員在主動診斷（手動跑 statusline）時看到一條中文；之後要翻其他語系時這行會漏翻。功能不受影響（B96 核心——拒絕可見——已達標），是慣例債。

**做法**：把提示文案放進 `locales/en.yaml` + `locales/zh-TW.yaml`（鍵名比照 `quota.*` 家族），statusline 呼叫端用 `quota_view::Tr::current()` 取文案再傳給 `merge_snapshot_with_warn`；`quota.rs` 不 import Tr（保持純核心），文案由呼叫端決定。測試改斷言鍵存在與非空（比照既有 i18n 測法）。

**驗收**：受影響測試全綠；手動沙箱跑 statusline（同 B96 餵法）在 `CODEFORGE_LOCALE=en` 下看到英文行、預設看到中文行；merge gate（scripts/check-all.sh）EXIT=0。

**指針**：src/cli/statusline.rs（merge_snapshot_with_warn 呼叫點）；src/usage/quota_view.rs（Tr）；locales/{en,zh-TW}.yaml；fleet 01M8HEPRPSWH7M2KDNMEGHD409（B96 原單）。
