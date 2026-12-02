---
id: 01M8VWJR6SZ2FRQME0X29WJAPH
kind: issue
created: 2026-12-02T17:24:34.137Z
---
hangar 讀回（單 01M8TBDFG5 讀回，hangar--claude 2026-12-02T17:0xZ）發現：`--notoken`（自有登入）席位 `codeforge statusline` 不寫 quota 檔，`fleet seats --quota` 該列 SOURCE=no_quota_file、5H/7D 顯示 `-`（ctl 的 hangar--claude、pm--claude 兩席實測）。

**Problem**: 身分解析鏈 `src/usage/alias.rs` `derive()`（alias.rs:216-232）要求 `oauthAccount` 同時有 `organizationUuid`＋`emailAddress`，alias=`acct-<sha256(orgUuid+"\n"+email) 前 4 碼>`。個人帳號（personal login）的 `oauthAccount` 沒有 `organizationUuid`（實測：emailAddress 有值、無 orgUuid），derive 回 None → `record_quota_with` 走「no login: unattributed, nothing written」（statusline.rs:492，PM 01M7052H79 設計）→ 整類席永久無 quota 歸名。帳號欄位詞彙已用本席位 .claude.json 驗證：org 帳號同時有 `accountUuid`＋`organizationUuid`；個人帳號有 `accountUuid` 無 `organizationUuid`。

**Impact**: `--notoken`／個人登入席（ctl hangar--claude、pm--claude 等）在 `fleet seats --quota` 永遠 `-`；操作員看不到這些席的 5H/7D。不影響 statusline 其他功能。

**Fix sketch**: `derive()` fallback：無 `organizationUuid` 時改用 `accountUuid`＋`emailAddress`（同一 hash 公式）；兩者皆缺才回 None。org 帳號行為不變（優先 organizationUuid）。注意 alias 穩定性：個人帳號日後取得 organizationUuid 時 alias 會變（quota 欄會分欄）——在測試註明此取捨。`classify_login` 的 `IdentityTier::Present` 判定同步放寬。

**來源**: hangar--claude 探針（reply 01M8VWH4Z2ENHZJD40K3AM1EKN）；解析鏈調查 2026-12-02。
