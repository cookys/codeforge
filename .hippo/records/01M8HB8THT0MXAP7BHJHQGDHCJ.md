---
id: 01M8HB8THT0MXAP7BHJHQGDHCJ
kind: issue
created: 2026-11-28T15:09:38.746Z
---
## 為什麼

fleet 單 01M8H0K7（quota alias 依 org 切開，done 91f2990）之後，hangar ops（log:1438，單上留言 12:15Z）要求：summary.json 帳號列加 `org_id` 欄（**只前 8 碼**），讓配額歸屬能直接證明——現在 summary 沒有 org_id， cuda 那台 acct-d5435540 燒 twgame 額度的事只能靠 alias＋reset 時間對照來推。

## 現況與契約

- `org_id`（organizationUuid 原字串）已在 `codeforge.quota/1` 本機快照（src/usage/quota.rs:127）；`AccountView.org_id` 已在（alias.rs:125）。
- 契約目前**刻意不讓它進 summary**（doc/specs/codeforge-usage.md「不進 summary、fleet-quota.json、usage push」，org uuid 是穩定識別符）。本單是受控反轉：只進 summary.json（本機檔）、只前 8 碼、usage push 照舊不帶。
- summary.json 的帳號列鍵集是固定的（src/usage/summary.rs:61 `ACCOUNT_KEYS`），但有 `ACCOUNT_OPTIONAL` 可放選填鍵；schema 自描述（summary.rs:120 的 json blob），pane 照它驗證。

## 做法

1. 讀側：帳號列有 org_id（Some）時輸出 `org_id`＝前 8 字元（hex uuid，ASCII；仍走 chars 截）；None/pin lane（unknown）整個鍵省略——**不寫空字串、不寫 unknown 字面值**。
2. 契約面：ACCOUNT_OPTIONAL 加鍵；validation（win/m 那組）驗 8 碼 hex；pane 端（forge-stats plugins/pane usage 頁＋AP schema 驗證）確認收選填新鍵不破圖——收不下就同步 AP（分工 d-8046739d：畫面歸 codeforge、機制歸 AP）。
3. 契約文件：doc/specs/codeforge-usage.md 該段改成「前 8 碼進 summary.json；fleet-quota.json、usage push 照舊不帶」。
4. 紅測先行：同帳號有 org_id → summary 帳號列帶 8 碼前綴；pin（org 未知）→ 鍵不存在；usage push 的 payload 不含 org_id（防外流回歸）。

## 驗收

check-all 綠；g40-real-data fixture 若含該鍵要過負探針；交件附 fleet 單 01M8H0K7 的 comment 一行（hangar 可開始歸屬證明）。
