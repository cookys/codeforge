---
id: 01M8HDDA24YZYMSRHAVJT66WTG
kind: issue
created: 2026-11-28T15:47:02.852Z
---
## 為什麼

doc/specs/codeforge-usage.md:78 寫「合併規則照舊（同一帳號寫同一個檔，以最新寫入者為準，同 org）」——已過時。fleet 單 01M8H0K7（P1 修法，develop ce99bc7/91f2990）改掉了這條：**org_id 未知的寫入者（alias pin 路徑）不得 coalesce 進 org 已知的檔**；org 已知的寫入者之間仍以最新寫入者為準。規格落后於已決定的行為，違反 repo 的 cross-project sync rule（設計決定要落 spec）。

## 做法

改該條「合併規則照舊」一句為現行行為：兩類寫入者（derive 帶 org_id／pin 不帶）+ 拒收語意（snap.org_id=None 且檔 org_id=Some → 整個快照不寫入該檔）+ 一句根因（acct-61468014 兩本帳 coalesce 成 max，by-pool 79% vs pane 62%）。只動這一段，其他段落不動（B94 動的是同一檔另一段，留意 rebase）。

## 驗收

文句與 src/usage/quota.rs merge_snapshot 現行代碼逐句對得起來；doc-drift 閘綠（check-all 內）。effort:xs。
