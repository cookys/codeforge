# BL13 處置記錄（disposition）

Fleet-Task: 01MB2BEERKBZYM0PSJEYPEWJTA
底版：recovery/bl13-dh2，tip a5934e247b76c1876b980a6697fb983e6c41c673
審查結論来源：result.md（VERDICT: FIX-THEN-SHIP）

本文件是**處置記錄**，不是驗證報告。它記錄 BL13 合併 diff 中被 terra 審查標為 FIX 的兩點必修如何處置，以及尚未實跑的項目狀態。本處置**不合併、不換版**：不動 recovery/bl13-dh2、不改既有檔、不碰守門檔（scripts/check-all.sh、.githooks/、任何 gate/hook 設定），也不做任何 release。

## 1. BL-0310 dcard-v3：原 frozen 證據保留，以新列重跑

問題：底版在已有 live 結果（evals/skill-onoff/results/dcard-v3.scored.json 已有 10 對結果）之後，修改了既有 prereg 並重標 frozen 日期與摘要。evals/skill-onoff/prereg/FROZEN.json 明文規定：首次 live cell 之後修改該列即失效。因此既有 dcard-v3 列的 frozen 證據已失效，不能用來支持修改後的 prereg。

處置：

- **原 frozen 證據保留**：不改既有 frozen 列，不抹除 dcard-v3 原有的 prereg 與 10 對 live 結果。原列原樣留在底版，作為「當時 froze 的是哪一份 prereg」的歷史證據。
- **以新列重跑**：修改後的 prereg 內容放到**新列**，新列 id 為 **dcard-v4**（新 prereg 列 id），重新走凍結→執行→標分。新列必須在自己凍結之後才有 live cell，順序由 FROZEN.json 的凍結時間與結果時間證明。
- **既有 PASS 不作為新 prereg 的證據**：dcard-v3 既有的 PASS 屬於舊 prereg，**不作為新 prereg 的證據**。dcard-v4 的結論只能由 dcard-v4 自己的 live cell 產生；在 dcard-v4 跑完之前，修改後的 prereg 沒有通過證據。

## 2. backlog 刪項：BL-0576 與 BL-0592 保留

問題：底版刪了 BL-0576、BL-0592，但整份合併 diff 沒有對應的 mods 測試腳本修正或 reviewer-cloud-fallback 測試變更。缺少修正證據的刪項等於把問題藏起來。

處置：兩項皆 **retained（保留）**，直到有修正證據為止。

- **BL-0576：保留（retained）** — 待修正證據。刪除前需要看到對應的 mods 測試腳本修正，或 reviewer-cloud-fallback 測試變更；目前沒有，故 retained。
- **BL-0592：保留（retained）** — 待修正證據。同上；目前沒有對應測試變更，故 retained。

這兩項回到 backlog 的 ready 列之前，需要先有可檢查的修正（測試腳本或測試變更），並由審查確認。

## 3. 待驗證項：待實跑核對 / UNVERIFIED

以下項目在本任務**尚未實跑**，一律標「待實跑核對 / UNVERIFIED」。本文件不宣稱其中任何一項已驗證，也不給它們 PASS。

| 項目 | 狀態 | 待實跑核對的內容 |
|---|---|---|
| BL-0261 gate 文件描述 | 待實跑核對 / UNVERIFIED | 移除讀取路徑的 record walk 說法並新增測試；尚未實跑以確認描述與實際行為一致 |
| BL-0310 qs-v3 prereg | 待實跑核對 / UNVERIFIED | 修改既有 prereg 並重標 frozen；需核對是否已有 live cell，再決定是否必須以新列重跑。既有測試只檢查 closure，不能證明凍結時間先於執行 |
| BL-0396 sandbox guard 競態 | 待實跑核對 / UNVERIFIED | 殺 process group 並前後檢查目錄身份；setsid 逃出的子程序或無 setsid fallback 仍可能跨檢查切換路徑，現有測試未證明所有競態被封閉 |
| tip verify reason 呼叫端相容 | 待實跑核對 / UNVERIFIED | 將缺理由改為拒絕；需核對既有呼叫端是否已提供理由，避免正常 dispatch 退化 |

qs-v3 與上表其餘各項同屬「待實跑核對 / UNVERIFIED」：在實跑之前，它們的狀態與 dcard-v3 的新列一樣，都還沒有通過證據。

## 4. 邊界

- 本處置**不合併**：不合併進 develop 或 main，不動 recovery/bl13-dh2。
- 本處置**不換版**：不做 release、不 pin live、不改 install 路徑。
- 本處置只加兩個新檔（docs/bl13-disposition.md、scripts/bl13-disposition.test.sh），不改既有檔，不碰守門檔。
- 未跑 cargo、未跑 scripts/check-all.sh；本任務的驗證只有 scripts/bl13-disposition.test.sh 與 bash -n。