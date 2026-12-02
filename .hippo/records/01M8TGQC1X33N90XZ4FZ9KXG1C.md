---
id: 01M8TGQC1X33N90XZ4FZ9KXG1C
kind: handoff-note
created: 2026-12-02T04:38:08.189Z
---
## 目標
PM 裁 B（01M8TG7F5H409QG228FAMJZY61）誤推撤下已全數完成；回到 drain 狀態等 rollout 讀回。

## 現況
- 主 clone 在 develop @ **c31894d**（guard 合併），乾淨、已推 origin。worktree/分支已清。
- 撤下：origin archive heads/tags 讀回 0、main e1729496 不變；私有備份 /srv/git/codeforge-archive.git 93 refs 逐筆核 sha。
- guard 收緊 d35caf3：公開遠端只准 develop/main、override 退役、gh visibility fail-closed、拒絕落 audit；實測帶 override 推 archive ref 被拒 exit 1。
- 01M8TFSTN task_result 已交（result_sent）；PM 回報已送（01M8TGPCFC1MAX67YA63N9AXJ4）。

## 已決事項(不重議)
- 「main 以外」實作成 develop＋main（既有授權表 lane 可直推 develop）；PM 要收成只准 main 再改。
- 公開遠端無 client-side bypass；要上非 develop/main 的 ref＝改 guard（reviewed commit）。
- content-guard 的 override（home-path 掃描）是另一層，未動。

## 下一步
1. 等 hangar rollout result（01M8TB6HXVGSNJJ73FYF7Q1XZS，ctl sha16 先回）→ 請 mnemos 跑 codeforge_ship.sh → 讀回 provenance.digest_backend=claude → task_result done 結 01M8TE97NBCZ21ATFHXZG9Y0Z1。
2. quota 單 01M8TAKZ5MBZ9D4SK3MWQFD4ZR rollout 出完 → 讀回 ≥3 席 5H 欄 → task_accept。
3. band watch 01M8TFRCFQ6JKRM0S9ZMFEVPBY 觸發 → 通知 updater 重測 → task_comment 補源單。
4. 停收新單（drain）；KK4XR 續單 typed-wait 至 2026-12-08T10:00Z、B119 至 2026-12-04，勿動。

## 驗證方式
- git ls-remote origin 'refs/heads/archive/*' 與 'refs/tags/archive/*' 皆 0。
- git ls-remote /srv/git/codeforge-archive.git | wc -l = 93。
- CODEFORGE_PUBLIC_PUSH_OVERRIDE="x: y" git push origin refs/tags/archive/chore/v76-gate:refs/heads/archive/probe → exit 1 被拒。

## Read-order
1. codeforge-lane-state.md — 席位現況
2. public-push-guard-lessons.md — 事故教訓
3. fleet-task-result-affected-format.md — 交件格式

## 陷阱
- env override 用 per-command 前綴不 export：ambient var 會洩進 check-all 內的 guard 測試 Red 案例。
- push/commit 結果 redirect 到檔＋echo EXIT，別 pipe（吞 exit code，二度）。
- fleet 訊息 40 碼 hex 被 secret_detected 擋：用短 sha。
- check-all 需 PATH 加 cargo bin＋AUTOPILOT_DIR 前綴，自己的呼叫、讀 exit code。
- 測試指令要 timeout 前綴（bash-test-timeout-guard）；rm 變數路徑被 bash-launch-guard 擋，先展開成字面路徑。
