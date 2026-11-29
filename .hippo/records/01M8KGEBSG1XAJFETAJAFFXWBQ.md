---
id: 01M8KGEBSG1XAJFETAJAFFXWBQ
kind: issue
created: 2026-11-29T11:18:31.984Z
---
Problem: 淺色主題的截圖交件一直用「換色近似」（拍片腳本只替換兩個預設色），不等於 CC theme=light 的真實色板。對比腳本在深色實拍上測出 3 筆既有灰階低於 4.5 正文門檻：pane dim 標頭 #767676（3.67）、CC statusline 灰、配額條 track 灰——皆非 01M8KBE3 引入的顏色。
Impact: 操作員用淺色模式時 dim 文字可能低於可讀對比，交件時沒有任何檢查擋得住。
Trigger: ready
Effort: S
Source: 01M8KBE3 交件的雙主題對比腳本讀回；PM 2026-11-29 同意另登記
Pointer: 對比腳本 ~/.tmp/ask-impl3/contrast-check.js；autopilot repo mods/live 色板
Context: 驗收＝在 CC theme=light 真終端啟動 pane、逐頁實拍，腳本對框內前背景配對全 ≥4.5（規則線走豁免清單）；未過者改色板或 theme key；腳本掛進 pane gate／check-all 清單。淺色必須 CC theme=light 實測，不接受換色近似充數。
