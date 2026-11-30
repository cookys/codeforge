# Plan — B115 金樣重採腳本補齊（in-session, M）

> Fleet-Task: 01M8NZET5QQEBDRR2BAZHCXKSH ｜ backlog: hippo 01M8M0RC5B1JXQZRRD0XABA340
> base_ref: 58e6a64（develop）｜ 分支 chore/b115-golden-reshoot ＋ worktree .claude/worktrees/b115-golden

## 0. Context / thesis

`scripts/contrast-golden.sh` 已在 develop（沙箱 HOME、tmux 209x49、拍完跑 contrast-check.js）。B115 要把它補成可重入的閘門級腳本：公開 repo 的金樣絕不帶操作員真實卡面、主題 seed 落對檔、產物可驗證一致、反探針證明閘門真的會擋。

## 1. Problem

B120 實拍輪發現四個缺口（詳見 §6）：hub feed 卡面污染公開 fixture、主題 seed 錯檔（.claude.json legacy 後備，啟動遷移賽跑會輸）、無產物一致性驗證、無反向探針證明對比閘會紅。

## 2. OKR / KRs

- KR1: 公開 fixture（contrast-fixtures/*.ansi）只含合成卡——卡面一律 PATH-first `fleet` shim（scripts/golden-shim/）回傳種子卡，零操作員資料。
- KR2: 主題 seed 落 `$HOME/.claude/settings.json` top-level `"theme"`（B120 實證 .claude.json 是 legacy 後備，啟動遷移賽跑會輸）。
- KR3: `--determinism` 模式：同參數兩跑，掩蓋浮動列（標題秒針、tok/s、配額數字）後逐位元組一致；浮動列白名單寫死在腳本內，比對後仍要過對比閘。
- KR4: `scripts/contrast-golden.test.sh` 進 check-all：反探針經 golden-gate.sh（低對比注入必非零＋高對比對照必零）、靜態斷言（沙箱 HOME／LIVE＋DATA export／shim／theme seed／--determinism）、種子卡標記「金樣合成卡」斷言。

## 2.5 Global Constraints

- 全程沙箱 HOME，不碰真 `~/.claude`；手動跑真 statusline 需沙箱 `AUTOPILOT_LIVE_DIR`＋`CODEFORGE_DATA_DIR`。
- 公開 repo：新 fixture／shim 內容零操作員資料（操作員真實待決卡絕不進 fixture）。
- 不動 contrast-check.js 本體與豁免檔；不動已 commit 的 decide-*.ansi 金樣（重拍屬後續交件輪）。
- check-all 只掛廉價 test；真重拍（~6 分鐘級）留人工／交件輪，腳本頭部寫明用法。

## 2.6 Change-policy decisions

- 無 compatibility impact（新測試檔＋既有腳本增強，無 CLI／schema／介面變更）；無依賴新增（tmux＋node 既有）。

## 3. File-structure map

- `scripts/contrast-golden.sh` — 改寫：shim 目錄掛 PATH、settings.json 主題 seed、`--determinism` 模式＋浮動列掩蓋（U1）
- `scripts/golden-gate.sh` — 新增（U1）：對比閘唯一呼叫點（拍片結尾與 test 段 2 共用）
- `scripts/golden-shim/fleet` — 新增（U1）：父程序先解析真 fleet 絕對路徑（GOLDEN_REAL_FLEET）再前置 shim；引數中找 `decision`+`list`（忽略前後旗標）一律回種子卡；其餘 `exec "$GOLDEN_REAL_FLEET" "$@"`（絕對路徑，免經 PATH 递归）
- `scripts/golden-shim/cards-seed.json` — 新增：合成卡種子（問題欄帶「金樣合成卡」標記）（U1)
- `scripts/contrast-golden.test.sh` — 新增：參數驗收＋反探針＋靜態斷言＋種子卡標記（U2）
- `scripts/check-all.sh` — 一行：掛 contrast-golden.test.sh 進測試清單（U2）

## 3.5 (§4) Phases

<!-- phases:v1 -->
| # | Phase | 內容 | 閘 |
|---|-------|------|----|
| 1 | U2-first 測試先行 | 乾淨 58e6a64 只放 contrast-golden.test.sh | 整支非零：段 1 缺項紅＋段 2 因 golden-gate.sh 不存在致對照案例錯（誠實紅） |
| 2 | U1 腳本改寫 | contrast-golden.sh（shim 前置、settings.json seed、沙箱 LIVE/DATA export、--determinism、結尾改走 golden-gate.sh）＋golden-gate.sh＋golden-shim/ | 同一批斷言轉綠；test 內禁 tmux、禁呼叫 contrast-golden.sh |
| 3 | 收尾掛閘 | check-all 只掛 contrast-golden.test.sh 一行；--determinism 用法寫進腳本頭部（人工／交件輪） | `--determinism` 人工實跑一次一致 |

## 5. Test / validation

- `timeout 900 bash scripts/contrast-golden.test.sh` 綠（廉價、進 check-all）
- `timeout 2400 bash scripts/contrast-golden.sh --determinism` 實跑一次一致＝done-when 第 3 條；test 段 2 反探針真跑＝第 4 條
- done-when 第 1 條見上條 KR1 evidence 範圍。反轉＝在 58e6a64 只覆上 U2 測試檔：段 1＋段 2 皆紅（§6），U1 後皆綠；廉價測試不得啟動 tmux 或呼叫 contrast-golden.sh（R8）
- KR1 evidence（本輪範圍）：golden-shim 對 `decision list` 回傳手寫種子卡＋test (d) 標記斷言＋種子與 shim 為合成內容。已 commit 的 decide-*.ansi 本輪位元組不動；清除舊污染屬後續重拍輪，不以後碟舊 fixture 已乾淨為 done-when。

## 6. Risks + inversion

- 反轉測試：在 58e6a64 只覆上 U2 測試檔執行，兩段皆紅、U1 後皆綠：
  - 段 1 靜態斷言：缺 shim／缺 settings.json 頂層 theme seed／缺沙箱 HOME／缺 tmux 啟動前在沙箱下建立並 export 的 `AUTOPILOT_LIVE_DIR`＋`CODEFORGE_DATA_DIR`（不得指向真目錄）／缺 `--determinism` → 必紅；U1 落地後轉綠。
  - 段 2 反探針（真執行、base 誠實紅）：新檔 `scripts/golden-gate.sh`（U1 產物）＝對比閘的唯一呼叫點（拍片結尾與測試共用，3 行級：exec node contrast-check.js --exemptions … "$@"）。測試段 2 用暫存 .ansi（不碰已 commit decide-*.ansi）注入低對比前景→呼叫 golden-gate.sh 斷言非零；高對比對照斷言零。base 上 golden-gate.sh 不存在→對照案例即錯→段 2 誠實紅（紅＝真執行失敗，禁以 grep 旗標存在與否代替執行）；U1 後轉綠。段 1 靜態斷言仍在，但不是 base 紅的唯一來源（凍結 rubric R9 要求兩段皆 base 紅）。
- 最大風險：tmux 捕捉的量化（CC 2.1.332 前景 51 倍數量化）可能讓兩跑位元組仍不一致——若 --determinism 兩跑仍 differ，先 diff 位元組找殘留浮動源（時鐘格、sparkline），不是放寬白名單。
## 7. Out of scope

- 已 commit 金樣的重拍與交件（後續交件輪）；contrast-check.js 閘門本體與豁免清單；B63／B119。

## 8. Open questions

無（公開金樣準則已由 B120 先例＋knowledge harness-patterns 定案）。

## Review log

- R0 author: codeforge--claude，2026-11-30，base 58e6a64。manifest: chair gpt-6-astra@codex low＋deep grok-4.7@grok high（config-explicit，兩家非 Claude）。
- g1: grok STOP→R1＋R9 折入（§5 證據範圍、§6 兩段斷言）。g2: 上限 CONDITIONAL→五條直裁，設計改 golden-gate.sh 共用呼叫點＋U2-first。
