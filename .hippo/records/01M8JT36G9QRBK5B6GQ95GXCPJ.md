---
id: 01M8JT36G9QRBK5B6GQ95GXCPJ
kind: issue
created: 2026-11-29T04:47:57.449Z
---
- **Since**: 2026-11-29
- **Problem**: 8 天哨兵防線的退場條件是「各台都升級到含 B88 修復（d84bcb9）的 build」；各台部署 pin 的 git sha 只有 hangar 知道，尚未做正式讀回，防線拿不掉。
- **Impact**: 防線拖著＝Rust 與 TS 兩側 reader 各背一條永遠的相容分支；誤拿掉＝舊版主機寫的哨兵值會被當真數顯示。
- **Trigger**: ready（B106 檢查腳本已在 develop）
- **Effort**: S
- **Source**: B106 交件與 B99 收尾
- **Pointer**: scripts/sentinel-removal-check.sh；向 hangar 要 `host<TAB>git_sha` 清單（read-only，請求 01M8JST5EV55Q29FZ4H3RWTM0Q）
- **Context**: 驗收＝腳本實跑一次，輸出與判定貼回本單；全綠時記下最早移除日（today+8d）作為退場排程日；有 FAIL／unknown 的台列清單交 hangar 排升級
