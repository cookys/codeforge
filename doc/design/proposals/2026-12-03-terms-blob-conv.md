# 提案：用語鍵 `blob.expired`、`conv.unread`

- 單號：01M8WXX1B30QX1PSZRBT4SQQMN（PM 裁 A，msg 01M8WWZ7C4）
- 落點：autopilot `mods/tux/tokens.json` 的 `terms`（本文只提案，未改該檔、未實作 fleet 端）
- 規則來源：fleet `docs/plans/2026-11-21-console-view-catalog.md` §4.3（先進 tokens，再進目錄）。本席讀不到該檔，欄位形狀照 tokens.json 既有條目與 fleet--claude 轉述。

## 定義

| 鍵 | 意義 | 發出方 | 欄位 | zh-TW | en | 禁用同義詞 |
|---|---|---|---|---|---|---|
| `conv.unread` | C12 對話：有一則推送訊息操作員還沒讀 | alfred（owner） | `message_id`（推送帶入） | 未讀 | Unread | 新訊息、未看、待讀、New、Unseen |
| `blob.expired` | C13 附件：blob 超過保留期（14 天），內容取不到 | alfred（owner） | 建議 `ref`（blob sha256）、`expired_at_ms`；catalog 原文未列欄位，待 alfred 確認 | 附件已過期 | Attachment expired | 附件已失效、附件不存在、檔案遺失、Not found、Missing |

## 建議加進 `terms` 的內容

```json
"conv.unread": { "zh-TW": "未讀", "en": "Unread" },
"blob.expired": { "zh-TW": "附件已過期", "en": "Attachment expired" }
```

兩詞都沒有拉丁縮寫，不需要 `zh_main`。

## 併入前要確認

1. 既有鍵是底線寫法（`pending_decision`），這兩個帶點號。照 catalog 保留點號；併入時跑 `mods/tux/tokens.test.js` 確認沒有鍵名限制。
2. 既有 `expired` 是「已失效」、`overdue` 是「過期」。`blob.expired` 用「附件已過期」指保留期屆滿；若 §4.3 要求一詞一義，改為「附件已失效」並把「附件已過期」列為禁用。
