# B120 待決頁按鍵模型與自繪 keyhint — 一頁設計

- Fleet-Task: 01M8MD4T416EAYN7VT6PVCC9KX ｜ 2026-11-30 ｜ 規格在本 repo，實作在 autopilot `mods/live`（pages/keys.ts、pages/decide.ts、v74/contract.ts、locales）
- 依據：操作員裁定（經 PM 01M8M8EVG，2026-11-30）「待決頁按鍵提示改為『空白鍵:送出・j/k:選卡片・其餘鍵:選答案』，連同選答機制一起重構，不做過渡性小修」；PM 門檻（01M8M95K1）：先過本設計，自繪 keyhint 雙主題對比腳本實測 ≥4.5。
- 現況錨點：autopilot develop tip；鍵表 `pages/keys.ts`（routeKey）、選項繪製 `pages/decide.ts:optionSegs`（自繪 `[a] label`＋`press:'key:x'`）、頁腳 `v74.b.border.decide`、R6 字母映射 `v74/contract.ts:pickKeys`、MAX_OPTS=5。

## 1. 新按鍵模型（待決頁、pane 握鍵盤時）

| 鍵 | 動作 | 說明 |
|---|---|---|
| 空白鍵 | 送出目前卡 | 有答案（decideLine 成形）即送，走既有 per-card `hold`＋8 秒 `u` 反悔窗；無答案＝no-op。取代 s/y 兩段式預覽（裁定選項 A，見 §4）。 |
| j / k（↑ / ↓ 同義保留） | 選卡片 | 游標上下。 |
| 其餘字母鍵 | 選答案 | 依 R6：選項自帶字母者优先（現有 pickKeys claim 機制不動），其餘按序 a,b,c(,d,e)；第 6 項起維持 f6.. 唯讀。 |
| m / u / f / e / w / Esc | 不動 | 附註、反悔、fill、展開背景、收合、還鍵盤（Esc 同時解除未送狀態）。 |
| 1–9 / 0 / r / p | 不動 | 頁切換（字母不與數字頁鍵衝突）。 |

**移除**：p/n、h/l（與 j/k 重複的換張）、s/y/x（批次預覽三段）、v（單卡版切換；裁定選項，見 §4）。
**文字模式優先**：附註輸入中（textMode）空白照樣打字（routeKey textMode 分支在最前，現行即如此），空白=送出不吃進輸入模式。
**ask 列**：askFocus 時 j/k 維持 ask_move（現行已是「選」語義）。

## 2. 自繪 keyhint 與對比

- 頁腳規則線字串改為：`空白鍵 送出 · j/k 卡片 · 其餘鍵 選項 · w 收合 · {keys} · Esc`（`{keys}`＝鍵盤在 pane 狀態標，現行機制）。全列走 `dimSeg`→inactive theme key——B114 機制已證：CC 按作用中主題量化，dark #949494（5.50）／light #626262（6.10），雙主題 ≥4.5。
- 選項列維持現行自繪 `[a] label`＋`press:'key:x'`＋PALETTE.action 明色（現行 optionSegs 即此結構，不另發新件）；**不使用 Button `hotkey` 屬性**，故無 CC Button chrome（#8787ff）可露出。
- 「零尺寸 Button 收鍵」修正：`Button.hotkey` 只收一位數字或單一小寫字母（doc/specs/codeforge-mod-ui.md §3），**空白鍵收不進 Button**；空白由 pane 鍵回調收（`register.ts:paneKey` 收原字串鍵）。故本設計＝鍵全部走 routeKey 鍵表，click 路徑靠既有選項 Button `press`（G11 場景不 regression）。偏離 PM 原話之處在此，理由如上，PM 審本頁時裁。
- **實作預探針 P0（先於一切代碼）**：真終端實測 pane 握鍵盤時 host 是否把 `' '` 送進 `paneKey`。不送→退回「Enter=送出本卡」並回報操作員裁（不硬做、不加防呆）。

## 3. 對比量測與結案鏈

1. 落地後由 autopilot 在 develop tip 重採 209x49 雙主題金樣（含 strip 與提示行）＋80x12 dark，交 codeforge 摺進 `scripts/contrast-fixtures/`（B118 同批鏈）。
2. `./scripts/check-contrast.sh` 雙主題 PASS（文字 ≥4.5、非文字 ≥3.0）；反向探針：金樣不得再出現 `38;5;105`（#8787ff）run。
3. 移除豁免 `cc-button-hotkey-light`（`scripts/contrast-exemptions.json` 到期條件即本列落地，PM 01M8M95K1）。
4. 鍵表回歸：keys.ts 路由表測試（空白/j/k/其餘字母、textMode 空白、移除鍵 no-op）＋R6 pickKeys 測試不破。
5. 交件逐頁與設計稿並排（PM 01M7WKQJ），依本頁 §1 表逐鍵核。
6. 範圍註記：wide v5 金樣不在 B120 範圍（PM 裁定 01M8N7WWHSZ，2026-11-30）——對比結案鏈只看 §3.1 的 209x49 雙主題與 80x12 dark。

## 4. 待 PM 裁定（附建議）

- **A. 送出語義**：建議＝空白逐卡直送（有答案即送、u 反悔窗保留），廢 s/y 批次預覽。替代＝空白等值現 s（y 仍確認）——則提示文案「空白鍵:送出」與兩段式行為不符，需操作員再確認。
- **B. v 單卡版**：建議移除（C 雙欄/209x49 已是主形；v 屬舊調試鍵）。保留則提示行多一項、違 R7。
- **C. p/n、h/l**：建議全移除（j/k 已覆蓋，多鍵重複正是操作員要收掉的混亂源）。

## 5. R1–R7 對照

R1 操作區在下方不動（頁腳規則線原位）；R2 在 v7.4 框架上改鍵表與提示文案、零版面重設計（偏離清單：無）；R5 全部腳本驗（§3）；R6 字母=選項照舊，claim 機制不動；R7 頁腳只留一行五項、完整鍵表挪 9 說明頁（v74.b.help.keys_* 改寫）。
