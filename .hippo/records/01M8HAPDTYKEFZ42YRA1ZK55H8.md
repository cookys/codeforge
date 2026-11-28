---
id: 01M8HAPDTYKEFZ42YRA1ZK55H8
kind: issue
created: 2026-11-28T14:59:35.902Z
---
cli::statusline 的 `one_yellow_per_row_counts_this_sessions_own_bars`（以及同檔案經 `render_line` 的測試）沒有注入 cwd/branch：StatusInput.cwd 未設時 fallback `current_dir_short()`（真實 CWD），branch 直接 `git_branch()`。在 worktree 路徑深、分支名長的 checkout（例：`.claude/worktrees/backlog-view-guard` + `fix/backlog-view-multi-trigger`）實測 width 100 下 `⏶ b` 段被擠掉，測試紅；換短分支名就綠＝測試結果取決於在哪个 checkout 跑。

發現於 B91 的 check-all（develop cd4acf2 既有紅，非 B91 引入；本輪 B90 worktree 名稱短剛好逃過）。

修法（B46 手法）：StatusInput 加 `branch: Option<String>` 欄位，render 端 `data.branch.as_deref().or_else(git_branch)`；受影響測試顯式注入短 cwd/branch。生产路径不变（stdin 沒帶就照舊讀環境）。

驗收：在深 worktree 路徑+長分支名下該測試綠；check-all 綠。
