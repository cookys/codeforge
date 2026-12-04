---
id: 01M8TE63FG37BXMDNXEGDNDW2Y
kind: issue
created: 2026-12-02T03:53:45.200Z
---
- **Impact**: ctl 上 09:00 的 ship cron（mnemos 12-02 通知 01M8TE5EAZK0KR9BQ9M99F9D01）因主機無 claude/agy/codex，digest 走 rule-based passthrough——L2 daily ledger 品質低於 LLM 版，影響腦的 daily ledger 可讀性。
- **Trigger**: ready
- **Trigger-Type**: ready
- **Effort**: S
- **Source**: mnemos--claude 12-02 通知（01M8TE5EAZK0KR9BQ9M99F9D01）；B13 驗收時發現
- **Pointer**: scripts/e2e-mnemos-chain.sh（passthrough shim 段）；ctl 主機 ~/.config/mnemos.env
- **Context**: 二選一：(1) ctl 裝輕量 LLM 引擎（agy 或 ANTHROPIC_API_KEY 直連 Haiku，key 屬操作員卡）；(2) 腦側 digest 改在有的主機代跑再回填。先跟 PM 對齊要不要升級 digest 品質再動工。
- **備註（PM 裁定 01M913AK5W，2026-12-05）**: 選 A，暫不升級、本列關閉，ledger 照常送達。L2 digest 品質低，C（改在有引擎的主機代跑回填）待 2026-12-07 B112 開工時一起評估：先看 digest 品質是否真的有人在讀。
