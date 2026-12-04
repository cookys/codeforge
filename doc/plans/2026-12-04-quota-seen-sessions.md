# 配額檔記多個 session（B125，PM 01M8ZCCXF B）

Fleet: 01M8ZCD4CSRCFDMH70MNAH1HHW。上線日：2026-12-04（併 develop；換版另要 PM go）。

## 問題
每帳號一個配額檔，每窗只記一個 `seen_by`。同帳號多席時只有最後寫的那席被 courier 對上。

## 格式（只加欄位，`seen_by` 不變）
頂層 `seen_sessions`: `[{"id": "<session id>", "at_ms": <ms>}]`

- 只有帶 `rate_limits` 讀數的一次寫入才登記本 session（讀數輸掉合併也登記）。
- 同 id 只留最新 `at_ms`；超過配額檔最大有效期的項目丟掉；最多 32 筆，丟最舊的。
- id 沿用 `valid_session`；壞項目讀檔時略過。
- 登記不得更新 `written_at_ms` 或任何窗的值（舊讀數照樣要老化）。
- 寫檔節流：本 session 不在清單，或它的項目已超過 `WRITE_EVERY_MS`，才為了登記而寫。

## fleet 端（子單）
courier 比對改成 `seen_by == sid` 或 `seen_sessions[].id == sid`（項目未過期）；百分比仍取自該檔。

## 驗收
兩邊各有測試；codeforge：兩個 session 輪流寫同一帳號，檔內兩個 id 都在。上線後 ctl 同帳號兩席都是 SOURCE=statusline。

讀端補充（審查）：同一 sid 命中多檔（換帳號後）時，取該 sid 命中時間最新的檔，不看檔的 `written_at_ms`。
