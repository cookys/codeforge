#!/usr/bin/env bash
# bl13-disposition.test.sh — BL13 回修守門（Fleet-Task: 01MB2BEERKBZYM0PSJEYPEWJTA）。
#
# 檢查 docs/bl13-disposition.md 是否記錄了 terra FIX-THEN-SHIP 的兩點必修處置：
#   1. BL-0310 dcard-v3：原 frozen 證據保留不改、以新列（新 prereg 列 id）重跑、
#      既有 PASS 不作為新 prereg 的證據。
#   2. backlog 刪項：BL-0576 與 BL-0592 保留（retained），待修正證據。
# 以及待驗證項（qs-v3 等）一律標「待實跑核對 / UNVERIFIED」，且不得把
# dcard-v3 既有 PASS 宣稱為新 prereg 的證據。
#
# 只讀 repo 內的檔案：不跑 cargo、不碰 live、不改任何檔、不依賴 HOME 或網路。
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/.." && pwd)
doc_rel="docs/bl13-disposition.md"
doc="$repo/$doc_rel"

bad=0

if [ ! -f "$doc" ]; then
  printf 'FAIL: 缺檔案 %s — BL13 處置記錄不存在，兩點必修無從查起。\n' "$doc_rel" >&2
  exit 1
fi

# need <pattern> <description> [fixed|ere] — 關鍵語句 absence → 印出缺了什麼並標紅。
need() {
  local pattern="$1" desc="$2" mode="${3:-fixed}" ok=0
  if [ "$mode" = ere ]; then
    if grep -qE -- "$pattern" "$doc"; then ok=1; fi
  else
    if grep -qF -- "$pattern" "$doc"; then ok=1; fi
  fi
  if [ "$ok" -eq 0 ]; then
    printf 'FAIL: 缺少關鍵語句（%s）：「%s」\n' "$desc" "$pattern" >&2
    bad=1
  fi
}

# forbid <pattern> <description> [fixed|ere] — 禁止說法的 presence → 標紅。
forbid() {
  local pattern="$1" desc="$2" mode="${3:-fixed}"
  if [ "$mode" = ere ]; then
    if grep -qE -- "$pattern" "$doc"; then
      printf 'FAIL: 出現禁止說法（%s）：「%s」\n' "$desc" "$pattern" >&2
      bad=1
    fi
  else
    if grep -qF -- "$pattern" "$doc"; then
      printf 'FAIL: 出現禁止說法（%s）：「%s」\n' "$desc" "$pattern" >&2
      bad=1
    fi
  fi
}

# ── 必修 1：BL-0310 dcard-v3 ────────────────────────────────────────────────
need "原 frozen 證據保留" "必修1：原 frozen 證據保留不改"
need "dcard-v4" "必修1：新 prereg 列 id（新列重跑）"
need "新列重跑" "必修1：以新列重跑"
need "不作為新 prereg" "必修1：既有 PASS 不作為新 prereg 的證據"

# ── 必修 2：backlog 刪項 ────────────────────────────────────────────────────
need "BL-0576" "必修2：BL-0576  retained"
need "BL-0592" "必修2：BL-0592 保留"
need 'BL-0576.*保留' "必修2：BL-0576 列為 retained" ere
need 'BL-0592.*保留' "必修2：BL-0592 列為 retained" ere
need "retained" "必修2：retained 狀態字樣"

# ── 待實跑核對項（不得宣稱已驗證）────────────────────────────────────────────
need "qs-v3" "待驗證：BL-0310 qs-v3 prereg"
need "BL-0261" "待驗證：BL-0261 gate 文件描述"
need "BL-0396" "待驗證：BL-0396 sandbox guard 競態"
need "待實跑核對" "待驗證：狀態標記「待實跑核對」"
need "UNVERIFIED" "待驗證：狀態標記 UNVERIFIED"
# 每個待驗證項都必須在自己那一列標「待實跑核對」，不能只 elsewhere 標一次。
need 'qs-v3.*待實跑核對' "待驗證：qs-v3 當列標待實跑核對" ere
need 'BL-0261.*待實跑核對' "待驗證：BL-0261 當列標待實跑核對" ere
need 'BL-0396.*待實跑核對' "待驗證：BL-0396 當列標待實跑核對" ere

# ── 邊界：本處置不合併、不換版 ──────────────────────────────────────────────
need "不合併" "邊界：本處置不合併"
need "不換版" "邊界：本處置不換版"

# ── 禁止說法：把既有 PASS 宣稱為新 prereg 證據，或把待驗證項寫成已驗證 ──────
forbid "dcard-v3 PASS 證明新 prereg" "禁止：既有 PASS 宣稱為新 prereg 證據"
forbid "既有 PASS 證明新 prereg" "禁止：既有 PASS 宣稱為新 prereg 證據"
forbid "以既有 PASS 作為新 prereg 證據" "禁止：既有 PASS 宣稱為新 prereg 證據"
forbid "既有 PASS 即為新 prereg 證據" "禁止：既有 PASS 宣稱為新 prereg 證據"
forbid "qs-v3 已驗證" "禁止：待驗證項寫成已驗證"
forbid "BL-0396 已驗證" "禁止：待驗證項寫成已驗證"
forbid "BL-0261 已驗證" "禁止：待驗證項寫成已驗證"

if [ "$bad" -ne 0 ]; then
  printf 'bl13-disposition.test.sh: 上面列出的問題尚未處理。\n' >&2
  exit 1
fi

printf 'bl13-disposition.test.sh: ok\n'