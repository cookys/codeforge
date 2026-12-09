# CodeForge backlog

格式依 autopilot `references/backlog-entry.md`；一列一件，細節放在 Pointer 指的地方。自動派工從 Status=open 且 Trigger-Type=ready 的列取下一件。本檔由 `scripts/backlog-view.sh` 從 hippo 紀錄庫產生，不要手改。

<!-- next-id: B126 -->

### 兩個 dream 同時跑時 signal cursor 競態
- **Id**: B1
- **Status**: done
- **Since**: 2026-04-16
- **Origin**: self
- **Problem**: 兩個 dream 同時執行時，signal cursor 可能在任一方寫入前被讀兩次，造成重複的 L1 條目。
- **Impact**: 偶爾出現重複的 L1 知識條目；目前單人使用風險低。
- **Trigger**: Phase 2 daemon 接手所有寫入之後；或多專案共用 CODEFORGE_DIR 時出現重複條目
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 早期設計審查；2026-06-15 global SessionEnd 上線後重新評估
- **Pointer**: none
- **Context**: 範圍 dream compile 與 signal_cursors；已由 busy_timeout=5000 緩解；daemon 尚未接管 signal_cursors（2026-04-17 確認）

### FTS5 搜尋支援中日韓斷詞
- **Id**: B2
- **Status**: open
- **Since**: 2026-04-16
- **Origin**: self
- **Problem**: 全文搜尋的分詞器不會切中文，搜「重複」這類詞可能漏掉結果。
- **Impact**: 中文記憶搜尋有漏檢，條目變多後更明顯。
- **Trigger**: 使用者回報中文搜尋漏檢，或 FTS 語料超過 500 筆
- **Trigger-Type**: event
- **Effort**: M
- **Source**: 早期設計審查
- **Pointer**: none
- **Context**: 需 ICU 或 jieba 外部相依，要先 survey；範圍 memory_fts 與 memory/fts.rs

### 徽章系統沒有任何事件會授予
- **Id**: B3
- **Status**: open
- **Since**: 2026-04-16
- **Origin**: self
- **Problem**: 徽章表和授予函式都在，但沒有任何遊戲事件會去授予徽章，寵物頁只會列出空的清單。
- **Impact**: 徽章功能形同不存在，玩家看不到成就回饋。
- **Trigger**: 決定哪些事件（擊殺、區域精通、里程碑）授予徽章時
- **Trigger-Type**: owner
- **Effort**: M
- **Source**: Phase 2b 出貨時留下
- **Pointer**: doc/specs/codeforge-mud-engine.md
- **Context**: 範圍 pet/badges.rs 與 badges 表

### ingest 的 ChatGPT 匯出格式解析
- **Id**: B5
- **Status**: open
- **Since**: 2026-04-16
- **Origin**: self
- **Problem**: ingest 指令宣告支援 ChatGPT 匯出，但解析器可能處理不了所有格式變體（JSON 與 markdown）。
- **Impact**: 匯入 ChatGPT 對話時可能失敗或漏資料。
- **Trigger**: 有人要求 ChatGPT 遷移，或第二位使用者採用 CodeForge
- **Trigger-Type**: event
- **Effort**: M
- **Source**: 早期設計審查
- **Pointer**: none
- **Context**: 範圍 cli/ingest.rs

### 真實 production ship 對 live Mnemos 端到端驗證
- **Id**: B13
- **Status**: done
- **Since**: 2026-06-15
- **Origin**: self
- **Problem**: ship 的端到端只在隔離測試庫驗過；真實 session 結束後對正式 Mnemos 的整條鏈還沒跑過一次。
- **Impact**: 正式環境的 ledger 是否真的落地沒有證據，且失敗佇列會持續累積。
- **Trigger**: 下次 Mnemos server 在跑時，確認真實 session-end 的 ledger 進了正式腦
- **Trigger-Type**: event
- **Effort**: S
- **Source**: ship-online 專案上線後的收尾缺口
- **Pointer**: doc/specs/codeforge-ship.md
- **Context**: 驗完後用 ship --resend 清掉 ship-failed 佇列；失敗只排隊不阻塞，非 blocker

### improvement-queue 提示一般化成跨專案
- **Id**: B15
- **Status**: open
- **Since**: 2026-06-15
- **Origin**: self
- **Problem**: 其他專案寫進共用改善佇列的項目，沒有任何地方會在該專案顯示，因為顯示用的 hook 只裝在 codeforge 自己的 clone。
- **Impact**: 其他專案的待改善項目寫了卻沒人看到。
- **Trigger**: 想讓其他專案 session 看到自己的待改善項，或把該 hook 納入全域安裝鏈時
- **Trigger-Type**: event
- **Effort**: M
- **Source**: 2026-06-15 改善佇列歸屬修正後留下的增強項
- **Pointer**: doc/plans/2026-11-02-autopilot-hook-bridge.md
- **Context**: 2026-11-01 併入 B31（hooks 改由 autopilot 清單註冊），不單獨做；需讓專案根改由 hook 提供

### memory-recall 的 T2.1 非同步 worker 與 Phase C
- **Id**: B16
- **Status**: open
- **Since**: 2026-06-16
- **Origin**: self
- **Problem**: recall 第二階段只做了對帳與排序；非同步背景 worker 和第三階段（本機語意檢索、失敗記憶、矛盾偵測）都還沒做。
- **Impact**: SessionEnd 變慢時沒有現成解法；關鍵字檢索品質不足時沒有升級路。
- **Trigger**: dream/ship 在 SessionEnd 開始有感卡頓；或關鍵字 recall 品質證實不足
- **Trigger-Type**: event
- **Effort**: L
- **Source**: 2026-06-17 使用者決定延後（觸發條件未成立）
- **Pointer**: doc/plans/2026-06-17-memory-recall-phase-b.md
- **Context**: 語意檢索依分工歸 mnemos（B33），開做前先確認不重複；設計母本 doc/proposals 下的 memory-recall 提案

### session-digest 落地審查的低優先殘留
- **Id**: B17
- **Status**: done
- **Since**: 2026-06-17
- **Origin**: self
- **Problem**: digest 落地審查留下三個已接受的小問題：ingest 刪檔前有極小的時間競態、權限錯誤被靜默吞掉、改善佇列不是原子寫入。
- **Impact**: 極少數情況下 digest 被誤刪或漏記，且難以診斷。
- **Trigger**: 觀察到靜默漏記或 digest 競態丟失，或順手整理改善佇列寫入時
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 2026-06-17 獨立審查
- **Pointer**: none
- **Context**: 範圍 session-digest.js 與 dream/ingest_digests.rs；2026-06-17 審查處置為接受現狀

### spec 寫了設計但程式還沒跟上（ship 與 MUD）
- **Id**: B18
- **Status**: open
- **Since**: 2026-06-18
- **Origin**: self
- **Problem**: 文件審查發現幾處設計尚未實作：ship 不掃 session 紀錄取證據、provenance 欄位不全、已 ship 仍先做 digest、寵物技能無戰鬥效果、缺少 Void 怪與傳說村莊。
- **Impact**: ledger 缺 session 證據，浪費重複的 LLM 呼叫，MUD 深度不足。
- **Trigger**: 各子項獨立：想要 ledger 帶證據、成本統計、省重複 digest、技能戰鬥或新怪物村莊時
- **Trigger-Type**: event
- **Effort**: L
- **Source**: 2026-06-18 doc-code-drift 審查
- **Pointer**: doc/specs/codeforge-ship.md
- **Context**: spec 頂部有未實作標記，補程式時一併清；auto-cite 已於 2026-07-02 完成，不在此列

### should_refresh 的 cache_stale 分支是死路徑
- **Id**: B21
- **Status**: done
- **Since**: 2026-06-23
- **Origin**: self
- **Problem**: 健康檢查的重新探測判斷中，快取過期那一支在現有常數下永遠被先判斷的 TTL 條件蓋住，不會被執行。
- **Impact**: 日後調高常數時語意可能出錯；目前無影響。
- **Trigger**: 調高 PROBE_TTL_MAX 超過 3600 秒，或決定清掉這道保險分支時
- **Trigger-Type**: event
- **Effort**: XS
- **Source**: 程式碼審查
- **Pointer**: none
- **Context**: 範圍 mnemos/health.rs 的 should_refresh；程式碼已加註解

### statusline 每次繪製逐檔解析 L1 概念數
- **Id**: B24
- **Status**: done
- **Since**: 2026-06-23
- **Origin**: self
- **Problem**: 計算有效概念數時每次繪製都逐檔解析前置資料，沒有快取；概念變多後每次繪製都變慢。
- **Impact**: 概念數成長到數百筆後 statusline 會有感變慢。
- **Trigger**: concepts 目錄超過 200 筆，或 statusline 繪製延遲有感變慢
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 效能審查
- **Pointer**: none
- **Context**: 改法二選一：存進 DB 計數欄位由 dream 更新，或快取到 runtime 目錄由 dream 失效；範圍 memory/l1.rs

### 央腦燈即時反映能否真正 ship（authed 探測）
- **Id**: B25
- **Status**: open
- **Since**: 2026-06-24
- **Origin**: self
- **Problem**: 健康探測的 liveness 端點不驗 token，token 錯或缺時燈號仍是綠的，要等到 session 結束 ship 失敗才翻黃。
- **Impact**: 艦隊機器 token 設錯時，燈號整個 session 都是假綠。
- **Trigger**: Mnemos 正式環境開啟驗證，或艦隊開始多機收錄時
- **Trigger-Type**: event
- **Effort**: M
- **Source**: Mnemos 協作討論，2026-06-24
- **Pointer**: doc/specs/codeforge-mnemos-runtime.md
- **Context**: 背景探測改打 Mnemos 的 whoami 端點（已上線）餵進既有 readiness 軸，不做第三盞燈；與 Mnemos 的 fleet-ingest-rollout 對齊

### statusline 中段預留給其他狀態燈
- **Id**: B27
- **Status**: open
- **Since**: 2026-06-25
- **Origin**: self
- **Problem**: statusline 底邊中段留了空位給未來的即時狀態燈（跨 agent 連線、autopilot 模式），但目前沒有狀態來源也沒有語意。
- **Impact**: 沒有，純預留；做早了反而讓窄終端更擠。
- **Trigger**: 有 indicator 具備明確語意與狀態來源時；且須先決定是否由 autopilot band 取代
- **Trigger-Type**: event
- **Effort**: S
- **Source**: statusline 版號右對齊改動時預留
- **Pointer**: doc/specs/codeforge-mod-ui.md
- **Context**: 2026-11-01：autopilot 狀態已由它自己的 band 畫，隨 B31 決定留不留；擴充步驟寫在 statusline 程式註解內

### 小圖行數規格三處說法不一
- **Id**: B29
- **Status**: done
- **Since**: 2026-10-31
- **Origin**: self
- **Problem**: 繪圖指南說小圖最多 4 行，程式註解寫 6 行，實際五個村落都是 6 行、畫面放 5 行，新增村落時不知該畫幾行。
- **Impact**: 新村落圖案可能畫錯行數而被截掉。
- **Trigger**: 下次新增或重畫村落圖案，或動 statusline 的圖案欄
- **Trigger-Type**: ready
- **Effort**: XS
- **Source**: 2026-10-31 pet-view-snapshot 收尾的文件掃描
- **Pointer**: none
- **Context**: 先量實際能放幾列，再統一指南與註解並在測試釘住上限；只記錄，未改行數規格

### 其他四個村落的像素 sprite
- **Id**: B30
- **Status**: done
- **Since**: 2026-10-31
- **Origin**: self
- **Problem**: 目前只有 Rust 村的 Ferris 有像素圖，其他四個村落的寵物在面板上退回字元圖。
- **Impact**: 非 Rust 的寵物沒有像素圖，視覺不一致。
- **Trigger**: 使用者領養非 Rust 村落的寵物，或要求其他村落也有像素圖
- **Trigger-Type**: ready
- **Effort**: M
- **Source**: pixel-pet 專案（2026-10-31）刻意縮小範圍
- **Pointer**: doc/plans/2026-10-31-pixel-pet.md
- **Context**: 每村一組 24x24 兩幀，驗證函式會自動涵蓋；畫法要補進繪圖 skill

### codeforge 成為 autopilot 的 extension
- **Id**: B31
- **Status**: open
- **Since**: 2026-10-31
- **Origin**: owner
- **Problem**: 決定 codeforge 走 autopilot 的 extension 契約，hooks、分頁、狀態片段、設定、執行檔需求分段接上，使用者只裝 autopilot。
- **Impact**: 不做的話使用者要分別安裝兩套，hooks 仍寫進全域設定。
- **Trigger**: autopilot v3.0.0-alpha.7 重整發布後；開工前先有 extension 機制計畫並過審查
- **Trigger-Type**: event
- **Effort**: XL
- **Source**: 操作員決定 2026-11-01（卡 d-0e2e6e0d）
- **Pointer**: doc/plans/2026-11-02-autopilot-hook-bridge.md
- **Context**: Rust 本體不搬、須能單獨降級執行；hooks 段只有契約沒有程式；alpha.7 搬家期間不定掛載點

### 專案範圍知識的正本改放 pm
- **Id**: B33
- **Status**: open
- **Since**: 2026-11-01
- **Origin**: self
- **Problem**: 本機知識庫整個被 gitignore，多機開發彼此看不到；專案範圍的 lesson 計畫改由 pm CLI 寫入並跟著 repo 走。
- **Impact**: 不做的話專案知識無法跨機器共享。
- **Trigger**: 操作員對 pm 計畫拍板、fleet 通知 codeforge 寫遷移計畫；之後先開決策卡，不先動程式
- **Trigger-Type**: owner
- **Effort**: L
- **Source**: fleet 討論 2026-11-01，codeforge 已提出六項限制
- **Pointer**: doc/specs/codeforge-memory-contract.md
- **Context**: 需新增 atom 的 scope 欄位與來源 repo 欄位；遷移計畫與程式全部未開始

### 分身偵測：續行裡的 block comment 含結束符會提前結束
- **Id**: B37
- **Status**: done
- **Since**: 2026-11-02
- **Origin**: self
- **Problem**: 同一行同時有跨行續行與未閉合的區塊註解時，續行狀態蓋掉註解狀態；註解本文若含結束符，續行提前結束，可能生出假的分身怪。
- **Impact**: 只會多生假怪，不影響資料或 tick。
- **Trigger**: 下次動 dup_detect.rs 的行分類，或實際看到這種假分身怪
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B10 hetero code review 第 3 輪延後項（finding d06d04b2）
- **Pointer**: none
- **Context**: 加續行內註解狀態並補兩檔負例測試；範圍 daemon/dup_detect.rs 的 classify

### G36 第 1 階段 review 的後續（statusline 配額列）
- **Id**: B39
- **Status**: done
- **Since**: 2026-11-03
- **Origin**: self
- **Problem**: 配額列審查留下小項：權限檢查字面與計畫不一致、非 unix 不擋 symlink、黃色計算看資料不看畫面、提示被擠掉、窄 pane 寵物屬性列被截斷。
- **Impact**: 都是邊角的顯示或強健性問題，不擋使用。
- **Trigger**: 下次動 statusline 用量列或 forge-stats 摘要列、寵物分頁
- **Trigger-Type**: ready
- **Effort**: M
- **Source**: G36 第 1 階段四席審查（g2 SHIP-AS-IS，f6baef59）
- **Pointer**: doc/specs/codeforge-usage.md
- **Context**: 範圍 usage/quota.rs 與 cli/statusline.rs；glyph 寬度與 parseFleet 空錯誤兩項為 G33 Suggestion

### G36 第 2 至 5 階段 review 的後續
- **Id**: B41
- **Status**: open
- **Since**: 2026-11-03
- **Origin**: self
- **Problem**: 用量收集器審查留下小項：Codex 基準修剪後重讀、非 unix 測試、快照時間超出範圍整份驗證失敗、中文表頭對不齊。
- **Impact**: 邊界情況下收集失敗或表格錯位，不影響主流程。
- **Trigger**: 下次動用量收集器，或非 unix 建置測試；快照驗證失敗時處理 8f1b90b2
- **Trigger-Type**: event
- **Effort**: M
- **Source**: autopilot 四席審查 G36 第 2、3 輪
- **Pointer**: doc/specs/codeforge-usage.md
- **Context**: 範圍 usage/collect.rs 與 store 測試；詳見 lane/g36rest 第 2、3 輪 finding

### G38 本機 release 流程 review 的後續
- **Id**: B42
- **Status**: open
- **Since**: 2026-11-03
- **Origin**: self
- **Problem**: release 流程審查列為可延後的項目：自訂下載來源無提示、aarch64 strip 與 smoke 驗不到、清理函式未共用、輸出目錄整個被換掉、GitHub 來源辨識太嚴。
- **Impact**: 都是操作摩擦或驗證缺口，不擋出貨。
- **Trigger**: 下次改 install.sh 或 release 流程，或艦隊有了 aarch64 主機或 qemu
- **Trigger-Type**: event
- **Effort**: M
- **Source**: autopilot 四席審查 G38 第 1 至 3 輪
- **Pointer**: none
- **Context**: 範圍 install.sh、package.sh、release-local.sh；細節在審查 finding（3bd8512b、d5e5ae1f、b83770c7 等）

### G40 配額顯示的後續
- **Id**: B45
- **Status**: superseded（PM 2026-11-23：卡 d-2a19fdb5 已不在卡片庫；真資料檢查由 capacity 額度單一來源計畫 01M82TH9WZ 取代，11-25 讀取端改讀 pool-eta v2，11-26 退役 quota-mirror）
- **Since**: 2026-11-04
- **Origin**: self
- **Problem**: 配額顯示端已完成，但還等 autopilot 的契約檔與對照向量、真實 mirror 樣本與帳號卡，才能用真資料驗證。
- **Impact**: G40 里程碑（真資料顯示正確）無法驗收。
- **Trigger**: autopilot 宣布 P3 與 N37 落地，或拿到真實 mirror 樣本（卡 d-2a19fdb5），或下次動配額顯示
- **Trigger-Type**: event
- **Effort**: M
- **Source**: G40 顯示端完成時（develop，2026-11-04）
- **Pointer**: doc/specs/codeforge-usage.md
- **Context**: 拿到樣本後跑 scripts/g40-real-data/check.sh；另有 QUOTA_CONTRACT 同步測試與 fs.read 無 no-follow 選項兩項

### 其他改行程環境變數的測試（B40 同類）
- **Id**: B46
- **Status**: done
- **Since**: 2026-11-05
- **Origin**: self
- **Problem**: 數個測試仍用 set_var 改行程環境，只有模組內的鎖，與其他讀同一變數的測試平行跑時仍可能互撞。
- **Impact**: 偶發的測試 flaky，要靠重跑才過。
- **Trigger**: flaky-tests.log 再出現落在這些模組的 FLAKY 紀錄，或下次動這些測試
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B40 修完 live.rs 後盤點
- **Pointer**: none
- **Context**: 改成把環境當參數傳入；涉及 statusline、subagent_statusline、llm、mnemos/health、commentary/budget

### forge-stats 的 plugin validate 提醒
- **Id**: B47
- **Status**: done
- **Since**: 2026-11-05
- **Origin**: self
- **Problem**: plugin 驗證通過但有三個上架外觀提醒：缺 author、缺 icon、README 有非 https 連結被丟掉。
- **Impact**: 不影響載入；上架目錄時外觀不完整。
- **Trigger**: 下次動 forge-stats 的 manifest 或 README，或要上架 plugin 目錄
- **Trigger-Type**: ready
- **Effort**: XS
- **Source**: 0.0.9 升版驗證；PM 說不擋任何事
- **Pointer**: none
- **Context**: icon 需 512 至 2048 px 方形 PNG

### MUD TUI 戰鬥紀錄改成聊天室式
- **Id**: B48
- **Status**: open
- **Since**: 2026-11-05
- **Origin**: self
- **Problem**: forge-stats pane 已改成操作區在底、內容往上長，但 MUD TUI 的戰鬥紀錄仍是最新在最上面，與準則相反。
- **Impact**: 兩個介面的閱讀方向不一致。
- **Trigger**: Goal 把 MUD 後段放回目前目標，下次動 MUD TUI 時
- **Trigger-Type**: event
- **Effort**: S
- **Source**: PM 決定 MUD TUI 這次不改（2026-11-05）
- **Pointer**: doc/specs/tui-guideline.md
- **Context**: 範圍 tui/panels/combat_log.rs 與 tui/layout.rs

### band 的過期原因和修復指令被截斷（第二批 M5）
- **Id**: B52
- **Status**: dropped 2026-11-22 (舊 forge-stats pane 已不是現行路徑，由 v7.6／master-detail 取代；PM 01M82JAAKT0J7AWSQBWW8X1T2Y)
- **Since**: 2026-11-18
- **Origin**: self
- **Problem**: band 中間還有約 38 格空白，左側的過期原因和修復指令卻被截成「請執行：autopilot status run…」，結尾的 --watch 被吃掉。
- **Impact**: 違反「過期原因不截斷」（PM 01M7N33J）；照畫面打指令會跑錯。
- **Trigger**: ready；第 1 批 pin 之後即可交 autopilot
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 閘門 b1 第 3 輪 carbon M5；PM 01M7P1HY 排第二批
- **Pointer**: doc/backlog/pane-batch2.md
- **Context**: band 仍須剛好 2 列（A9 矩陣）
- **Done-Check**: `grep -q "^B52 pass" doc/design/ux-gate/pane-batch2/verdicts.md`
- **Artifact**: run
- **Needs**: none
- **ms**: pane-batch2
- **Used-by**: user
- **Queued-By**: cookys/host-console/pm--claude 01M7P72ATZJR6P0PSH2GRPD6AJ

### pane 關著時 band 第 2 列的計數不完整（第二批 M6）
- **Id**: B53
- **Status**: dropped 2026-11-22 (舊 forge-stats pane 已不是現行路徑，由 v7.6／master-detail 取代；PM 01M82JAAKT0J7AWSQBWW8X1T2Y)
- **Since**: 2026-11-18
- **Origin**: self
- **Problem**: pane 關著時「額度」沒附任何異常計數；「艦隊(✗6)」把黃色閒置線也算成 ✗；9、0 頁籤消失；[+] 和 [-] 同列沒有標籤。
- **Impact**: 不開 pane 時操作員會以為額度全部正常，艦隊的嚴重度也被誇大。
- **Trigger**: ready；第 1 批 pin 之後即可交 autopilot
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 閘門 b1 第 3 輪 carbon M6；PM 01M7P1HY 排第二批
- **Pointer**: doc/backlog/pane-batch2.md
- **Context**: 計數分紅（✗）和黃（▲/?）兩種；band 上的 Button 仍不綁數字 hotkey（A5'）
- **Done-Check**: `grep -q "^B53 pass" doc/design/ux-gate/pane-batch2/verdicts.md`
- **Artifact**: run
- **Needs**: none
- **ms**: pane-batch2
- **Used-by**: user
- **Queued-By**: cookys/host-console/pm--claude 01M7P72ATZJR6P0PSH2GRPD6AJ

### pane 第 1 批補 astra 評審（等 codex 重新登入）
- **Id**: B55
- **Status**: dropped 2026-11-27 (舊 forge-stats pane 批次已由 v7.4 框／console v5 取代；PM 01M8CTQD2Y0NDKZE295K16MHNB)
- **Since**: 2026-11-18
- **Origin**: self
- **Problem**: 閘門 b1 第 3 輪 astra 的 runner 失敗（team 帳號 codex token 失效），第 1 批只有 carbon 的判定。
- **Impact**: 閘門要求兩家都 ≥8；第二批送審時要補 astra。
- **Trigger**: 操作員完成 team 帳號 codex 登入（PM 開卡）
- **Trigger-Type**: event
- **Effort**: S
- **Source**: PM 01M7P1HY：astra 補評等登入恢復後放到第二批
- **Pointer**: doc/backlog/pane-batch2.md

### pane 開著時終端機縮窄，數字熱鍵改打進提示列（第二批 B56）
- **Id**: B56
- **Status**: dropped 2026-11-22 (舊 forge-stats pane 已不是現行路徑，由 v7.6／master-detail 取代；PM 01M82JAAKT0J7AWSQBWW8X1T2Y)
- **Since**: 2026-11-18
- **Origin**: self
- **Problem**: pane 在寬終端機（側邊）開著，終端機縮到 80 寬後 pane 改疊在提示列上方，之後按 1–9、0 一律打進提示列，分頁不切換；一開始就是 80 寬、或只縮高度（160x24）都正常。
- **Impact**: 操作員按數字想切頁，結果在對話框打出數字，可能直接送出錯字（PM 01M7PMAN：會打錯字的真 bug）。
- **Trigger**: ready；隨第 2 批一起交
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: codeforge keyprobe 11-18（Claude Code 2.1.327、已安裝的 autopilot 083cf2e9）；PM 01M7PMAN 列入第 2 批
- **Pointer**: doc/backlog/pane-batch2.md
- **Context**: 實作在 autopilot；可能是 host 換位置時沒重新登記 hotkey，要 autopilot 查清楚是自己的還是 host 的，host 的就做繞道並回報
- **Done-Check**: `grep -q "^B56 pass" doc/design/ux-gate/pane-batch2/verdicts.md`
- **Artifact**: run
- **Needs**: none
- **ms**: pane-batch2
- **Used-by**: user
- **Queued-By**: cookys/host-console/pm--claude 01M7PMANY4HGR5N2J6BNAWFD6J

### pane 寵物分頁正式上線（第 3 批）
- **Id**: B57
- **Status**: dropped 2026-11-27 (舊 forge-stats pane 批次已由 v7.4 框／console v5 取代；PM 01M8CTQD2Y0NDKZE295K16MHNB)
- **Since**: 2026-11-18
- **Origin**: self
- **Problem**: 9 寵物分頁目前只畫佔位文字「寵物分頁還沒上線」。
- **Impact**: 操作員按 9 看不到寵物；寵物只能在這一頁畫（statusline 永不畫寵物）。
- **Trigger**: 第 2 批 pin 之後
- **Trigger-Type**: event
- **Effort**: M
- **Source**: PM 01M7PMAN：寵物頁排第 3 批，codeforge 主導、autopilot 實作
- **Pointer**: doc/specs/codeforge-mod-ui.md
- **Context**: 資料走 pet.json 契約；閘門照 forge-stats-ux-gate
- **Needs**: B56
- **ms**: pane-batch3
- **Used-by**: user
- **Queued-By**: cookys/host-console/pm--claude 01M7PMANY4HGR5N2J6BNAWFD6J

### pane 沒有專案的 session：派工、審查、殘留頁只剩錯誤和不對的修復指令
- **Id**: B61
- **Status**: dropped 2026-11-22 (舊 forge-stats pane 已不是現行路徑，由 v7.6／master-detail 取代；PM 01M82JAAKT0J7AWSQBWW8X1T2Y)
- **Since**: 2026-11-18
- **Origin**: self
- **Problem**: 非 autopilot 專案的 session 開 pane，派工、審查、殘留三頁只畫「✗ 本席資料不是最新：沒有專案」加一條照做也無效的修復指令，和「資料不足，無法判定」；標題列每頁帶「✗ 槽位 無來源」，沒說要做什麼。
- **Impact**: 一般 session 是常態；三頁永遠是空的錯誤頁，修復指令誤導，紅色 ✗ 天天都在、失去警示作用。（Major）
- **Trigger**: ready；寫處置交 autopilot
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 真機走查 team 主機，autopilot 9f9dcf292（第 2 批上線版），三種尺寸 10 頁 30 張，PM 01M7QF7Z 第 (2) 項
- **Pointer**: none
- **Context**: 實作在 autopilot；截圖含真實主機名，只留在本機 scratchpad，不入庫
- **Done-Check**: `bash ../autopilot/mods/live/run-tests.sh`
- **Artifact**: code
- **Needs**: none
- **ms**: pane-batch3
- **Used-by**: user
- **Queued-By**: cookys/host-console/pm--claude 01M7QF7Z95YNS694VNC6ERSDT8

### pane 花費頁沒有任何花費數字
- **Id**: B62
- **Status**: dropped 2026-11-22 (舊 forge-stats pane 已不是現行路徑，由 v7.6／master-detail 取代；PM 01M82JAAKT0J7AWSQBWW8X1T2Y)
- **Since**: 2026-11-18
- **Origin**: self
- **Problem**: 花費頁只畫 5h／7d 額度百分比和「✗ seats --quota 沒有本席這一列」，判定「資料不足，無法判定」；160x40 帳號列還露出英文原始欄位「primary_owner」。80x24 連本席錯誤列都被擠掉。
- **Impact**: 頁名是花費卻看不到花費，操作員不知道該看哪裡。（Major）
- **Trigger**: ready；寫處置交 autopilot
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 真機走查 team 主機，autopilot 9f9dcf292（第 2 批上線版），三種尺寸 10 頁 30 張，PM 01M7QF7Z 第 (2) 項
- **Pointer**: none
- **Context**: 實作在 autopilot；截圖含真實主機名，只留在本機 scratchpad，不入庫
- **Done-Check**: `bash ../autopilot/mods/live/run-tests.sh`
- **Artifact**: code
- **Needs**: none
- **ms**: pane-batch3
- **Used-by**: user
- **Queued-By**: cookys/host-console/pm--claude 01M7QF7Z95YNS694VNC6ERSDT8

### pane 120x30 分頁列換成兩列、「0: 鍛」截字
- **Id**: B63
- **Status**: done
- **Since**: 2026-11-18
- **Origin**: self
- **Problem**: 120x30 dock 寬 70 欄，分頁列換成兩列（1–6／7–0），每種尺寸都把「鍛造」截成「鍛」；純文字截圖也看不出選中哪一頁，只能靠標題列。
- **Impact**: 多佔一列正文；標籤不一致。（Minor）
- **Trigger**: 120x30 真機確認仍會換成兩列（autopilot 0138545 起 STRIP_SPLIT_COLS=66，基準上重現不出來；PM 01M7TBE4 留列待確認）
- **Trigger-Type**: ready
- **Effort**: XS
- **Source**: 真機走查 team 主機，autopilot 9f9dcf292（第 2 批上線版），三種尺寸 10 頁 30 張，PM 01M7QF7Z 第 (2) 項
- **Pointer**: none
- **Context**: 實作在 autopilot；截圖含真實主機名，只留在本機 scratchpad，不入庫
- **Done-Check**: `bash ../autopilot/mods/live/run-tests.sh`
- **Artifact**: code
- **Needs**: none
- **ms**: pane-batch3
- **Used-by**: user
- **Queued-By**: cookys/host-console/pm--claude 01M7QF7Z95YNS694VNC6ERSDT8

### 推版的 binary 不可重現：同一 commit 各機 sha16 不同
- **Id**: B64
- **Status**: done
- **Since**: 2026-11-19
- **Origin**: self
- **Problem**: 推版走 `cargo install`，沒加 `--remap-path-prefix`，binary 帶了 clone 路徑和 `$HOME`，同一 commit 各機 sha16 不同，只能看 HEAD 加功能字串驗收。`package.sh` 已可重現（B43），缺推版改走它，以及跨 `$HOME`、跨使用者的 repro 驗證。
- **Impact**: 推版不能直接比 sha16，驗收得多一步功能檢查，也證明不了各席跑的是同一份 binary。（Minor）
- **Trigger**: ready；做法是推版改從 `package.sh` 的封存檔安裝（或套用同一組 RUSTFLAGS），再補一個跨 `$HOME`、跨使用者的 repro 檢查；推版腳本那一側歸 hangar
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 01M7QPEX 推版結果（14/14 7bd44069）與 hangar 01M7QQ2Y 的比對
- **Pointer**: none
- **Context**: 同一 commit、同一 rustc，建出來應該一樣；做好後推版要求可以改成「各席 sha16 等於 package.sh 封存檔裡的那支」
- **Done-Check**: `bash scripts/repro-check.sh x86_64-unknown-linux-gnu`
- **Artifact**: code
- **Needs**: none
- **ms**: none
- **Used-by**: e2e
- **Queued-By**: cookys/host-console/pm--claude 01M7QPZ6

### absorb 寫入 L0 時沒有記來源 slug，事後查不出某列來自哪個專案
- **Id**: B65
- **Status**: shipped b5dbeac 2026-11-22
- **Since**: 2026-11-19
- **Origin**: self
- **Problem**: `src/dream/absorb.rs` 寫入 signal 時沒記讀的是哪個 Claude 專案目錄（slug）和檔名。8a5f30a 後只讀當前專案，但事後只能用名稱比對證明不是 PM 的記憶，證明不了全部是本專案的；換版前吸進來的跨專案條目也分不出。
- **Impact**: 隱私稽核無法只計數回答「有沒有跨專案」，得去讀操作員的 Claude 目錄（要卡）。（Minor：absorbed 列不會 ship）
- **Trigger**: ready；做法是 absorb 寫入時在 signal 上帶 `source_slug`（加檔名），加測試；再出一個只計數的檢查：L0 裡 absorbed 列的 slug 不等於當前專案 slug 的數量
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: PM 01M7R1SD 的只讀比對（41 列，39 個名稱，和 PM 記憶重疊 0）
- **Pointer**: none
- **Context**: 換版前吸進來的舊列沒有 slug，只能靠新的列往後查；舊列要不要清，另外問 PM
- **Done-Check**: `bash scripts/test-flake-guard.sh cargo`
- **Artifact**: code
- **Needs**: none
- **ms**: none
- **Used-by**: e2e
- **Queued-By**: cookys/host-console/pm--claude 01M7R1SDE4K3HVE0HFCB7H389H

### 有一台主機的登入 shell PATH 找不到 codeforge
- **Id**: B66
- **Status**: open
- **Since**: 2026-11-19
- **Origin**: self
- **Problem**: 03531cc 換版後，hangar 在一台主機的登入 shell 跑 `codeforge dream --only absorb` 得 rc=127，其他 13 個帳號正常。全域 hook 的 SessionEnd 鏈和 statusline 也靠 PATH 找 codeforge，那台的 dream、ship、usage collect、statusline 可能都沒在跑。
- **Impact**: 那台的記憶、用量和 statusline 可能整個缺席，而且不會報錯。（Major：要先確認 hook 執行時的 PATH 是否也找不到）
- **Trigger**: hangar 回報那台的 binary 位置、登入 shell 與 hook 的 PATH、`codeforge doctor` 結果；修法歸 hangar，codeforge 視需要讓 install 寫絕對路徑或 doctor 報出
- **Trigger-Type**: peer
- **Effort**: S
- **Source**: hangar 01M7R1PJ 換版回報
- **Pointer**: none
- **Context**: 主機名照隱私規則不寫進 repo，見 hangar 01M7R1PJ
- **Done-Check**: `bash scripts/check-all.sh`
- **Artifact**: code
- **Needs**: none
- **ms**: none
- **Used-by**: e2e
- **Queued-By**: cookys/host-console/pm--claude 01M7R1SDE4K3HVE0HFCB7H389H

### 宿主 Input 在一般畫面放長值時 inline 重畫撕裂
- **Id**: B67
- **Status**: blocked
- **Since**: 2026-11-22
- **Origin**: self
- **Problem**: mod 的 `Input rows={1}` 在一般畫面（非全螢幕）收到很長的值時，宿主 inline 重畫錯位：上方的送出預覽、頁碼和底框疊在一起或掉到狀態列。宿主文件寫 rows=1 時長文字應在欄內捲動，全螢幕同一步驟正常，所以判定是宿主問題。
- **Impact**: 一般畫面打長附註時，預覽和確認入口看不清楚（Major）。mod 端已用「一般畫面限長、超過提示改用全螢幕」緩解（v7.6 r10 之後）。
- **Trigger**: 宿主（Claude Code）修好 inline 重畫後，拿掉一般畫面的附註長度限制並重跑 v7.6 閘門的長附註步驟
- **Trigger-Type**: external
- **Effort**: S
- **Source**: v7.6 UX 雙評 r9（兩家都列 Critical）；PM 01M80RW9 裁定 A：算宿主限制，不對外送任何東西
- **Pointer**: none
- **Context**: 宿主是 Claude Code 本身，我們改不了；等宿主版本更新時重驗
- **Done-Check**: v7.6 閘門一般畫面長附註步驟畫面可判讀
- **Artifact**: code
- **Needs**: none
- **ms**: none
- **Used-by**: user
- **Queued-By**: cookys/host-console/pm--claude 01M80RW9WV721Z113FS7QXJ1NJ

### Autopilot mods 的 bandlayout 在 12 列有 4 條測試本來就紅
- **Id**: B68
- **Status**: done
- **Since**: 2026-11-22
- **Origin**: self
- **Problem**: autopilot develop 的 `mods/live/run-tests.sh` 有 4 條 bandlayout 測試在 12 列失敗（「scrolled through at 12 rows, every line of a card is complete and none is wider than the main window」與「a tall card at 12 rows is never taller than maxRows, ends with the menu row and the quick row」各兩次）。同一批 10 條 speed tab 失敗是已記的基線，這 4 條不是；分支測試看到 14 條失敗時，要靠這張單認出它們不是新增的。
- **Impact**: 每次分支測試都得人工分辨「基線 14 條」與新增失敗，容易把新退步當基線放過（Minor）。
- **Trigger**: ready（11-26 提前：backlog ready 列只剩 1 列）；跑一次 AP `mods/live/run-tests.sh` 確認這 4 條仍紅，修掉或收進已知紅名單，交 autopilot 審
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: v7.5 修正版驗證（fa3f0246b 之前後的 mod 全套都出現同樣 4 條，AP develop 基底本來就紅）
- **Pointer**: none
- **Context**: 在 autopilot repo，不是 codeforge；開單給 autopilot 席時引用這張
- **Done-Check**: AP develop 上 `bash mods/live/run-tests.sh` 除 10 條 speed tab 外沒有失敗
- **Artifact**: code
- **Needs**: none
- **ms**: none
- **Used-by**: user
- **Queued-By**: cookys/host-console/pm--claude 01M81JXZAA4PZ351VY39ZYXRT9

### （已驗收結案，11-24）追溯單的真終端驗收
- **Id**: B70
- **Status**: done（r48 trace 四頁真終端實拍 blob 74dae1c3…@7f7b5b95b；r51 最終 sha 8351ccf84 pane 實拍；PM 01M84V54T 裁 sandbox 驗收即結、操作員自己看真 pane）
- **Since**: 2026-11-23
- **Origin**: self
- **Problem**: 追溯補齊（s1–s4）只有單元與整合測試，沒有真終端實拍；產線計數頁頂、來源跳殘留、花費頁 tok/s、過舊與讀取失敗各頁第一列都要看實際畫面。
- **Impact**: 沒實拍就不算完成（Done = used）。
- **Trigger**: ready；PM 換 pin 到 7f7b5b95b 之後
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 01M83ZQ3ACJD97H1SXJ6JDV9TG
- **Pointer**: scripts 用 capture14.py 的流程（尺寸先、鍵最後）
- **Context**: hangar 在 PM 真 pane 實拍（單 01M825HR45）為主；sandbox 補拍為輔

### codeforge 側的舊符號（寬度 A 類／Emoji）一次換掉
- **Id**: B71
- **Status**: done（11-24 全數換完：statusline／quota view 589c40a、CLI 與 local map 08bc051、vendor tux 01b559f；歷史證據文件不改；rollout 併下一次 binary 換版）
- **Since**: 2026-11-23
- **Origin**: PM 裁定（01M84GEVJ7、01M84H74A6，方案 B）；AP 側已換並加 width lint（AP feat/width-lint）
- **Problem**: codeforge 側還有舊圖示：plugins/forge-stats 約 10 檔、src/cli、src/tui、src/usage 約 9 檔，以及 mods/tux 重新 vendor（VERSION 3）。對照表：★→✧ ◇→◊ ●→◉ ▲→⏶ ◆→⬥ ⓘ→i ▶→▹ ②→2；操作員 10-13 驗過的 △ ○ ◌ ◐ ◍ 保留。doc/design 的歷史證據不改，現行設計語言文件（pane-design-language）同步。
- **Impact**: statusline 與 forge-stats 在 tmux／部分 Windows 終端會偏一格；狀態列是全域的，改動要走一行黃金檔測試（tests/statusline_one_line.rs）。
- **Trigger**: AP feat/width-lint 併入 develop 之後
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 01M84BZMK1810A379D4PYC498G
- **Pointer**: 掃描法見 AP mods/live/width-lint.test.js；forge-stats 畫面改動要過 UX 閘門
- **Context**: forge-stats 與 statusline 屬操作員看得到的畫面，換符號前先確認它們是否仍在用

### 重建 sandbox capture harness（tmux＋真 claude＋--plugin-dir）
- **Id**: B72
- **Status**: done
- **Since**: 2026-11-24
- **Origin**: self
- **Problem**: 舊 harness（capture14/15.py）隨 scratchpad 清除消失。重建版 lane scratch 的 capture.sh（tmux -L＋claude --plugin-dir AP checkout＋沙箱 CODEFORGE_DATA_DIR/AUTOPILOT_LIVE_DIR/CLAUDE_CONFIG_DIR＋trap kill-server）卡在 first-run onboarding：信任對話送 Enter 會選成 No（claude 退出）、預種 theme 鍵名不對、時間線顯示新沙箱 config 下 claude 完全不渲染（timeline/ 90 秒全空）。
- **Impact**: 操作員選版後的 UX 評審（兩家 ≥8）需要真終端實拍，沒有 harness 就做不了。
- **Trigger**: ready；下一次需要實拍前完成即可
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: PM 01M85DPSCR 取消後的重開卡流程
- **Pointer**: lane scratch 的 capture.sh、timeline/ 快照、cfg-template/；線索：信任對話 Enter=選 No、theme 預種鍵名待查、claude.err 在各 mktemp PROJ
- **Context**: autopilot renderer（ansi-to-html-grid.js）已可把 .ans 轉 HTML 並內建閘；harness 只負責產生 .ans

### mod 輸入框 @@ 補全席位名稱、p#<project> 選專案負責人
- **Id**: B73
- **Status**: done
- **Since**: 2026-11-26
- **Origin**: autopilot 01M81Q2P（v7.6 brief 第 (2) 行）
- **Problem**: 操作員在 mod 輸入框打 @@ 時，不會跳出席位名稱補全；打 p#<project> 也不會帶出該專案的負責人。v7.6 brief 已寫進這項需求，但到 autopilot develop 13af20c04 都還沒有實作（`git grep '@@' mods/` 只有 viewer 的 diff hunk）。同一份 brief 的第 (1) 行 askpm 已經在 develop。
- **Impact**: 操作員要問特定席位或專案負責人時，只能手打完整位址，容易打錯送錯人。
- **Trigger**: ready；目前里程碑（pane 實際使用驗收）結束後排入
- **Trigger-Type**: ready
- **Effort**: M
- **Source**: autopilot 01M81Q2P；PM 裁定 01M81MFTV、01M81M4RYT
- **Pointer**: fleet 的 `:<project>` project-owner registry（不另建清單，BL-0404）；程式碼放 autopilot mods/live，合併前由 autopilot 審
- **Context**: 輸入時 a/b/c、s 都當文字的規則不變
- **Done-Check**: 在 mod 輸入框打 `@@co`，補全清單出現 codeforge 席位；打 `p#codeforge` 帶出負責人位址
- **Artifact**: run
- **Needs**: none
- **ms**: v7.6-followup
- **Used-by**: user
- **Queued-By**: cookys/team-console/codeforge--claude 01M81Q2P35B0QBTS5QMWQ45RG1

### （已併 AP develop 27e9e5d67，11-24）追溯與 band 併後的 Minor（autopilot 審併 7f7b5b95b、65e67bdfb 提出）
- **Id**: B74
- **Status**: done（併 AP develop 27e9e5d67；真終端幾何由測試鎖住，實拍隨下次 pin 後驗收）
- **Since**: 2026-11-23
- **Origin**: autopilot 審併單 01M848TE5GS4PS3AMY5C2TJ62A 與 01M8408BYV4NWMG7CPVK8X92FN
- **Problem**: (1) pm／decide feed 讀取失敗時資料清成 null，標題卻顯示 last ok 年紀，沒保留上次成功值（v74/feeds.ts 約 98–102、131–135）；(2) model.ts 的 qc_reason、readQcReason 無人寫入或呼叫，qc 另有 QcView.at 與 detail.qc_at 兩條來源只有 updated_at 時不一致；(3) pane.tsx 約 322 行有狀態列時無條件丟 body 最後一列；pages/fleet.ts 讀 errors.pm 但寫入端 key 是 errors.now；(4) band 的提醒與待決計數同為黃色、▸ 兼作提醒與清單游標與收合語彙（codex r6 兩條 Minor）。
- **Impact**: 邊角顯示與命名不一致，不擋使用；(1) 會讓失敗時的「年紀」誤導。
- **Trigger**: ready；pin 換到 7f7b5b95b 並完成真 pane 實拍後即可做
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: autopilot 審查；doc/design/ux-gate/band-layout/codex-r6.md
- **Pointer**: doc/specs/codeforge-usage.md
- **Context**: 範圍 autopilot mods/live；走 AP 分支交 autopilot 審併

### 機器閘 source-overlap 可能因 L0 含 session id 而丟掉所有候選
- **Id**: B75
- **Status**: done
- **Since**: 2026-11-26
- **Origin**: self（T2 交件時的未驗項）
- **Problem**: T2 機器閘的 `source-overlap` 規則拿整個候選 JSON（含 `evidence.session_id`、`time_start`、`time_end`）去和來源 L0 訊號文字比對 ≥20 字元共同子串。如果 session-digest 的訊號文字裡本身帶 session id 或 ISO 時間戳，每一筆候選都會被這條規則丟掉，T3 的候選區永遠是空的。假資料測試沒有這種 L0，所以沒看出來。
- **Impact**: 01M83DFC1Q 上線後真實 L0 進來時，可能 0 筆候選，PM 要的 10 筆樣本拿不到，T4 判斷卡住（Major）。
- **Trigger**: ready；查 session-digest 寫進 L0 的 content 格式，若含 session id／時間戳，改成只拿五個列舉欄位比對（evidence 欄位不比），補一條「來源含同一 session id 仍保留」的測試
- **Trigger-Type**: ready
- **Effort**: S
- **Pointer**: `src/lessons/gate.rs`（source-overlap）；`src/lessons/candidates.rs`（collect 傳 source）；計畫 doc/plans/2026-11-23-knowledge-pipeline.md 第 10.2 節 T2
- **Done-Check**: `cargo test lessons` 有新測試：source 含候選的 session_id 與 time_start 時候選保留；source 含候選 repo＋tool 拼成的 ≥20 字片段時仍丟棄
- **Artifact**: test
- **Needs**: none
- **Used-by**: e2e

### 被拒且無快取時帳號列消失，auth_state 看不到撤銷
- **Id**: B76
- **Status**: done
- **Since**: 2026-11-26
- **Origin**: self（01M8BCMT 交件時的已知限制）
- **Problem**: grok／kimi 的 live 探測被拒（Denied：expired 或 revoked），又沒有 MAX_AGE 內的快取時，snapshots 回空，summary 沒有那個帳號的列，`auth_state` 也就不會出現。`--harness/--alias` 重探同樣回「找不到」rc=1。
- **Impact**: fleet quota.changed 計畫（22bc5dd4）的 auth_changed 偵測不到「撤銷超過 6 小時」的帳號，只看到列消失；alias 打錯與帳號失效分不出來。
- **Trigger**: ready
- **Pointer**: `src/usage/grok.rs`、`src/usage/kimi.rs` 的 snapshots fallback；`src/cli/usage.rs` collect_and_summarize 的 probe 找不到分支；fleet 01M8BCMT 交件附註 2
- **Done-Check**: `cargo test usage` 新測試：Denied 且無快取時產出 five_hour/seven_day 皆 null、auth_state 為 expired 或 revoked 的列；summary validate 通過；`--harness grok --alias <該 alias>` rc=0
- **Artifact**: test
- **Needs**: none
- **Used-by**: e2e

### v7.4 框淺色主題：拿鍵盤後的提示列與 ▾ 對比不到 4.5
- **Id**: B77
- **Status**: done
- **Since**: 2026-11-27
- **Origin**: self
- **Problem**: v7.4 框（AUTOPILOT_LIVE_V5=0）在淺色主題下兩處對比不到 4.5：拿鍵盤（ctrl+x Tab）後的提示列用 claude 色，對白底 2.73；清單的 ▾ 用 subtle，2.38。v5 右 pane 已修到全列 ≥4.5（AP a9d642e51），v7.4 框沒跟上。
- **Impact**: 不到 200 欄的視窗（v5 不啟用）一律走 v7.4 框；淺色終端的操作員看不清提示列（按鍵說明）和收合符號。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Pointer**: AP `mods/live/pane.tsx` 提示列與 ▾ 的色角色；量測腳本 scratchpad v5shot/panecontrast.py 的做法（逐列 fg/bg WCAG）；01M8CDY11V 交件串

### 沙箱截圖＋256 色對比量測工具鏈固化進 scripts/pane-gate/
- **Id**: B78
- **Status**: done
- **Since**: 2026-11-28
- **Origin**: pm-01m8gy1b6t6
- **Problem**: pane/statusline 畫面驗收用的截圖與 256 色對比量測腳本（capture.py、contrast256.py、theme env 探測、TERM=xterm-256color）只存在 session scratchpad，本 session 期間已重寫第 3 次（handoff 更新 28/46/58）。工具每次重寫行為可能漂移（量化誤差、捲動 offset 處理），量測基準不可重現。
- **Impact**: 每輪畫面交件多花 30–60 分鐘重寫；同一畫面兩輪量出的對比值不可比，可能誤判 contrast 過/未過 4.5 門檻。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: PM 01M8GY1B6T6（lane 不空轉）；Mechanize-repeats 鐵律（同一程序第二次手跑即須腳本化）
- **Pointer**: 舊 session（be512828-fb6d-4dc0-a527-288c49cc831a）scratchpad 的 accept-s1/（capture.py、contrast256.py），位置在 ~/.tmp/claude-1001/〈專案目錄名〉/〈sid〉/scratchpad/；scripts/pane-gate/README.md
- **Context**: 工具只在沙箱跑（tmux capture-pane），不碰 live；tmux 量化在 256 色域，對比報告須註明色域限制
- **Done-Check**: scripts/pane-gate/toolchain.test.sh 綠（env 探測、對比基準 16.67/21.00、196/231 色板、CJK 超寬回報 4 controls）且接進 check-all；防止下次驗收時工具不存在或量測基準漂移。

### console v5 環境鍵 rollout 預檢腳本（dry-run 盤點）
- **Id**: B79
- **Status**: done
- **Since**: 2026-11-28
- **Origin**: pm-01m8gy1b6t6
- **Problem**: console v5 換版（live pin）各主機的預檢——盤點各帳號 settings.json 的環境鍵現況、記舊 sha16、寫回滾指令——目前每次換版窗內手工做，容易漏一台帳號或漏記一個回滾點。
- **Impact**: 換版漏記回滾點時，出事只能靠記憶還原；漏盤一台帳號就出現帳號間版本分歧（同一畫面不同行為），事後對帳耗時。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: PM 01M8GY1B6T6（lane 不空轉）；v5 canary 待操作員卡 d-d2a0cfb0
- **Pointer**: doc/specs/codeforge-mod-ui.md；memory verify-on-operator-config（AUTOPILOT_LIVE_V75 先例）
- **Context**: dry-run only，不碰 live；輸出含每帳號 settings.json 路徑、現行環境鍵值、binary sha16、回滾指令
- **Done-Check**: scripts/v5-rollout-preflight.sh 對 team 帳號 dry-run 印出盤點表（settings.json 環境鍵現況＋binary sha16），執行前後不改任何檔案；防止換版窗內漏記盤點。

### 用固化後的 capture.py 端到端實拍一次，產出對比報告取代 scratchpad 流程
- **Id**: B80
- **Status**: done
- **Since**: 2026-11-28
- **Problem**: 工具固化後（B78）還沒用 repo 內版本跑過一次完整端到端實拍；Done 的定義要落到一次真實執行，不能停在測試綠。
- **Impact**: 沒用 repo 版跑過就交下一輪畫面驗收，等於把交件押在未驗證的流程上。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B78 拆分（PM 01M8H02W4 要求拆細）
- **Pointer**: scripts/pane-gate/capture.py、contrast256.py；v74-keys harness
- **Context**: 沙箱跑，KEEP=1 可留 tmux server 排查；不碰 live
- **Done-Check**: 用 scripts/pane-gate/capture.py 於沙箱對 autopilot tip 實拍 209x49、120x40、80x24 三尺寸，out-dir 含 .ans 截圖與 contrast256 報告，報告基準與 toolchain.test.sh fixture 一致；防止固化後的工具第一次真用就卡住。

### v5 rollout 預檢腳本：產生回滾指令與盤點輸出格式測試
- **Id**: B81
- **Status**: done
- **Since**: 2026-11-28
- **Problem**: B79 的盤點輸出還要能產生可直接執行的回滾指令，並有輸出格式測試；只有盤點表的話，換版窗內仍要人肉轉譯。
- **Impact**: 人肉轉譯回滾指令，換版出錯時回滾可能打錯目標。
- **Trigger**: ready（接在 B79 輸出格式定了之後做，格式先冻结即可開工）
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B79 拆分（PM 01M8H02W4 要求拆細）
- **Pointer**: scripts/v5-rollout-preflight.sh（B79 產出）
- **Context**: dry-run only；測試用 fixture 帳號目錄，不讀 live
- **Done-Check**: scripts/v5-rollout-preflight.test.sh 綠：盤點表欄位齊、回滾指令行可直接餵 bash -n、dry-run 執行前後 mtime 不變；防止回滾指令靠人轉譯出錯。

### cjk-width.py 尺寸表與實拍尺寸不符，超寬偵測對多數尺寸失效
- **Id**: B82
- **Status**: done
- **Origin**: lane-b80
- **Trigger-Type**: ready
- **Effort**: S

### capture.py 的 SZ 參數是死參數：初始尺寸宣稱可調、實際硬編 209x49
- **Id**: B83
- **Status**: done
- **Origin**: lane-b80
- **Trigger-Type**: ready
- **Effort**: S

### capture.py 收尾自動產生 contrast+cjk 彙總報告
- **Id**: B84
- **Status**: done
- **Origin**: lane-b84
- **Trigger-Type**: ready
- **Effort**: S

### 清主 clone 未追蹤殘留（舊 handoff + tri 輪散落截圖）
- **Id**: B85
- **Status**: done
- **Origin**: lane-b85
- **Trigger-Type**: ready
- **Effort**: XS

### 新 pane-gate 工具鏈端到端基準輪（SZ＋自動 report 整合驗證）
- **Id**: B86
- **Status**: done
- **Origin**: lane-b86
- **Trigger-Type**: ready
- **Effort**: XS

### report.txt 加摘要頭（張數／超寬列數／低於 3.0 色集合）
- **Id**: B87
- **Status**: done
- **Origin**: lane-b87
- **Trigger-Type**: ready
- **Effort**: XS

### usage-summary: 哨兵 resets_at(2100-01-01) 不得輸出（contract 變更）
- **Id**: B88
- **Status**: done
- **Origin**: lane-b88
- **Trigger-Type**: ready
- **Effort**: S

### quota 讀側對哨兵 resets_at 一律當 unknown（B88 配對，不畫 2100 倒數）
- **Id**: B89
- **Status**: done
- **Origin**: lane
- **Trigger-Type**: ready
- **Effort**: S

### 剩餘 set_var 測試改注入或統一 guard（B46 續）
- **Id**: B90
- **Status**: done
- **Origin**: lane
- **Trigger-Type**: ready
- **Effort**: S

### backlog-view 拒絕掛多個 trigger tag 的紀錄（B46 靜默遮蔽防護）
- **Id**: B91
- **Status**: done
- **Origin**: lane
- **Trigger-Type**: ready
- **Effort**: S

### statusline 測試讀真實 cwd/branch，長分支名下紅（B46 殘留環境敏感）
- **Id**: B92
- **Status**: done
- **Origin**: lane
- **Trigger-Type**: ready
- **Effort**: S

### backlog-restore.py 複本漂移防護（與 hippo 上游比對，無上游則跳過）
- **Id**: B93
- **Status**: done
- **Origin**: lane
- **Trigger-Type**: ready
- **Effort**: S

### summary.json 帳號列加 org_id 前 8 碼（hangar 配額歸屬證明；usage push 照舊不帶）
- **Id**: B94
- **Status**: done
- **Origin**: pm
- **Trigger-Type**: ready
- **Effort**: S

### codeforge-usage.md org_id 合併規則過時（no-org 寫入者已不得覆寫已知 org 的檔）
- **Id**: B95
- **Status**: done
- **Origin**: lane
- **Trigger-Type**: ready
- **Effort**: XS

### quota 合併被拒時無訊號：pin／unknown 讀取靜默丟數字，操作員查不到為何配額不顯示
- **Id**: B96
- **Status**: done
- **Origin**: manual
- **Trigger-Type**: ready
- **Effort**: S

### quota 合併拒絕提示未走 locales（B96 遺留慣例債）
- **Id**: B97
- **Status**: done
- **Origin**: manual
- **Trigger-Type**: ready
- **Effort**: S

### locales↔strings.ts quota 字詞鏡像要機械守衛（對應表+allow-list+區界標記）
- **Id**: B98
- **Status**: done
- **Origin**: manual
- **Trigger-Type**: ready
- **Effort**: S

### 同機兩份 summary.json 讀數分歧要合一（XDG_RUNTIME_DIR fallback 分歧）
- **Id**: B100
- **Status**: done
- **Origin**: peer
- **Report**: 01M8HJH1AQYGWVKF2YKNAKSGWQ
- **Reply**: 2026-11-29 01M8HPCKBD5D53AFZ57PN1T5WK
- **Trigger-Type**: ready
- **Effort**: S

### side.ts 哨兵顯示的 golden 測試（B99 殘留小債）
- **Id**: B101
- **Status**: done
- **Origin**: self
- **Trigger-Type**: ready
- **Effort**: XS

### 換版交付腳本化：rollout-bundle.sh 一鍵出標籤套件＋sha16＋驗證指令＋blob ref
- **Id**: B102
- **Status**: done
- **Origin**: self
- **Problem**: 換版交付（package.sh 產出 → ELF 尾加標籤 → 重打包 → sha16/驗證指令 → fleet upload → 交付訊息）已兩次手動跑（B100 一次、80b2a93 一次，後者還踩了 blob ref 64 碼 hex 被 fleet 哨兵擋、要折成 16 碼×4 行）。標籤若與包內容不同步會誤導讀回。
- **Impact**: 每次換版多花手動步驟與踩坑風險；readback 驗證字串可能與實際安裝物件不同源。
- **Trigger**: 下一次換版需求之前就要有（Mechanize repeats：第二次手動即觸發）
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: 2026-11-28 80b2a93 換版交付（PM 單 01M8J3FE0ECCGT8KNJGCNJT6HE）
- **Pointer**: scripts/package.sh、scripts/install-release.sh、hangar bin/codeforge-rollout.sh
- **Context**: 腳本要內建 ref 折行輸出（16 碼×4 行）與標籤 grep 驗證指令；audit line 記 sha；不改 package.sh 本體的 reproducibility 語意（標籤在 package 之後附加）

### 窄 pane 寵物分頁屬性列被截斷（G36 ⑤ 拆出）
- **Id**: B103
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: 窄 pane 下寵物分頁的屬性列被截斷（G36 第 1 階段四席審查後續、自 B39 第⑤項拆出；forge-stats 側）。
- **Impact**: 窄視窗寵物頁屬性名稱或數值被切，誤讀；不擋使用。
- **Trigger**: 下次動寵物分頁或 forge-stats 摘要列時處理（畫面改動須先過 UX 閘門）
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: G36 四席審查 g2（SHIP-AS-IS，f6baef59）→ B39（01M8J1YN5FKEE3TFJHZWK1SF2T 單上拆分留言）
- **Pointer**: plugins/forge-stats（寵物分頁渲染）
- **Context**: 先在 <=80 欄重現截斷位置再修；draw 變動過 doc/specs/forge-stats-ux-gate.md

### side.ts 哨兵顯示的 golden 測試（B99 殘留債）
- **Id**: B104
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: B99 把配額哨兵（>= 4102444800 一律當 unknown）在 Rust 與 pane 兩側讀點收斂，但 pane 側顯示路徑沒有 golden 測試釘住「哨兵值不顯示百分比、一律 unknown」；下次改顯示可能靜默回退。
- **Impact**: 配額顯示誤讀的回歸偵測缺口；不擋使用。
- **Trigger**: 下次動 forge-stats 用量顯示時處理
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B99（單 01M8HJ1KXVDJAKQBCMQKGCXG36）收尾留言登记的殘留債
- **Pointer**: plugins/forge-stats/tests（照 quota.test.tsx 先例）；語意見 doc/specs/codeforge-usage.md
- **Context**: 驗收＝新測在 HEAD 綠、把 unknown 處理拿掉後紅（反向探針）；只動 tests/（必要時 side.ts 僅讀點）

### rollout-bundle.sh 的 verify 指令按目標主機選 PATH（cargo 與 local/bin）
- **Id**: B105
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: scripts/rollout-bundle.sh 產出的驗證指令寫死 ${CARGO_HOME:-$HOME/.cargo}/bin/codeforge；部分主機的 codeforge 裝在 ~/.local/bin，交付時要手改指令。
- **Impact**: 每次換版交付多一步手改，容易貼錯路徑。
- **Trigger**: 下次用 rollout-bundle.sh 交付時處理
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B102（k39）審查備註，本輪登記
- **Pointer**: scripts/rollout-bundle.sh（verify 行組版）；各主機安裝路徑清單在 hangar inventory
- **Context**: 驗收＝rollout-bundle.test.sh 新增控制項綠（指定自訂目錄時 verify 行用該目錄）；既有 8 控制項不動；只動 scripts/rollout-bundle.sh(.test.sh)

### 哨兵防線移除前的全機 sha 讀回檢查腳本化（8 天防線退場條件）
- **Id**: B106
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: 配額哨兵兼容防線（reader 端把 resets_at >= 4102444800 當 unknown）設了 8 天退場條件：各台都升級到會寫正值的 build 後才拿掉。目前要人工逐台讀回 sha 才能判斷，容易漏台。
- **Impact**: 防線拿不掉會一直拖著；誤拿掉則舊版主機寫的哨兵值會被當真數顯示。
- **Trigger**: ready（預先寫好腳本，各台升級讀回時直接跑）
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B99（單 01M8HJ1KXVDJAKQBCMQKGCXG36）收尾與 handoff 外待列
- **Pointer**: scripts/rollout-bundle.sh 的 verify 行模式；主機清單向 hangar 要（read-only）；防線本體在 plugins/forge-stats/hooks/model.ts 與 src/quota 兩側
- **Context**: 驗收＝新腳本對給定主機清單輸出每台 codeforge sha 與是否 >= 修復版，全部達標時印「可移除」；測試用本地 fake host 清單跑通（不碰各主機）

### 全機哨兵退場讀回：向 hangar 取 host×部署 sha 清單跑 sentinel-removal-check
- **Id**: B107
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: 8 天哨兵防線的退場條件是「各台都升級到含 B88 修復（d84bcb9）的 build」；各台部署 pin 的 git sha 只有 hangar 知道，尚未做正式讀回，防線拿不掉。
- **Impact**: 防線拖著＝Rust 與 TS 兩側 reader 各背一條永遠的相容分支；誤拿掉＝舊版主機寫的哨兵值會被當真數顯示。
- **Trigger**: ready（B106 檢查腳本已在 develop）
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B106 交件與 B99 收尾
- **Pointer**: scripts/sentinel-removal-check.sh；向 hangar 要 `host<TAB>git_sha` 清單（read-only，請求 01M8JST5EV55Q29FZ4H3RWTM0Q）
- **Context**: 驗收＝腳本實跑一次，輸出與判定貼回本單；全綠時記下最早移除日（today+8d）作為退場排程日；有 FAIL／unknown 的台列清單交 hangar 排升級

### usage spec 補「哨兵退場條件」小節（threshold、檢查腳本、兩側防線範圍、8 天起算）
- **Id**: B108
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: 哨兵語意（resets_at >= 4102444800 ⇒ unknown）與 8 天退場條件目前散在 fleet 單、sentinel-removal-check.sh 註解與記憶檔；doc/specs/codeforge-usage.md 是 usage 契約的單一來源，退場條款卻未入檔。
- **Impact**: 之後執行退場的席照 spec 辦事會漏掉範圍（兩側 reader 防線與發射端語意的差別、threshold 是哪個 commit、8 天從何起算）。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B106 交件收尾
- **Pointer**: doc/specs/codeforge-usage.md；scripts/sentinel-removal-check.sh；threshold=d84bcb9
- **Context**: 驗收＝spec 增「哨兵退場條件」小節：threshold commit、檢查腳本用法與 exit 語意、兩側防線本體位置（plugins/forge-stats/hooks/model.ts 與 src/quota 讀側）、8 天起算＝全機讀回全綠之日

### Rust 讀側 real_resets_at 補哨兵直測（>=SENTINEL 折 None 無回歸測試）
- **Id**: B109
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: 哨兵退場的發射端修復（B88/d84bcb9）之後，Rust 讀側 `real_resets_at`（src/usage/quota.rs:117，`(resets_at < RESET_SENTINEL_S).then_some(..)`）是把 >=4102444800 折成 None 的單一真相源，卻無直接單元測試；quota.rs 的 test mod 只測 merge／identity，沒餵 sentinel 值斷言回 None。TS 側已有 sentinel-display.test.tsx／side.test.ts 覆蓋，Rust 側是對稱缺口。
- **Impact**: 之後重构 quota.rs 或改 threshold 常數時，誤動這層折疊不會被測到，舊版主機寫的哨兵值會被當真數顯示（重置時間顯示 2100 年）。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: XS
- **Source**: B107 讀回順帶發現的對稱缺口（TS 有、Rust 無）
- **Pointer**: src/usage/quota.rs:117（real_resets_at）；RESET_SENTINEL_S＝4_102_444_800；比對 plugins/forge-stats/tests/sentinel-display.test.tsx 的断言形態
- **Context**: 驗收＝quota.rs test mod 加兩條：resets_at==RESET_SENTINEL_S 與 > 常數時 real_resets_at 回 None、正常值回 Some；反向探針拿掉 .then_some 折疊（改回 Some(resets_at)）測試必紅；cargo test quota 綠、check-all rc=0。

### 第二輪全機哨兵讀回（ops 清單到位後跑 sentinel-removal-check）
- **Id**: B110
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: B107 第一輪讀回只有 2/9 台有 git sha 證據；hangar ops 二輪讀回（單 01M8JTYH97A6KGZGHXHK1G7C1N，Oplog 0c5676d6＋0c01dc56）交件後已跑完第二輪，見 Result。
- **Impact**: 判定已成立，8 天退場時鐘已起算（本單 close，退場執行另單 2026-12-07 後開）。
- **Trigger**: event（hangar ops 單交件）
- **Trigger-Type**: event
- **Effort**: XS
- **Source**: B107 交件
- **Pointer**: scripts/sentinel-removal-check.sh；ops 單 01M8JTYH97A6KGZGHXHK1G7C1N；判定清單存本機 tmp/fd-work/b110/inv2.tsv（非 repo）
- **Context**: 驗收＝收到清單後重跑腳本、判定貼 ops 單；HEAD 不含 d84bcb9 但有建置證據的台逐台寫依據再判；全綠當日在單上記「最早移除日＝當日＋8d」。
- **Result**: （2026-11-29）: 部署 pin＝80b2a935（hangar 換版回報 dispatch 01M8J44XPN0「codeforge 80b2a935 換版…做完了」；d84bcb9 ⊆ 80b2a935 ANCESTRY OK）。13 帳號同一 binary（sha16 247d04629db80109，mtime 11-28 22:19:38Z–22:21Z；其中兩台為 hangar 本機補讀＋本席自讀）。sentinel-removal-check --expect 13 → 13/13 OK、exit 0。全綠日 2026-11-29，最早移除日 **2026-12-07**。各台 checkout HEAD（3b9eba503／本機 c3330d8）為舊 checkout，僅 evidence 不作 pin（HEAD≠部署契約）。退場執行＝拿掉兩側 reader 防線＋golden 退場，另單 12-07 後開。

### 讀回清單列契約入 spec（欄位、unknown 來源、HEAD≠部署的證據列）
- **Id**: B111
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: 哨兵退場讀回的清單格式（host TAB git_sha、unknown 如何標、HEAD 與實際部署版本不一致時附什麼證據）目前只活在 fleet 單與本席手上的 inv.tsv；B107 ops 單要求每列附 HEAD＋執行檔 sha16/mtime 兩個值，判讀依據無檔可循，下一次讀回（第二輪、8 天後退場輪）格式會漂移。
- **Impact**: hangar ops 或之後接手的席交錯格式→判讀靠猜，誤判「全綠」＝提前拆防線（舊機哨兵值被當真數顯示）。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: XS
- **Source**: B107 第一輪讀回流程
- **Pointer**: doc/specs/codeforge-usage.md（哨兵退場條件小節）；scripts/sentinel-removal-check.sh 頭部契約；單 01M8JT6M5CPWYV36T90DXEZ995
- **Context**: 驗收＝退場小節增「讀回清單列契約」：欄位（host、git_sha 或 unknown、可選 HEAD≠部署時的建置證據列）、unknown 的合法來源（binary-only 或無記錄）、全綠日＝起算日；腳本頭部註解與 spec 互指；doc-drift rc=0。

### 哨兵防線退場執行（兩側 reader＋goldens，2026-12-07 起）
- **Id**: B112
- **Status**: open
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: 配額哨兵 8 天相容防線（Rust 讀側折疊 unknown ＋ pane/side.ts 顯示防線＋對應 goldens）按 B110 判定最早可於 2026-12-07 移除；不撤＝兩側各背一條不會再觸發的死分支與測試。
- **Impact**: reader 契約長期多一條永不觸發的分支，goldens 背舊語意。
- **Trigger**: event（停放，見下方「停放」）
- **Trigger-Type**: event
- **Effort**: S
- **Source**: B110 Result（全綠日 2026-11-29，最早移除日 2026-12-07）
- **Pointer**: scripts/sentinel-removal-check.sh；doc/specs/codeforge-usage.md「退場條件」；B110 紀錄
- **Context**: 驗收＝兩側防線與對應 golden 一併移除、check-all 綠、退場 commit 引用本單；移除前重跑檢查確認無新 unknown／FAIL；任一讀回轉紅當日不算，顺延。
- **停放（PM 裁定 2026-12-07，單 01M972G61MR8M6KSMX9FN5XD0D）**: 選 A，兩側哨兵防線留著。12-07 hangar 盤點 17 台跑 sentinel-removal-check：4 台 OK（皆 f2e53f4），13 台 FAIL（cookys 帳號 8 台 not-ancestor，3b9eba503 只是 11-29 clone HEAD、非部署紀錄；5 台 unknown：4 台無部署紀錄、1 台只有 binary sha16 無 git sha，主機名見 hangar 盤點單 01M972GARJ5AK1JNMYCMEKTB03）。**重跑條件**：cookys 帳號的機隊有了自更新路徑，或那 5 台 unknown 補上部署紀錄；任一成立就重跑。清單檔列格式須為 `<host> <git_sha>`（不含行尾註解）。
- **併案（PM 裁定 01M913AK5W）**: B123 方案 C 評估：PM 2026-12-07 指示現在就評估，不等本列重跑。

### 讀回證據列逐台 mtime 釘齊（hangar 全碼 TSV 到位後）
- **Id**: B113
- **Status**: done
- **Since**: 2026-11-29
- **Origin**: self
- **Problem**: B110 第二輪判定用的證據列 mtime 目前記的是批次範圍（11-28 22:19:38Z–22:21Z），hangar ops 全碼 TSV（blob ref 前 16 碼 c9191d8fefce72f0，全碼待補）有逐台確切值；證據列不逐台釘齊，日後查「該台何時換到 80b2a935 建置」只能靠範圍推。
- **Impact**: 退場前若有任何一台讀回轉紅，無法精確比對換版時刻；契約證據列完整性欠一格。
- **Trigger**: ready（hangar 補全碼 blob ref 後即可做；拿到就能跑，不用等 12-07）
- **Trigger-Type**: ready
- **Effort**: XS
- **Source**: B110 Result／hangar 讀回單 01M8JTYH97A6KGZGHXHK1G7C1N
- **Pointer**: 本機 tmp/fd-work/b110/inv2.tsv（證據列格式見 doc/specs/codeforge-usage.md「讀回清單列契約」）；blob fetch 後用 sha256 核對
- **Context**: 驗收＝13 列 mtime 全部換成逐台 ISO8601 確切值、在 ops 單回帖貼對照一行；binary sha16 欄不動（判定欄僅在證據列）。

### pane 淺色主題對比實測（CC theme=light）與既有灰階 3 筆對比門檻
- **Id**: B114
- **Status**: done
- **Origin**: self
- **Trigger-Type**: ready
- **Effort**: S

### 對比金樣重採腳本入 scripts（拍片配方別留在 session 沙箱）
- **Id**: B115
- **Status**: done
- **Origin**: self
- **Problem**: 真 CC 雙主題金樣的拍片配方（沙箱 HOME＋stubbin＋tmux 步驟）只存在於拍當次的 session 暫存目錄；金樣過時後無人能重現重拍，等於一次性。
- **Impact**: statusline／palette 一改金樣就失效，下次要從頭摸索，交件準則（真主題實拍）名存實亡。
- **Trigger**: 隨時可開工（配方剛摸熟，趁熱搬進 repo）
- **Trigger-Type**: ready
- **Effort**: M
- **Source**: B114 收尾自記
- **Pointer**: scripts/contrast-fixtures 與 scripts/contrast-check.js
- **Context**: 驗收＝scripts/ 一支可重入腳本（深淺兩份沙箱 HOME、合成 fixture、拍完跑 check-contrast 全綠）、跑兩次產物一致、不碰真 ~/.claude；亂改 palette 後重採的金樣必須被閘門判紅。

### pane 按鍵提示改選淺色對比合格的 ThemeKey，撤掉 cc-remember-light 豁免
- **Id**: B116
- **Status**: done
- **Origin**: self
- **Problem**: 淺色模式待決頁的單字 hotkey（[s]/[b] 等）對比不及格，只能靠對比閘的豁免條目 cc-remember-light 放行。實測定案：該字元由 CC Button 元件自繪（#8787ff，3.03:1），色值與著色權都屬 CC 主題。
- **Impact**: 豁免清單越長越沒人看；操作員可能看不清可選鍵。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B114 雙主題閘落地時的殘留；本票原前提（換 ThemeKey 可撤豁免）已證偽（見 Context）
- **Pointer**: scripts/contrast-exemptions.json（豁免條目）、doc/specs/codeforge-mod-ui.md §3（Button 能力邊界）
- **Context**: 機制定案（真 CC light 209x49 金樣，@autopilot develop dd8129585）：hotkey 字元固定 38;5;105，mod 的 seg color 只到得到 label 文字（label 已實測隨 action 變藍）；Button API 無 hotkey 著色參數；原候選鍵 inert 不存在（已證，細節見 fleet 單 01M8M0W890JZPG29QQD4EKFSS1 對應討論單 01M8M0Z5GFMGE9N6YY5KS3J5SA）；remember 本身淺色實測 8.59 及格。故本票收斂改為二擇一（待 PM 裁定）：A. 保留豁免、歸因改正為 CC chrome（同 cc-bottom-row-dark 類）後結案；B. 併入 keyhint 重構新列一併處理。

### 公開歷史髒 commit 債：475eed8 帶家目錄路徑進 origin（PM 裁定暫不改寫歷史）
- **Id**: B117
- **Status**: open
- **Origin**: self
- **Problem**: commit 475eed8（docs(knowledge)，已推公開 origin）把帶家目錄路徑（該機帳號名）的知識檔內容帶進了公開歷史。PM 裁定（fleet 01M8M1KBP2HNBXAD7FVNQ7BTBM，2026-11-29）：現在不改寫歷史、不開卡（帳號名稱非憑證）；810c302 已把檔內寫法改成 ~ 並防再犯，hippo 有同類先例（等下次大版本匯出或公開發布再一併開卡）。本列是這筆債的正式登記。
- **Impact**: 公開歷史含機隊帳號名與路徑樣式。非憑證、低敏感，但公開可見，且同類洩漏（工作區閘掃不到 commit 內容）會一再發生，直到 pre-push 內容閘落地。
- **Trigger**: parked
- **Trigger-Type**: parked
- **Effort**: S
- **Source**: PM 裁定 01M8M1KBP2（2026-11-29）；引入 sha 475eed8、修正 sha 810c302
- **Pointer**: .claude/knowledge/（該檔現況為 ~ 寫法）；pre-push 內容閘見 feat/push-content-guard
- **Context**: 處置（歷史重寫 or 接受並記錄）到時開卡由操作員裁定，本列只登記債；帳號名稱本身不改為寫進任何新檔。

### 對比金樣 dark 主題 #767676 文字列 13 處 FAIL（重採後回歸，非舊金樣行為）
- **Id**: B118
- **Status**: done
- **Origin**: self
- **Problem**: 金樣重採腳本首跑（feat/golden-reshoot scripts/contrast-golden.sh，2026-11-29）在 dark 主題抓到 13 個 FAIL run：row3 提示行與 row40 右側 strip（來源／QC／ϟ／tok/s chip）的次要文字 #767676 on #1e1e1e = 3.67:1，低於正文門檻 4.5。**根因＝金樣是對 live pin 5b27f499a 擷取，而該 pin 不含 B114 修正；非 develop 的代碼缺陷。**（本欄先前一度誤登記為「256 模式單一灰數學上無法雙主題 ≥4.5、需 mod 讀作用中主題」——那結論是讀了過時的 live-pin checkout 得出的，作廢。）
- **Impact**: 若 live 跑舊 pin，操作員深色模式 strip／提示行次要文字仍 3.67 未達 AA。但**程式碼修正已在 develop**：B114（7ef333854）把 pane 淡灰改送 inactive theme key，由 CC 依作用中主題量化——dark 246 #949494=5.50、light 241 #626262=6.10，雙主題都過（mods/live/color256.test.ts:44-47 明測；舊固定灰 #767676 已刪）。靜態稽核（develop tip）：strip chips 走 PALETTE.idle、無固定灰繞過 drawSeg，ui-lint L8 全域禁止 PALETTE 外色彩字面值。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: B115 金樣重採腳本首跑（chair 席暫存 ~/.tmp/b115-golden-run1）；根因與修正確認經 autopilot（mod owner）核實（comment 01M8MC6255 ↔ 回覆 01M8MCJGA）
- **Pointer**: 代碼修正＝autopilot develop 7ef333854（B114）；本 repo 剩餘動作＝scripts/contrast-fixtures/decide-dark.ansi（現行金樣**不含** strip／提示行 run，故對比閘之前漏抓才綠）
- **Context**: 兩件收尾（都不是改代碼，代碼已由 B114 修好）：(1) **金樣補蓋**——請 autopilot 在 develop tip 重採雙主題金樣後把 .ansi 給我，折進 scripts/contrast-fixtures 讓對比閘真的蓋住 strip／提示行 row（否則同類回歸仍會無聲溜過）。done-when：新金樣含這些 row 且對比閘雙主題綠。(2) **live pin bump**——live pin 5b27f499a 尚無 B114；下次換版（PM-gated rollout，hangar 執行）pin 到含 7ef333854 的 develop tip，操作員 live 即修好。此為換版事項、非本欄代碼範圍，已由本 lane 知會 PM。

### grok-cli 與 trinity (Grok Bot) 的用量來源
- **Id**: B119
- **Status**: done
- **Origin**: peer
- **Problem**: capacity 的 pool-view 有兩池 source=no_source：grok-cli（alias 2）與 trinity (Grok Bot) 的用量與燒率為未知，hourly-check 旗標 patrol:grok-cli(alias 2)|undeclared_no_source。PM 11-30 裁定 B：capacity 已把 registry 兩列標 excluded 靜音（不當 0 也不當 100），等本 repo 補上用量來源後改回 collecting。
- **Impact**: 機隊配額盤點（pool-view、rebalance 判斷）看不到這兩個池。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: M
- **Source**: capacity fleet 訊息 01M8M7X2814RMXY6WZ7Y7D5HM1（2026-11-30，引 PM 裁定 B）；背景列：develop 99af473（grokbot row）、e144c3c（trinity pct import＋本機 15 分 timer）
- **Pointer**: capacity 的 docs/pool-registry.json（excluded 列與 note）；本 repo scripts/trinity-import/（既有 trinity pct 匯入路徑）、usage export 餵料鏈（capacity 消費本 repo 輸出之處）
- **Context**: capacity 已表明不改資料來源、不碰 grok 帳號憑證。trinity 那列多半是把既有匯入結果露進 capacity 的消費鏈即可；grok-cli (alias 2) 要先查明用量可從哪個可得介面讀取（CLI 自帶統計或其他本機可得來源），介面確認先和 capacity 對好再動工。驗收＝capacity 兩列回到 collecting、hourly-check 不再 undeclared。

### 待決頁按鍵提示改為「空白鍵:送出・j/k:選卡片・其餘鍵:選答案」，連同選答機制一起重構
- **Id**: B120
- **Status**: done
- **Origin**: pm
- **Problem**: 操作員裁定（經 PM 轉呈，訊息 01M8M8EVGR91VYNPHJD307AZNJ，2026-11-30）：待決頁按鍵提示文字改為「空白鍵:送出・j/k:選卡片・其余鍵:選答案」，並建議連同選答機制一起改；操作員傾向直接重構，不做過渡性小修。PM 11-30 收斂裁定再加門檻：開工前先交一頁設計，自繪 keyhint 在淺色和深色兩個主題的對比都要 ≥4.5，用腳本量出來。
- **Impact**: 現行按鍵提示文字與操作員要的使用方式不符；且 hotkey 字元著色屬 CC Button 自繪、mod 改不動（B116 實測定案）。對比閘的豁免 cc-button-hotkey-light 已註明到期條件＝本列落地（PM 裁定 01M8M95K1FTH7A1WHB0CDYYMFR），落地後豁免要移除。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: L
- **Source**: 操作員裁定經 PM 轉呈（fleet 訊息 01M8M8EVGR91VYNPHJD307AZNJ）；PM 收斂裁定 01M8M95K1FTH7A1WHB0CDYYMFR 指定本列排 READY 最前（view 行序為 id canonical，無法物理前置——派工優先序由本 lane 執行：先 dispatch 本列）
- **Pointer**: 實作在 autopilot repo mods/live（decide/pane）；對比量測沿用 scripts/contrast-check.js 同尺度（文字 ≥4.5）；規格與驗收在本 repo
- **Context**: 兩段式：先交一頁設計（自繪 keyhint：文字＋零尺寸 Button 收鍵，雙主題對比腳本實測 ≥4.5）過 PM，再動工。待決頁形式連動：雙欄 209x49 gap 修正已按操作員 11-30 新裁定轉 autopilot（subtask 掛 01M8KBE30，不另開單）。畫面改動以 ux-v7／v7.4 為底，先讀 doc/design/pane-design-language.md 操作員固定準則 R1–R7；交件逐頁與設計稿並排（PM 01M7WKQJ）。develop 現況已有 prompt.help 與操作員手改的 pane 按鍵提示（PM 訊息同前）。相關：B116（hotkey 著色機制結論、豁免去留案，已以改正豁免結案）。

### band 快取：決定寫入後 30 秒內舊快取讓剛處理的候選短暫再冒出
- **Id**: B121
- **Status**: done
- **Problem**: band fleet 快取（fleet 單 01M8RDFZQ，已併 autopilot develop 557513ce1）決定寫入（approve/reject）走 bandRawRunner 旁路拿新資料，但一般輪詢（knowledge-review 列表、open-decision show）走 30s 快取——另一席或同席在 30 秒內的寫入不在快取裡，剛處理的候選會短暫再冒出來，最長 30 秒自癒。AP 機制審查（fleet 單 01M8RS283J）的後續小項一，明確不擋換版。
- **Impact**: 決定後 30 秒內待決頁可能重複顯示剛處理完的候選，操作員可能重複開同一張卡；資料無損。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: AP 機制審查回報（fleet 訊息 01M8RS3X20N3KCFFFXA3QD4NG7）
- **Pointer**: mods/live/fleetcache.ts（快取寫回點）；決定寫入的旁路在 register.ts bandRawRunner
- **Context**: 修法二選一：決定寫入成功後把新列表寫回快取；或對 knowledge-review 列表、open-decision show 兩個 argv 用較短 TTL。

### band 快取：/tmp 後備目錄未驗屬主，他人預建目錄可餵假快取
- **Id**: B122
- **Status**: done
- **Problem**: band fleet 快取的 XDG_RUNTIME_DIR 後備路徑 /tmp/autopilot-band-fleet-<uid>：mkdir -p -m 700 對已存在的目錄不會改權限或確認屬主，他人預先建立的目錄會被接受，能餵假快取給 band 顯示。AP 機制審查（fleet 單 01M8RS283J）的後續小項二，明確不擋換版。
- **Impact**: 只影響 band 顯示、且只在沒有 XDG_RUNTIME_DIR 的主機；目前機隊主機都有 XDG，實際暴露面趨近零。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: AP 機制審查回報（fleet 訊息 01M8RS3X20N3KCFFFXA3QD4NG7）
- **Pointer**: mods/live/fleetcache.ts（後備目錄建立處）
- **Context**: 修法二選一：mkdir 後加屬主檢查（uid 對上才用）；或移除 /tmp 後備（無 XDG 就直跑不快取）。

### ctl ship cron 走 rule-based passthrough(無 claude/agy/codex),L2 digest 品質較 LLM 版低
- **Id**: B123
- **Status**: dropped
- **Impact**: ctl 上 09:00 的 ship cron（mnemos 12-02 通知 01M8TE5EAZK0KR9BQ9M99F9D01）因主機無 claude/agy/codex，digest 走 rule-based passthrough——L2 daily ledger 品質低於 LLM 版，影響腦的 daily ledger 可讀性。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: mnemos--claude 12-02 通知（01M8TE5EAZK0KR9BQ9M99F9D01）；B13 驗收時發現
- **Pointer**: scripts/e2e-mnemos-chain.sh（passthrough shim 段）；ctl 主機 ~/.config/mnemos.env
- **Context**: 二選一：(1) ctl 裝輕量 LLM 引擎（agy 或 ANTHROPIC_API_KEY 直連 Haiku，key 屬操作員卡）；(2) 腦側 digest 改在有的主機代跑再回填。先跟 PM 對齊要不要升級 digest 品質再動工。
- **備註（PM 裁定 01M913AK5W，2026-12-05）**: 選 A，暫不升級、本列關閉，ledger 照常送達。L2 digest 品質低，C（改在有引擎的主機代跑回填）待 2026-12-07 B112 開工時一起評估：先看 digest 品質是否真的有人在讀。

### statusline 個人帳號登入（oauthAccount 無 organizationUuid）歸名失敗，整席無 quota 檔
- **Id**: B124
- **Status**: open
- **Trigger-Type**: ready
- **Effort**: S

### v7.4 單列 band 沒有 forge 頁入口（每 agent tok/s 看不到）
- **Id**: B125
- **Status**: superseded
- **Trigger-Type**: ready
- **Effort**: S
