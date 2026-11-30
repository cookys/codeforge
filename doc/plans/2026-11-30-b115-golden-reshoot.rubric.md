# Rubric — 2026-11-30-b115-golden-reshoot.md

> Source plan: doc/plans/2026-11-30-b115-golden-reshoot.md

R1: 公開 fixture（contrast-fixtures/*.ansi）只含合成卡——卡面一律 PATH-first `fleet` shim（scripts/golden-shim/）回傳種子卡，零操作員資料。
R2: 主題 seed 落 `$HOME/.claude/settings.json` top-level `"theme"`（B120 實證 .claude.json 是 legacy 後備，啟動遷移賽跑會輸）。
R3: `--determinism` 模式：同參數兩跑，掩蓋浮動列（標題秒針、tok/s、配額數字）後逐位元組一致；浮動列白名單寫死在腳本內，比對後仍要過對比閘。
R4: `scripts/contrast-golden.test.sh` 進 check-all：反探針（注入低對比前景色→contrast-check.js 必非零）、靜態斷言拍片一律 `HOME=<沙箱>`、種子卡標記「金樣合成卡」斷言。
R5: 全程沙箱 HOME，不碰真 `~/.claude`；手動跑真 statusline 需沙箱 `AUTOPILOT_LIVE_DIR`＋`CODEFORGE_DATA_DIR`。
R6: 公開 repo：新 fixture／shim 內容零操作員資料（操作員真實待決卡絕不進 fixture）。
R7: 不動 contrast-check.js 本體與豁免檔；不動已 commit 的 decide-*.ansi 金樣（重拍屬後續交件輪）。
R8: check-all 只掛廉價 test；真重拍（~6 分鐘級）留人工／交件輪，腳本頭部寫明用法。
R9: 反轉測試：base（58e6a64）套上 U2 測試檔跑 → 靜態斷言與反探針必紅（base 無 shim／無 --determinism）；不紅＝測試沒牙齒，重寫。
R10: 最大風險：tmux 捕捉的量化（CC 2.1.332 前景 51 倍數量化）可能讓兩跑位元組仍不一致——若 --determinism 兩跑仍 differ，先 diff 位元組找殘留浮動源（時鐘格、sparkline），不是放寬白名單。
R11: 次風險：shim 只攔 `decision list` 子命令；其他 fleet 子命令必須轉發真 fleet（否則 tmux 內 cc 起不來）。
