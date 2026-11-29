---
id: 01M8M570MCG0EW4NF1XPE4B3HH
kind: issue
created: 2026-11-29T17:21:31.276Z
---
- **Problem**: commit 475eed8（docs(knowledge)，已推公開 origin）把帶家目錄路徑（該機帳號名）的知識檔內容帶進了公開歷史。PM 裁定（fleet 01M8M1KBP2HNBXAD7FVNQ7BTBM，2026-11-29）：現在不改寫歷史、不開卡（帳號名稱非憑證）；810c302 已把檔內寫法改成 ~ 並防再犯，hippo 有同類先例（等下次大版本匯出或公開發布再一併開卡）。本列是這筆債的正式登記。
- **Impact**: 公開歷史含機隊帳號名與路徑樣式。非憑證、低敏感，但公開可見，且同類洩漏（工作區閘掃不到 commit 內容）會一再發生，直到 pre-push 內容閘落地。
- **Trigger**: parked
- **Effort**: S
- **Source**: PM 裁定 01M8M1KBP2（2026-11-29）；引入 sha 475eed8、修正 sha 810c302
- **Pointer**: .claude/knowledge/（該檔現況為 ~ 寫法）；pre-push 內容閘見 feat/push-content-guard
- **Context**: 處置（歷史重寫 or 接受並記錄）到時開卡由操作員裁定，本列只登記債；帳號名稱本身不改為寫進任何新檔。
