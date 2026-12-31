# 專案說明與指令全文

自根目錄 `CLAUDE.md` 原文搬來（2026-12-31，減少開機載入）。根檔只留每一輪都用得到的界線和對照表；細節以本檔為準。

## Project Overview

CodeForge 是 **CodePower 生態系裡的私人鍛造間**（personal smithy）— 給 Claude Code power-user 用的 Rust CLI 工具集。

**三支柱**：
- **Memory pipeline** — L0 raw signals → L1 compiled knowledge（透過 Anthropic Haiku），本機累積
- **MUD 引擎** — codebase 是世界地圖、技術債是怪物、pet 是玩家角色
- **Mnemos source role** — `codeforge ship` 把 L1 + git log digest 成 L2 daily ledger、POST 到 Mnemos（中央 brain）；**production critical path**。詳見 `src/mnemos/CLAUDE.md` 與 [`doc/specs/codeforge-ship.md`](../specs/codeforge-ship.md)。

**生態系定位**：
- **CodePower**（鬥技場）— 公開、聯邦、競技；Nation 團戰、scoring 排行、federated 賽事
- **CodeForge**（鍛造間）— 私人、寧靜、累積；知識淬煉、寵物養成、loot 鍛造、本機 codebase 探索

**「Power 提供能量，Forge 塑形」**。三種用法：(1) Solo Smith — 純單機跑 MUD；(2) Connected Smith — 連到一個 CodePower nation 帶 forged self 參戰；(3) Multi-Nation Pilgrim（Phase 5）— 透過 Nation P2P 同時連多個 nation。

## Tech Stack

- **Language**: Rust (2021 edition)
- **CLI**: clap 4 (derive)
- **Storage**: rusqlite (bundled SQLite), WAL mode
- **Terminal**: crossterm + termcolor
- **I18n**: rust-i18n v3 (compile-time), `locales/` YAML
- **LLM**: dream/ship via `claude -p` → `agy` → `codex exec` → Haiku API → rule-based (5-layer); AI commentary via Haiku API → rule-based (2-layer, no `claude -p`)
- **HTTP**: reqwest (async, TLS)
- **Async**: tokio (for daemon, Phase 2+)

## Development Commands

```bash
cargo build                    # debug build
cargo build --release          # release build → target/release/codeforge
cargo check                    # fast type-check (no binary)
cargo test                     # run tests
cargo clippy                   # lint
./scripts/lane-run.sh --scratch <dir> <mods-test|dispatch|result>  # lane runner; --help lists path overrides and fixed logs
# CODEFORGE_TARGET_ROOT=<dir> makes check-all build into <dir>/<12-hex of this clone's path> instead of ./target (small root disk)
./scripts/check-all.sh         # THE merge gate (no hosted CI since G38): fmt, clippy --all-targets, test (flake guard), cjk-safe, quota-strings-parity (en.yaml mirror ↔ strings.ts, table in scripts/quota-strings-map.txt), contrast gate (scripts/contrast-check.js: real-theme ANSI goldens in scripts/contrast-fixtures — 文字≥4.5, 非文字UI≥3.0, 規則線豁免, CC chrome 依 scripts/contrast-exemptions.json 的 id＋理由豁免; self-test reverse probe built in), doc-drift, cargo deny, shellcheck, forge-stats plugin tests, trinity-import test, checkout guard (main clone stays on develop), public push guard (pre-push refuses any ref but develop/main to the public origin; no override since PM 01M8TG7F5H, refusals audited in the git dir), release archive hermetic test (B43), MSRV release smoke
./scripts/package.sh <target>  # release tarball + .sha256 named as install.sh downloads them (dist/); --cross, --max-glibc; reproducible
./scripts/repro-check.sh <target> # build HEAD twice at two paths; archives must match; --other-cargo-home = 2nd build under a different offline CARGO_HOME (B64)
./scripts/install-release.sh [--dest <dir>] [--target <triple>] # install the reproducible package's binary (B64); prints sha16 + commit, identical on every host
./scripts/release-local.sh     # local release: linux x86_64/aarch64 via cross (glibc <= 2.35), install.sh verified from a local server, dist/RELEASE.txt; --publish = DRAFT only (operator publishes)
./scripts/test-flake-guard.sh  # cargo test; a failure is rerun once, a flake is recorded in target/flaky-tests.log (never hidden)

# Formatting — ALWAYS via the pinned wrapper, NEVER bare `cargo fmt`
./scripts/fmt.sh               # format in place (pinned rustfmt, self-installs)
./scripts/fmt.sh --check       # verify (exit 1 on drift; part of check-all)

# Install locally
cargo install --path .

# Run a command
cargo run -- learn "some note"
cargo run -- dream
cargo run -- statusline
cargo run -- pet
cargo run -- bootstrap --dry-run   # one-command per-machine setup (B14); see README
```

> **Formatting is pinned**: `scripts/fmt.sh` holds the one rustfmt version (rustfmt output drifts
> between toolchains); build/clippy/test stay on rolling stable. Details:
> `.claude/quality-gate-config.md` → Formatting.

## Where the detail lives

Domain detail is in subdirectory `CLAUDE.md` files. Claude Code loads one when a file in that
directory is touched; Codex and agy do not descend, so a dispatch brief must name the file
(each directory also has an `AGENTS.md` stub pointing to it).

| Working on | Read |
|---|---|
| anything under `src/` — source/data layout, key design decisions, LLM backend chain, CodePower test zone | `src/CLAUDE.md` |
| `src/cli/` — statusline, dream, memory recall, learn, install/hook wiring | `src/cli/CLAUDE.md` |
| `ship` / `mnemos-cli` (`src/mnemos/`, `src/cli/ship.rs`, `src/cli/mnemos_cli.rs`) — ship, cite, retry, opt-in gate | `src/mnemos/CLAUDE.md` |
| Phase Roadmap + Mnemos Integration Roadmap | `doc/CLAUDE.md` |

## Specs

| File | Content |
|------|---------|
| `doc/specs/codeforge-mud-engine.md` | Phase 2+ MUD engine — daemon, combat, TUI, §3 黏著度機制, §3.10 Nation Theme |
| `doc/specs/nation-p2p-design.md` | Phase 5 Nation P2P — credential schema, Organizer role, P2P integrity |
| `doc/specs/codeforge-ship.md` | Mnemos source role — L2 ledger producer + cite client (shipped v0.0.4) |
| `doc/specs/codeforge-mnemos-runtime.md` | **運維現況**（非設計）— 腦↔codeforge 目前怎麼跑：拓樸、WRITE/READ live vs 未接、hook chain、自檢指令、fleet 隧道。免每次翻 hook+code |
| `doc/specs/codeforge-agent-coupling.md` | **ADR** — codeforge↔coding-agent 耦合接縫（4 surface：transcript→signal / hook wiring / session 事件 / statusline）。決策 *A-with-seam*：先綁 CC、命名守住接縫、不過早抽象，留多-agent（B）路 |
| `doc/specs/codeforge-usage.md` | **用量（G36）** — 每帳號配額快照 + statusline 用量列、轉錄檔收集器（只存數字）、成本估算、`summary.json` 契約與 `usage push` |
| `doc/specs/codeforge-mod-ui.md` | **開發依據** — Claude Code mod UI 能力與限制（已覆核，CC 2.1.314）、owner 終端實測（mod `Image` 在 Windows 終端不可用 → 像素走 Raster 半格）、codeforge↔mod 分工（`pet.json` 契約） |
| `doc/specs/forge-stats-ux-gate.md` | **UX 閘門** — forge-stats 畫面改動上線前必過：carbon-high + astra 皆 ≥8/10 且無 Critical、最多 3 輪；評分項目（好用／fancy）、必交截圖 S1–S6 |
| `.claude/rpg-engine-spec.md` | Phase 1 architectural decisions (daemon model, write ownership) |
| `.claude/i18n-spec.md` | i18n two-layer design (compile-time UI + runtime content) |

> **Cross-project sync rule**: every CodeForge design decision (also ones made in CodePower sessions) lands in `doc/specs/*.md`, the single source of truth; conversations are not carried over.

## forge-stats mod

The **forge-stats mod** lives in `plugins/forge-stats/` and is a global plugin, installed from the repo's directory marketplace (`.claude-plugin/marketplace.json`; `claude plugin marketplace add <codeforge>` + `claude plugin install forge-stats@codeforge`), so every project's session loads it (PM G33). It reads `pet.json` and autopilot's `autopilot.fleet` state and never spawns codeforge. Test: `claude plugin test plugins/forge-stats`. Any change to what it draws passes the UX gate first (`doc/specs/forge-stats-ux-gate.md`). Specs: `doc/specs/codeforge-mod-ui.md`, `doc/specs/tui-guideline.md`.

## Knowledge Management

`.claude/knowledge/` — record non-obvious issues and solutions (path/config failure then fixed,
a compile error that took 2+ retries, a design that iterated); `autopilot:learn` has the flow.
