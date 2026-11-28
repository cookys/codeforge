---
id: 01M8HH419ZQBVFQRMJFXMKB6AH
kind: issue
created: 2026-11-28T16:51:53.279Z
---
**問題**：`locales/*.yaml` 的「G40 quota mirror view」段落自我宣告與 `plugins/forge-stats/hooks/strings.ts` 的 quota* 字詞鏡像，但對應純靠默契：(a) 兩邊命名不同形（yaml `quota.fleet_title` ↔ ts `fleetTitle`，一個有 quota 前綴一個沒有）；(b) 鏡像區 63 鍵裡 31 鍵在 ts 找不到（有些是 Rust 獨有字詞、有些是真漂移，無人分得出）；(c) scripts/tests 對 strings.ts 零引用——完全沒有機械檢查。B97 順帶踩到第二個洞：非鏡像的新鍵（Rust stderr 用的 `quota.merge_refused`）放進鏡像區段內不會被任何人擋。

**做法**：加一支 `scripts/quota-strings-parity.sh`（或 Rust 測試）：解析 en.yaml 鏡像區鍵集合與 strings.ts 的 quota*/usageV1* 鍵集合，用明碼對應表（例 `quota.fleet_title` ↔ `fleetTitle`）映射後比對，差集不在 allow-list 就 fail；Rust 獨有字詞進 allow-list 並各附一行理由。鏡像區邊界用兩檔各自的 section comment 標出，區外鍵（如 `quota.merge_refused`）不参与比對。掛進 check-all。

**驗收**：現行 HEAD 通過（31 筆 yaml-only 全部對應成功或入 allow-list）；反向探針——從 allow-list 刪一筆必須 fail。受影響測試全綠、merge gate 過。
