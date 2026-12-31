# Dev Flow — CodeForge Config

## Size Rules

- **S**: single file, no schema change, no new CLI command → direct commit to main
- **L**: 3+ files OR new CLI command OR schema migration OR new module → feature branch + plan
- **H**: binary panics or silently corrupts data in production → hotfix branch

## Risk Escalation (force L)

LLM API calls / SQLite schema / game state model / IPC protocol / Phase 2 daemon architecture

## Quality Gate

- **S**: `./scripts/fmt.sh --check` + `cargo check` (pass = green)
- **L**: `./scripts/fmt.sh --check` + `cargo check` + `cargo test` + `superpowers:requesting-code-review`
- **H**: `./scripts/fmt.sh --check` + `cargo check` + `cargo test` — Critical findings only

> Formatting goes through the pinned wrapper, NEVER bare `cargo fmt` — see
> `.claude/quality-gate-config.md` → Formatting. Fix drift with `./scripts/fmt.sh`.

## Build

```bash
cargo build --release
cargo install --path .    # install to ~/.cargo/bin/codeforge
./scripts/fmt.sh          # format (pinned rustfmt — never bare `cargo fmt`)
./scripts/fmt.sh --check  # verify formatting (merge gate, via check-all)
```

## Auto Push

- S commit to main → 自動 `git push`，不需問用戶
- Merge feature branch to main → 自動 `git push`

## Project Paths

- Projects: `doc/projects/`
- Plans: `doc/plans/`
- Archive: `doc/projects/_archive/`
- Backlog: `doc/BACKLOG.md`
- Index: `doc/projects/INDEX.md`
- Plans Index: `doc/plans/INDEX.md`
- Specs: `doc/specs/`

## Naming Conventions

- Plan files: `yyyy-mm-dd-title.md`
- Project dirs: `yyyy-mm-dd-title/`
- Branch: `feature/{title}`

## Session Start — CodeForge Extra Gates

### Orphan Project Detection (MANDATORY)

```bash
cat doc/projects/INDEX.md
```

For each Active project: check if all phases done → archive if so.

### Spec Awareness Gate

Before starting Phase 2+ work, confirm you have read:
- `doc/specs/codeforge-mud-engine.md` — daemon architecture
- `.claude/rpg-engine-spec.md` — write ownership model (daemon owns all writes)
- `.claude/i18n-spec.md` — i18n two-layer design

## Skill Routing

| Code Area | Required Skills |
|-----------|----------------|
| `src/cli/` | `superpowers:requesting-code-review` before merge |
| `src/memory/` | `superpowers:requesting-code-review` (data integrity) |
| `src/pet/state.rs` | `superpowers:requesting-code-review` (game loop overflow risks) |
| Any new Phase 2 daemon work | Read `doc/specs/codeforge-mud-engine.md` FIRST |
| Architecture decisions | `autopilot:think-tank` |
| Tech survey (e.g. crossterm vs ratatui) | `autopilot:survey` |

## Mandatory Task Checklist (ALL sizes)

**ENFORCEMENT RULE**: Task creation is NOT optional for L/H workflows. At L-3 project setup, ALL tasks below MUST be created via TaskCreate. Skipping task creation = skipping the review gate = process violation.

### S workflow
```
- [ ] Phase work
- [ ] Quality gate: cargo check
- [ ] Review loop: code review agent → fix findings
- [ ] Commit + push
```

### L workflow (create ALL these tasks at L-3 project setup — MANDATORY)
```
- [ ] Phase 1..N tasks (one per phase)
- [ ] Quality gate: cargo check + cargo clippy + cargo test  [blockedBy: all phase tasks]
- [ ] Review loop: invoke code-review skill (max 3 rounds)   [blockedBy: quality-gate]
- [ ] Fix review findings: CRITICAL + IMPORTANT              [blockedBy: review-loop]
- [ ] Review round 2: verify fixes pass                      [blockedBy: fix-findings]
- [ ] Doc-sync: if user-facing behavior changed → run `autopilot:doc-sync` (scoped, base=develop); OFFER the full sweep if 3+ modules / user-facing
- [ ] Merge to main                                          [blockedBy: review-round-2]
- [ ] Post-merge verify: git diff main~1..main
- [ ] Archive project + BACKLOG reconciliation
- [ ] Push
```

### H workflow
```
- [ ] Fix
- [ ] Quality gate: cargo check + cargo test
- [ ] Review loop: code-review Critical only    [blockedBy: quality-gate]
- [ ] Merge + push                              [blockedBy: review-loop]
```

### HARD RULES

1. **Review blocks merge**: Review loop task MUST be completed BEFORE Merge can start. Use `addBlockedBy`. No exceptions.
2. **Round 2 required**: After fixing findings, a verification round MUST run. Only then can merge proceed.
3. **Self-check before merge**: Before marking "Merge" as in_progress — "Is the Review loop task completed?" If NO → STOP.

## BACKLOG Hygiene

### Session End — BACKLOG Pickup
```bash
git log --oneline $(cat .claude/session-start-sha 2>/dev/null || echo "HEAD~10")..HEAD
```
Check if any BACKLOG items have their trigger condition met by these changes.

### BACKLOG Staleness (periodic)
If `Last audited:` in `doc/BACKLOG.md` is >14 days ago: flag to user for full audit.

## Doc-Code Drift — two layers (reliable gate + discovery)

Docs drift from code over time. Two complementary layers:

**Layer 1 — deterministic gate (reliable; the actual stopping condition):**
```bash
python3 scripts/check-doc-drift.py    # links · fences · version-sync · cli-surface · roadmap-consistency
```
Zero-variance — always catches its classes. Runs in `scripts/check-all.sh` (the merge gate) + before
doc-touching merges. **Green = those classes genuinely clean.** This is what makes
"are the docs in sync?" answerable reliably (a single LLM sweep cannot — see below).

**Layer 2 — LLM full sweep (discovery, NOT a gate): `autopilot:doc-sync`** — the
generic, portable drift-audit skill. Reads `.claude/doc-drift-config.md` (this repo's
6 domains) + `.claude/dispatch-config.md` (`## Doc Drift Audit` chain); runs **scoped**
(cheap, per-diff, the L-size default) or **full** (whole-repo, periodic / big-change).
Report-only. **Do NOT loop it to zero** — 7-round trajectory in `.claude/doc-audit-state.json`
proves non-convergence (non-deterministic finders + fixes-introduce-errors). Its job is
to find NEW drift classes; when a class is mechanizable, **demote it into Layer 1**
(`scripts/check-doc-drift.py`).

CodeForge ships the Claude-Code `Workflow` implementations as the fast path
(`dispatch-config.md` points the chain at them); `native` is the portable fallback:

| Workflow (CC fast-path) | Cost | Maps to doc-sync mode |
|----------|------|------|
| `.claude/workflows/doc-drift-scoped.js` | cheap (~1-3 agents) | **scoped** — pass `args` = base ref (e.g. `"main"`). Default at L-size doc-sync. |
| `.claude/workflows/doc-code-drift-audit.js` | EXPENSIVE (~2M tokens, ~56 agents) | **full** — 6-domain sweep. OFFER when an L-size change touches **user-facing behavior OR 3+ modules**; or periodically (staleness below). |

Invoke `autopilot:doc-sync` (preferred — picks the right implementation via dispatch
chain). The `Workflow` tool is off in this repo since 2026-12-31 (`.claude/settings.json`
`disableWorkflows`, saves ~8.6k tokens per session start), so the chain lands on `native`;
to use a workflow, drop `disableWorkflows` and the `Workflow` deny in a local copy first.
Workflow runs require workflow opt-in (see Workflow tool rules). Never run as a blocking
per-commit gate — doc-sync is an aid, not a quality gate.

**Fix policy (per-item triage on confirmed findings):**
- User-facing docs (README / CLAUDE.md / concepts / getting-started / .env.example / CHANGELOG) → always correct to current code reality.
- Specs (single source of truth): pure STALE (code is the desired state) → fix spec text. Genuine design-target-not-yet-built → KEEP the design, mark `⚠️ NOT YET IMPLEMENTED`, and open a BACKLOG item so code can catch up.

### Doc Audit Staleness (periodic)
Track the last full sweep in `.claude/doc-audit-state.json` (`last_full_audit`).
If >30 days ago (or missing): flag to user — offer to run `doc-code-drift-audit`.
After a full sweep, update `last_full_audit` to today.

## Proposals Hygiene

Check `doc/proposals/*.md`. For each proposal >60 days old and not referenced by any active plan/project → flag for review.

## Scope Creep Detection

After every commit, self-check:
```
Has the scope grown beyond original S-size?
  - 3+ commits already made
  - 3+ files in different modules changed
  - User asked for additional features beyond original goal

If yes → re-evaluate as L-size:
  - Create project dir + README + INDEX (retroactive)
  - Record prior commits as completed phases
  - Continue with L workflow tracking
```

## Phase 2 Readiness Checklist

Before starting Phase 2a (daemon):
- [ ] Read `doc/specs/codeforge-mud-engine.md` in full
- [ ] Read `.claude/rpg-engine-spec.md` (daemon write ownership)
- [ ] Confirm tokio is in Cargo.toml with `full` features
- [ ] Plan: create `doc/plans/yyyy-mm-dd-phase2a-daemon.md`
