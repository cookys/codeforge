use crate::db;
use crate::dream::egress::summarize_for_llm;
use crate::memory::fts::FtsIndex;
use crate::memory::{l0, l1};
/// Dream Compile：L0 signals → L1 Markdown（增量、批次 LLM 編譯與去重）
use anyhow::Result;
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::path::Path;

const DEFAULT_COMPILE_MAX_ITEMS: usize = 10;

pub struct CompileResult {
    pub signals_processed: usize,
    pub l1_created: usize,
    pub l1_updated: usize,
    /// mem0-style reconciliation (T2.2): signals whose fact already existed and
    /// were skipped rather than written — keeps the store free of stale dupes.
    pub l1_noop: usize,
    /// 併發鎖被另一個 dream 持有（`dream-compile.lock`）：本輪整段跳過，
    /// cursor 未動，signals 留給下一次 dream（B1 signal cursor 競態）。
    pub skipped_busy: bool,
}

/// mem0-style reconciliation decision (T2.2) for a freshly-compiled fact against
/// the related existing L1 entries surfaced by FTS. Biased toward `Add` — a wrong
/// `Noop`/`Delete` loses knowledge, so any ambiguity resolves to `Add`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Reconcile {
    /// Genuinely new (or merely complementary) — write a new file.
    Add,
    /// An equivalent fact already exists — write nothing.
    Noop,
    /// `candidate[i]` covers the same point; the new fact refines it — merge in place.
    Update(usize),
    /// The new fact obsoletes/contradicts `candidate[i]` — supersede it, then add.
    Delete(usize),
}

/// What `apply_decision` actually did to the store, for metric counting.
#[derive(Debug, PartialEq, Eq)]
enum Applied {
    Added,
    Updated,
    Noop,
}

type FakeLlm<'a> = &'a mut (dyn FnMut(&str, &str) -> Result<crate::llm::LlmOutput> + Send);

struct LlmHook<'a> {
    fake: Option<FakeLlm<'a>>,
}

impl LlmHook<'_> {
    fn call_if_fake(&mut self, prompt: &str, model: &str) -> Option<Result<crate::llm::LlmOutput>> {
        self.fake.as_mut().map(|f| f(prompt, model))
    }
}

fn compile_max_items() -> usize {
    std::env::var("CODEFORGE_COMPILE_MAX_ITEMS")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(DEFAULT_COMPILE_MAX_ITEMS)
}

/// dream compile 的併發鎖：`<project_dir>/dream-compile.lock`（flock LOCK_EX|LOCK_NB）。
///
/// 兩個 dream 同時跑（例：同專案兩個 session 同時 SessionEnd）若都從同一
/// cursor 讀起、各自編譯再各自推進，同一批 signal 會被編譯兩次 → 重複 L1。
/// 鎖住「讀 cursor → LLM 編譯 → 寫 L1 → 推進 cursor」整個區段；取不到鎖的
/// dream 安靜跳過 —— cursor 不動、signal 留給下一次 dream，at-least-once 不變。
/// 進程死時核心自動釋放 flock，不會留殭屍鎖。
pub fn try_compile_lock(project_dir: &Path) -> Result<Option<File>> {
    let path = project_dir.join("dream-compile.lock");
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&path)?;
    // SAFETY: own freshly-opened fd; LOCK_NB ⇒ non-blocking, EWOULDBLOCK = 已被持有。
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        return Ok(Some(file));
    }
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EWOULDBLOCK) {
        Ok(None)
    } else {
        Err(err.into())
    }
}

pub async fn run(ctx: &db::Context, conn: &Connection) -> Result<CompileResult> {
    let mut hook = LlmHook { fake: None };
    run_with(ctx, conn, compile_max_items(), &mut hook).await
}

async fn run_with(
    ctx: &db::Context,
    conn: &Connection,
    max_items: usize,
    hook: &mut LlmHook<'_>,
) -> Result<CompileResult> {
    let _compile_lock = match try_compile_lock(&ctx.project_dir)? {
        Some(lock) => lock,
        None => {
            return Ok(CompileResult {
                signals_processed: 0,
                l1_created: 0,
                l1_updated: 0,
                l1_noop: 0,
                skipped_busy: true,
            });
        }
    };
    let located = l0::read_uncompiled_located(ctx, conn)?;
    if located.is_empty() {
        return Ok(CompileResult {
            signals_processed: 0,
            l1_created: 0,
            l1_updated: 0,
            l1_noop: 0,
            skipped_busy: false,
        });
    }

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let mut absorbed_items: Vec<l0::Signal> = Vec::new();
    let mut llm_batch: Vec<l0::Signal> = Vec::new();
    let mut llm_sigs: Vec<String> = Vec::new();
    let mut batch_sigs: HashSet<String> = HashSet::new();
    let mut blocked_files: HashSet<String> = HashSet::new();
    let mut cursor_advances: HashMap<String, i64> = HashMap::new();
    let mut skipped_dupes = 0usize;
    let mut deferred = 0usize;

    for loc in located {
        // 一旦某個檔案出現超額未處理的 signal，該檔其餘 signals 全數延後，
        // 避免 single-offset cursor 跳過中間未編譯的條目。
        if blocked_files.contains(&loc.source_file) {
            deferred += 1;
            continue;
        }
        if origin_for(&loc.signal.source) == "absorbed" {
            absorbed_items.push(loc.signal);
            cursor_advances.insert(loc.source_file, loc.end_offset);
            continue;
        }
        let sig = signal_signature(&loc.signal);
        if batch_sigs.contains(&sig) || is_signature_compiled_on_date(conn, &sig, &today)? {
            skipped_dupes += 1;
            cursor_advances.insert(loc.source_file, loc.end_offset);
            continue;
        }
        if llm_batch.len() >= max_items {
            deferred += 1;
            blocked_files.insert(loc.source_file);
            continue;
        }
        batch_sigs.insert(sig.clone());
        llm_sigs.push(sig);
        llm_batch.push(loc.signal);
        cursor_advances.insert(loc.source_file, loc.end_offset);
    }

    let model = crate::llm::compile_model();
    let mut compiled_entries: Vec<CompiledItem> = Vec::new();

    for signal in &absorbed_items {
        let summary = summarize_for_llm(signal);
        match compile_rule_based(signal, &summary) {
            Ok(Some(entry)) => compiled_entries.push(CompiledItem {
                entry,
                local_only: true,
            }),
            Ok(None) => {}
            Err(e) => eprintln!(
                "  警告：compile absorbed signal {} 失敗：{}",
                signal.id.chars().take(8).collect::<String>(),
                e
            ),
        }
    }

    let mut compile_engine: Option<&'static str> = None;
    let mut compile_usage: Option<crate::llm::TokenUsage> = None;
    if !llm_batch.is_empty() {
        let (batch_results, engine, usage) = compile_batch(&llm_batch, &model, hook).await;
        compile_engine = Some(engine);
        compile_usage = usage;
        for item in batch_results.into_iter().flatten() {
            compiled_entries.push(item);
        }
        for sig in &llm_sigs {
            record_compiled_signature(conn, sig, &today)?;
        }
    }

    let store_dir = ctx.project_dir.join("store");
    let fts = FtsIndex::new(conn);

    struct PendingItem {
        entry: l1::L1Entry,
        candidates: Vec<l1::L1Entry>,
        existed_before_run: bool,
        local_only: bool,
    }

    let mut pending: Vec<PendingItem> = Vec::with_capacity(compiled_entries.len());
    for item in compiled_entries {
        let mut entry = item.entry;
        let local_only = item.local_only;
        let file_path = l1::L1Entry::path_for(
            &store_dir,
            &entry.frontmatter.kind,
            &l1::L1Entry::slugify(&entry.frontmatter.topic),
        );
        entry.file_path = file_path.clone();
        let existed_before_run = file_path.exists();
        let candidates = if existed_before_run || local_only {
            Vec::new()
        } else {
            fts_candidates(conn, &ctx.project_dir, &entry, &file_path, 3)
        };
        pending.push(PendingItem {
            entry,
            candidates,
            existed_before_run,
            local_only,
        });
    }

    let reconcile_targets: Vec<usize> = pending
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            if !item.existed_before_run && !item.local_only && !item.candidates.is_empty() {
                Some(idx)
            } else {
                None
            }
        })
        .collect();

    let mut reconcile_map: HashMap<usize, Reconcile> = HashMap::new();
    let mut reconcile_engine: Option<&'static str> = None;
    let mut reconcile_usage: Option<crate::llm::TokenUsage> = None;
    if !reconcile_targets.is_empty() {
        let batch_input: Vec<(&l1::L1Entry, &[l1::L1Entry])> = reconcile_targets
            .iter()
            .map(|&idx| (&pending[idx].entry, pending[idx].candidates.as_slice()))
            .collect();
        let (decisions, engine, usage) = reconcile_batch(&batch_input, &model, hook).await;
        reconcile_engine = engine;
        reconcile_usage = usage;
        for (idx, decision) in reconcile_targets.into_iter().zip(decisions) {
            reconcile_map.insert(idx, decision);
        }
    }

    let mut l1_created = 0;
    let mut l1_updated = 0;
    let mut l1_noop = 0;

    for (idx, item) in pending.into_iter().enumerate() {
        let mut entry = item.entry;
        if entry.file_path.exists() {
            // 同 slug（包含同批次稍早已寫入的新檔）→ in-place 合併
            if let Ok(existing) = l1::L1Entry::from_file(&entry.file_path) {
                entry = merge_into(&entry, &existing);
            }
            entry.save()?;
            fts_upsert_entry(&fts, &ctx.project_dir, &entry)?;
            l1_updated += 1;
        } else {
            let decision = reconcile_map.remove(&idx).unwrap_or(Reconcile::Add);
            match apply_decision(decision, entry, &item.candidates, &fts, &ctx.project_dir)? {
                Applied::Added => l1_created += 1,
                Applied::Updated => l1_updated += 1,
                Applied::Noop => l1_noop += 1,
            }
        }
    }

    for (source_file, offset) in cursor_advances {
        l0::advance_cursor(conn, &source_file, offset)?;
    }

    let reconcile_called = reconcile_engine.is_some();
    if !llm_batch.is_empty() || reconcile_called {
        let engine = compile_engine.or(reconcile_engine).unwrap_or("rule");
        let total_usage = merge_usage(compile_usage, reconcile_usage);
        append_usage_log(
            &ctx.data_dir(),
            llm_batch.len(),
            skipped_dupes,
            deferred,
            &model,
            engine,
            total_usage.as_ref(),
        );
    }

    Ok(CompileResult {
        signals_processed: absorbed_items.len() + llm_batch.len() + skipped_dupes,
        l1_created,
        l1_updated,
        l1_noop,
        skipped_busy: false,
    })
}

/// Dry-run:對 dry-ingest 出的 signals 跑 compile_signal(LLM)看會編出什麼 L1,
/// 印出預覽但**不 save、不 mark_compiled、不對賬寫入**。回 (會升L1, 低品質跳過, 失敗)。
pub async fn run_dry(ctx: &db::Context, signals: &[l0::Signal]) -> Result<(usize, usize, usize)> {
    let (mut created, mut skipped, mut failed) = (0usize, 0usize, 0usize);
    for signal in signals {
        match compile_signal(ctx, signal).await {
            Ok(Some(entry)) => {
                created += 1;
                let body_head: String = entry
                    .body
                    .lines()
                    .find(|l| !l.trim().is_empty() && !l.starts_with('#'))
                    .unwrap_or("")
                    .chars()
                    .take(80)
                    .collect();
                println!(
                    "  ✓ 會升 L1 [{}] {} — {}",
                    entry.frontmatter.topic, entry.title, body_head
                );
            }
            Ok(None) => {
                skipped += 1;
                println!(
                    "  · 低品質跳過:{}",
                    signal.content.chars().take(60).collect::<String>()
                );
            }
            Err(e) => {
                failed += 1;
                println!("  ⚠ compile 失敗:{e}");
            }
        }
    }
    Ok((created, skipped, failed))
}

/// Merge a freshly-compiled `new` fact into a `target` entry, in place: take the
/// new body/title but preserve the target's accumulated metadata (path, kind,
/// topic, created date, strength, refs, last_ref) and union sources + links.
/// Shared by the same-slug merge and the reconciliation `Update` path (T2.2).
fn merge_into(new: &l1::L1Entry, target: &l1::L1Entry) -> l1::L1Entry {
    let mut merged = new.clone();
    merged.file_path = target.file_path.clone();
    merged.frontmatter.kind = target.frontmatter.kind.clone();
    merged.frontmatter.topic = target.frontmatter.topic.clone();
    merged.frontmatter.created = target.frontmatter.created.clone();
    merged.frontmatter.strength = target.frontmatter.strength;
    merged.frontmatter.refs = target.frontmatter.refs;
    merged.frontmatter.last_ref = target.frontmatter.last_ref.clone();
    // status is NOT copied: a merge yields a live, current entry. Update targets
    // are already active (no-op); for a same-slug landing on a superseded entry
    // this revives it to `active` so the new knowledge stays visible to recall
    // rather than being written into a dead file.
    merged.frontmatter.status = "active".to_string();
    // origin 不降級:既有為 dev/session(乾淨來源)就保留,別被後到的 absorbed 蓋掉
    // (對齊 origin-purity 規則 — ship 用 origin 排除 absorbed 跨專案 memory)。
    // 例外:body/title 來自 new,new 若是 absorbed 則合併後的內容就是 absorbed,origin 必須維持
    // absorbed(taint wins),否則 absorbed 內文借 dev 條目的殼被 ship 出去。
    if new.frontmatter.origin != "absorbed"
        && matches!(target.frontmatter.origin.as_str(), "dev" | "session")
    {
        merged.frontmatter.origin = target.frontmatter.origin.clone();
    }

    let mut sources = target.frontmatter.sources.clone();
    for s in &new.frontmatter.sources {
        if !sources.contains(s) {
            sources.push(s.clone());
        }
    }
    merged.frontmatter.sources = sources;

    let mut links = target.frontmatter.links.clone();
    for l in &new.frontmatter.links {
        if !links.contains(l) {
            links.push(l.clone());
        }
    }
    merged.frontmatter.links = links;
    merged
}

/// Upsert an entry into the FTS index using its path relative to `project_dir`
/// (the same relative form `recall`/`search` expect).
fn fts_upsert_entry(fts: &FtsIndex, project_dir: &Path, entry: &l1::L1Entry) -> Result<()> {
    let rel = entry
        .file_path
        .strip_prefix(project_dir)
        .unwrap_or(&entry.file_path)
        .to_string_lossy()
        .to_string();
    let tags = entry.frontmatter.links.join(" ");
    fts.upsert(&rel, &entry.title, &entry.body, &tags)
}

/// Find active L1 entries related to `entry` via FTS (title + topic query), to
/// feed reconciliation. Excludes `exclude` (the new entry's own slug path) and
/// any non-active entry; returns at most `limit`.
fn fts_candidates(
    conn: &Connection,
    project_dir: &Path,
    entry: &l1::L1Entry,
    exclude: &Path,
    limit: usize,
) -> Vec<l1::L1Entry> {
    let fts = FtsIndex::new(conn);
    let query = format!("{} {}", entry.title, entry.frontmatter.topic);
    let results = fts.search(&query, limit * 3).unwrap_or_default();
    let mut out = Vec::new();
    for r in results {
        let path = project_dir.join(&r.file_path);
        if path == *exclude {
            continue;
        }
        if let Ok(e) = l1::L1Entry::from_file(&path) {
            if e.frontmatter.status == "active" {
                out.push(e);
                if out.len() >= limit {
                    break;
                }
            }
        }
    }
    out
}

/// Apply a reconciliation decision to the store (no network). Returns what it did.
/// - `Add`: write the new entry at its own path.
/// - `Noop`: write nothing.
/// - `Update(i)`: merge the new fact into `candidates[i]` in place.
/// - `Delete(i)`: supersede `candidates[i]` (status `superseded-by:<new slug>`,
///   matching `dedup`'s convention) then write the new entry.
fn apply_decision(
    decision: Reconcile,
    entry: l1::L1Entry,
    candidates: &[l1::L1Entry],
    fts: &FtsIndex,
    project_dir: &Path,
) -> Result<Applied> {
    match decision {
        Reconcile::Noop => Ok(Applied::Noop),
        Reconcile::Add => {
            entry.save()?;
            fts_upsert_entry(fts, project_dir, &entry)?;
            Ok(Applied::Added)
        }
        Reconcile::Update(i) => {
            // Guard: out-of-range target degrades to a plain add (never lose the fact).
            let Some(target) = candidates.get(i) else {
                entry.save()?;
                fts_upsert_entry(fts, project_dir, &entry)?;
                return Ok(Applied::Added);
            };
            let mut merged = merge_into(&entry, target);
            merged.frontmatter.updated = chrono::Utc::now().format("%Y-%m-%d").to_string();
            merged.save()?;
            fts_upsert_entry(fts, project_dir, &merged)?;
            Ok(Applied::Updated)
        }
        Reconcile::Delete(i) => {
            if let Some(target) = candidates.get(i) {
                let mut superseded = target.clone();
                superseded.frontmatter.status = format!(
                    "superseded-by:{}",
                    l1::L1Entry::slugify(&entry.frontmatter.topic)
                );
                superseded.save()?;
                // Re-sync FTS (status isn't an FTS column, so this is content-only).
                // What actually keeps the superseded entry from resurfacing as a
                // candidate is `fts_candidates`' read-time `status == "active"` filter.
                fts_upsert_entry(fts, project_dir, &superseded)?;
            }
            entry.save()?;
            fts_upsert_entry(fts, project_dir, &entry)?;
            Ok(Applied::Added)
        }
    }
}

/// Ask the LLM how the new fact reconciles against the candidate entries (T2.2).
/// Mirrors `compile_signal`'s backend chain: claude -p headless → `ANTHROPIC_API_KEY`
/// (Haiku) → `Add`. Any unavailable backend, error, or unparseable reply degrades to
/// `Add` — reconciliation must never drop knowledge it can't confidently place.
/// 對單一 run 中所有需要對賬的新條目，發起至多一次批次對賬呼叫（PM 01M7C8NM）。
/// 沿用 compile backend 鏈：headless 三引擎 → ANTHROPIC_API_KEY → 預設 Add。
/// 任一元素無法解析或失敗皆降級為 `Reconcile::Add`（絕不遺失知識）。
async fn reconcile_batch(
    items: &[(&l1::L1Entry, &[l1::L1Entry])],
    model: &str,
    hook: &mut LlmHook<'_>,
) -> (
    Vec<Reconcile>,
    Option<&'static str>,
    Option<crate::llm::TokenUsage>,
) {
    let prompt = build_batch_reconcile_prompt(items);
    let candidate_lens: Vec<usize> = items.iter().map(|(_, cands)| cands.len()).collect();

    if let Some(res) = hook.call_if_fake(&prompt, model) {
        return match res {
            Ok(out) => (
                parse_batch_reconcile_decisions(&out.text, &candidate_lens),
                Some(out.engine),
                out.usage,
            ),
            Err(_) => (vec![Reconcile::Add; items.len()], Some("rule"), None),
        };
    }

    if let Ok(out) = crate::llm::headless_digest_with_usage(&prompt, model) {
        return (
            parse_batch_reconcile_decisions(&out.text, &candidate_lens),
            Some(out.engine),
            out.usage,
        );
    }
    if let Ok(api_key) = std::env::var("ANTHROPIC_API_KEY") {
        if !api_key.is_empty() {
            if let Ok((text, usage)) = call_haiku_compile_with_usage(&api_key, model, &prompt).await
            {
                return (
                    parse_batch_reconcile_decisions(&text, &candidate_lens),
                    Some("api"),
                    usage,
                );
            }
        }
    }
    (vec![Reconcile::Add; items.len()], None, None)
}

fn build_batch_reconcile_prompt(items: &[(&l1::L1Entry, &[l1::L1Entry])]) -> String {
    let mut blocks = String::new();
    for (idx, (new, candidates)) in items.iter().enumerate() {
        // Summaries only, never L1 excerpts: an L1 body may still echo a source
        // sentence (PM ruling on 01M836C68Y, 2026-11-25).
        let new_summary = super::egress::summarize_l1_for_llm(&new.title, &new.body);
        let mut cand_block = String::new();
        for (i, c) in candidates.iter().enumerate() {
            let summary = super::egress::summarize_l1_for_llm(&c.title, &c.body);
            cand_block.push_str(&format!("--- 既有條目 {i} ---\n{summary}\n"));
        }
        blocks.push_str(&format!(
            "\n=== 項目 index {idx} ===\n新事實（結構化摘要）：\n{new_summary}\n既有條目（編號 0 起，結構化摘要）：\n{cand_block}"
        ));
    }

    format!(
        r##"你是知識庫的對賬器。下方有 {n} 個「新事實」待對賬條目，每條只給結構化摘要（標題前段、類別、工具、主題），不含逐字原文。請依摘要判斷如何併入對應的既有條目。
{blocks}
回傳 JSON 陣列（嚴格格式，共 {n} 個元素）：
[{{"index": 0, "op": "add" | "noop" | "update" | "delete", "target": <既有條目編號或 null>}}]
- add：與既有條目無關、或互補的新知識 → 新增（target = null）
- noop：某既有條目已表達同一事實 → 不新增（target = 該編號）
- update：某既有條目講同一主題，新事實是更精確/更完整的版本 → 併入該條目（target = 該編號）
- delete：新事實與某既有條目矛盾、使其過時 → 取代該條目（target = 該編號）
不確定時一律選 add（絕不可遺失知識）。只輸出 JSON 陣列。"##,
        n = items.len()
    )
}

fn reconcile_from_value(v: &serde_json::Value, n_candidates: usize) -> Reconcile {
    let target = v["target"].as_u64().map(|t| t as usize);
    let in_range = |t: Option<usize>| t.filter(|&i| i < n_candidates);
    match v["op"].as_str().unwrap_or("add") {
        "noop" => in_range(target)
            .map(|_| Reconcile::Noop)
            .unwrap_or(Reconcile::Add),
        "update" => in_range(target)
            .map(Reconcile::Update)
            .unwrap_or(Reconcile::Add),
        "delete" => in_range(target)
            .map(Reconcile::Delete)
            .unwrap_or(Reconcile::Add),
        _ => Reconcile::Add,
    }
}

fn parse_batch_reconcile_decisions(text: &str, candidate_lens: &[usize]) -> Vec<Reconcile> {
    let mut decisions = vec![Reconcile::Add; candidate_lens.len()];
    let arr = match extract_json_array(text) {
        Ok(arr) => arr,
        Err(_) => {
            if candidate_lens.len() == 1 {
                decisions[0] = parse_reconcile_decision(text, candidate_lens[0]);
            }
            return decisions;
        }
    };
    for (pos, val) in arr.into_iter().enumerate() {
        if !val.is_object() {
            continue;
        }
        let slot = val["index"].as_u64().map(|u| u as usize).unwrap_or(pos);
        if slot >= candidate_lens.len() {
            continue;
        }
        decisions[slot] = reconcile_from_value(&val, candidate_lens[slot]);
    }
    decisions
}

/// Parse a single reconciliation JSON object into [`Reconcile`]. Any malformed
/// output, unknown op, or out-of-range `target` degrades to [`Reconcile::Add`].
fn parse_reconcile_decision(text: &str, n_candidates: usize) -> Reconcile {
    let json = match extract_json(text) {
        Ok(j) => j,
        Err(_) => return Reconcile::Add,
    };
    let v: serde_json::Value = match serde_json::from_str(&json) {
        Ok(v) => v,
        Err(_) => return Reconcile::Add,
    };
    reconcile_from_value(&v, n_candidates)
}

/// L1 origin 純度標記:absorbed(跨專案 memory,ship 排除)/ session(session-digest 萃取)/ dev(其餘本 repo)。
fn origin_for(source: &l0::SignalSource) -> String {
    match source {
        // AbsorbedMemory(收嚴後)與 ClaudeCodeSession(收嚴前 absorb 的唯一歷史生產者,
        // 現已無其他生產者)皆視為跨專案 absorbed → ship 排除。後者確保收嚴前的「在途」
        // backlog signal(尚未編譯的舊 absorb,仍標 ClaudeCodeSession)一編譯即被擋,
        // 不需逐 repo 手清 signals(review Major 1)。
        l0::SignalSource::AbsorbedMemory | l0::SignalSource::ClaudeCodeSession => "absorbed",
        l0::SignalSource::SessionDigest => "session",
        _ => "dev",
    }
    .to_string()
}

async fn compile_signal(_ctx: &db::Context, signal: &l0::Signal) -> Result<Option<l1::L1Entry>> {
    // ship 一定排除的來源(origin=="absorbed":AbsorbedMemory + 在途 ClaudeCodeSession backlog)
    // 不值得花 LLM;走 rule-based 快速路徑。用 origin_for 當單一真相,避免漏掉 ClaudeCodeSession。
    if origin_for(&signal.source) == "absorbed" {
        let summary = summarize_for_llm(signal);
        return compile_rule_based(signal, &summary);
    }

    let prompt = build_compile_prompt(signal);

    // backend fallback 鏈:headless 三引擎(claude -p → agy → codex)→ ANTHROPIC_API_KEY(Haiku)→ rule-based。
    // 五層皆只吃 summarize_for_llm 結構化摘要，絕不將逐字原文送往任何模型。
    // 注意:parse 出 Ok(None)(quality 太低)是有效「跳過此 signal」,直接回,不降級到 rule-based。
    // 每個 fallback transition 都出聲(對齊 ship.rs;否則 compile 靜默降級無法診斷品質下降)。
    match crate::llm::headless_digest(&prompt, &crate::llm::compile_model()) {
        Ok(text) => match parse_compile_response(&text, signal) {
            Ok(opt) => return Ok(opt),
            Err(e) => eprintln!("  ⚠ compile: headless digest 回應 parse 失敗（{e}）— fallback"),
        },
        Err(e) => eprintln!("  ℹ compile: headless 三引擎不可用（{e}）— fallback API/rule"),
    }
    if let Ok(api_key) = std::env::var("ANTHROPIC_API_KEY") {
        if !api_key.is_empty() {
            match call_haiku_compile_with_usage(&api_key, &crate::llm::compile_model(), &prompt)
                .await
            {
                Ok((text, _)) => match parse_compile_response(&text, signal) {
                    Ok(opt) => return Ok(opt),
                    Err(e) => eprintln!("  ⚠ compile: Haiku 回應 parse 失敗（{e}）— rule-based"),
                },
                Err(e) => eprintln!("  ⚠ compile: Haiku 失敗（{e}）— rule-based"),
            }
        }
    }
    let summary = summarize_for_llm(signal);
    compile_rule_based(signal, &summary)
}

fn build_compile_prompt(signal: &l0::Signal) -> String {
    let summary = summarize_for_llm(signal);
    format!(
        r##"你是一個知識編譯器。將下方的 signal 結構化摘要編譯為結構化的 L1 知識條目。

Signal 結構化摘要（不含逐字原文）。摘要刻意不帶原句，只有類別、主題與關鍵詞；請依關鍵詞推斷要點來編譯，不要只因缺少原文就判為低品質。
{}

輸出 JSON（嚴格遵守格式）：
{{
  "type": "concept" | "connection" | "qa",
  "topic": "簡短主題 3-10 字",
  "title": "完整標題",
  "body": "完整 Markdown 內容，含 wikilink 至少 2 個",
  "links": ["topic1", "topic2"],
  "quality": 0.0-1.0
}}

type 說明：
- concept：獨立知識點（事實、定義、技術要點）
- connection：兩個概念的關係（X 如何影響 Y）
- qa：問答對（問題 + 解答）

若 signal 品質太低（無意義、重複、過短），回傳{{"quality": 0.0}}"##,
        summary
    )
}

/// Haiku API fallback(僅當 claude -p 不可用且有 ANTHROPIC_API_KEY)。回原始回應文字與 token 用量。
/// `model` 為 `claude-*` 全名時照用,否則(alias 如 `haiku`)用固定的 Haiku id。
async fn call_haiku_compile_with_usage(
    api_key: &str,
    model: &str,
    prompt: &str,
) -> Result<(String, Option<crate::llm::TokenUsage>)> {
    let api_model = if model.starts_with("claude-") {
        model
    } else {
        "claude-haiku-4-5-20251001"
    };
    let client = reqwest::Client::new();
    let resp = client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .json(&serde_json::json!({
            "model": api_model,
            "max_tokens": 4096,
            "messages": [{"role": "user", "content": prompt}]
        }))
        .send()
        .await?;
    if !resp.status().is_success() {
        anyhow::bail!("LLM API 錯誤：{}", resp.status());
    }
    let body: serde_json::Value = resp.json().await?;
    let text = body["content"][0]["text"]
        .as_str()
        .unwrap_or("{}")
        .to_string();
    let u = &body["usage"];
    let usage = u.is_object().then(|| crate::llm::TokenUsage {
        input_tokens: u["input_tokens"].as_u64(),
        output_tokens: u["output_tokens"].as_u64(),
        cache_read: u["cache_read_input_tokens"].as_u64(),
        cache_write: u["cache_creation_input_tokens"].as_u64(),
    });
    Ok((text, usage))
}

/// 去重簽名(PM 01M7C8NM):來源種類 + 內容前 120 字,小寫、空白折疊、連續數字換成一個 `#`。
fn signal_signature(signal: &l0::Signal) -> String {
    let kind = match &signal.source {
        l0::SignalSource::Manual => "manual",
        l0::SignalSource::ClaudeCodeSession => "claude-code",
        l0::SignalSource::WebChatClaude => "claude.ai",
        l0::SignalSource::WebChatChatGpt => "chatgpt",
        l0::SignalSource::Ingest { .. } => "ingest",
        l0::SignalSource::Hook { event } => event.as_str(),
        l0::SignalSource::AbsorbedMemory => "absorbed",
        l0::SignalSource::SessionDigest => "session-digest",
    };
    let head: String = signal.content.chars().take(120).collect();
    let mut norm = String::new();
    for c in head
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
    {
        // a run of digits becomes a single `#`
        if c.is_ascii_digit() {
            if !norm.ends_with('#') {
                norm.push('#');
            }
        } else {
            norm.push(c);
        }
    }
    format!("{kind}|{norm}")
}

fn is_signature_compiled_on_date(conn: &Connection, sig: &str, date: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM compiled_signatures WHERE sig = ?1 AND compiled_date = ?2",
            rusqlite::params![sig, date],
            |_| Ok(()),
        )
        .is_ok())
}

fn record_compiled_signature(conn: &Connection, sig: &str, date: &str) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO compiled_signatures (sig, compiled_date) VALUES (?1, ?2)",
        rusqlite::params![sig, date],
    )?;
    Ok(())
}

fn sum_opt(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (None, None) => None,
        (x, y) => Some(x.unwrap_or(0) + y.unwrap_or(0)),
    }
}

fn merge_usage(
    a: Option<crate::llm::TokenUsage>,
    b: Option<crate::llm::TokenUsage>,
) -> Option<crate::llm::TokenUsage> {
    match (a, b) {
        (None, None) => None,
        (x, y) => {
            let (x, y) = (x.unwrap_or_default(), y.unwrap_or_default());
            Some(crate::llm::TokenUsage {
                input_tokens: sum_opt(x.input_tokens, y.input_tokens),
                output_tokens: sum_opt(x.output_tokens, y.output_tokens),
                cache_read: sum_opt(x.cache_read, y.cache_read),
                cache_write: sum_opt(x.cache_write, y.cache_write),
            })
        }
    }
}

fn usage_line(
    items: usize,
    skipped_dupes: usize,
    deferred: usize,
    model: &str,
    engine: &str,
    usage: Option<&crate::llm::TokenUsage>,
) -> serde_json::Value {
    let u = usage.cloned().unwrap_or_default();
    serde_json::json!({
        "ts_ms": chrono::Utc::now().timestamp_millis(),
        "op": "compile",
        "items": items,
        "skipped_dupes": skipped_dupes,
        "deferred": deferred,
        "model": model,
        "engine": engine,
        "input_tokens": u.input_tokens,
        "output_tokens": u.output_tokens,
        "cache_read": u.cache_read,
        "cache_write": u.cache_write,
    })
}

/// 附加一行到 `<data_dir>/llm-usage.jsonl`(0600);任何寫入失敗一律忽略(dream 跑在 SessionEnd hook)。
fn append_usage_log(
    data_dir: &Path,
    items: usize,
    skipped_dupes: usize,
    deferred: usize,
    model: &str,
    engine: &str,
    usage: Option<&crate::llm::TokenUsage>,
) {
    let line = usage_line(items, skipped_dupes, deferred, model, engine, usage).to_string() + "\n";
    let _ = std::fs::create_dir_all(data_dir);
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut f) = opts.open(data_dir.join("llm-usage.jsonl")) {
        let _ = f.write_all(line.as_bytes());
    }
}

struct CompiledItem {
    entry: l1::L1Entry,
    local_only: bool,
}

fn build_batch_compile_prompt(batch: &[l0::Signal]) -> String {
    let mut blocks = String::new();
    for (i, s) in batch.iter().enumerate() {
        let summary = summarize_for_llm(s);
        blocks.push_str(&format!("\n=== Signal index {i} ===\n{summary}\n"));
    }
    format!(
        r##"你是一個知識編譯器。將下方 {n} 個 signal 結構化摘要各自編譯為結構化的 L1 知識條目（不含逐字原文）。摘要刻意不帶原句，只有類別、主題與關鍵詞；請依關鍵詞推斷要點來編譯，不要只因缺少原文就判為低品質。
{blocks}
回傳 JSON 陣列（嚴格格式，每個 signal 一個元素，index 對應上方編號）：
[{{
  "index": 0,
  "type": "concept" | "connection" | "qa",
  "topic": "簡短主題 3-10 字",
  "title": "完整標題",
  "body": "完整 Markdown 內容，含 wikilink 至少 2 個",
  "links": ["topic1", "topic2"],
  "quality": 0.0-1.0
}}]

type 說明：
- concept：獨立知識點（事實、定義、技術要點）
- connection：兩個概念的關係（X 如何影響 Y）
- qa：問答對（問題 + 解答）

若某 signal 品質太低（無意義、重複、過短），該元素回傳 {{"index": N, "quality": 0.0}}。只輸出 JSON 陣列。"##,
        n = batch.len()
    )
}

/// 一次 LLM 呼叫編譯整批 signals(PM 01M7C8NM)。回每個 signal 一格結果(壞元素 → None,不影響其他)、
/// 命中的 engine 與 token 用量。所有 LLM 後端都失敗才逐條 rule-based(engine = "rule")。
async fn compile_batch(
    batch: &[l0::Signal],
    model: &str,
    hook: &mut LlmHook<'_>,
) -> (
    Vec<Option<CompiledItem>>,
    &'static str,
    Option<crate::llm::TokenUsage>,
) {
    let prompt = build_batch_compile_prompt(batch);
    let reply: Option<(String, &'static str, Option<crate::llm::TokenUsage>)> =
        if let Some(res) = hook.call_if_fake(&prompt, model) {
            res.ok().map(|o| (o.text, o.engine, o.usage))
        } else if let Ok(o) = crate::llm::headless_digest_with_usage(&prompt, model) {
            Some((o.text, o.engine, o.usage))
        } else {
            match std::env::var("ANTHROPIC_API_KEY") {
                Ok(k) if !k.is_empty() => call_haiku_compile_with_usage(&k, model, &prompt)
                    .await
                    .ok()
                    .map(|(t, u)| (t, "api", u)),
                _ => None,
            }
        };
    let Some((text, engine, usage)) = reply else {
        let rule = batch
            .iter()
            .map(|s| {
                let summary = summarize_for_llm(s);
                compile_rule_based(s, &summary)
                    .ok()
                    .flatten()
                    .map(|entry| CompiledItem {
                        entry,
                        local_only: true,
                    })
            })
            .collect();
        return (rule, "rule", None);
    };
    let mut out: Vec<Option<CompiledItem>> = (0..batch.len()).map(|_| None).collect();
    // 回覆沒涵蓋到的 signal(整批解析失敗、漏格、壞元素)退回 rule-based,
    // 不讓它被記成已編譯卻沒產出(簽章已記、cursor 已前進 → 永久遺失)。
    let mut covered = vec![false; batch.len()];
    if let Ok(arr) = extract_json_array(&text) {
        for (pos, val) in arr.into_iter().enumerate() {
            if !val.is_object() {
                continue;
            }
            let slot = val["index"].as_u64().map(|u| u as usize).unwrap_or(pos);
            if slot >= batch.len() {
                continue;
            }
            if let Ok(opt) = parse_compile_response(&val.to_string(), &batch[slot]) {
                out[slot] = opt.map(|entry| CompiledItem {
                    entry,
                    local_only: false,
                });
                covered[slot] = true;
            }
        }
    }
    for (slot, done) in covered.iter().enumerate() {
        if !done {
            let summary = summarize_for_llm(&batch[slot]);
            out[slot] = compile_rule_based(&batch[slot], &summary)
                .ok()
                .flatten()
                .map(|entry| CompiledItem {
                    entry,
                    local_only: true,
                });
        }
    }
    (out, engine, usage)
}

fn extract_json_array(text: &str) -> Result<Vec<serde_json::Value>> {
    if let (Some(start), Some(end)) = (text.find('['), text.rfind(']')) {
        if start < end {
            return Ok(serde_json::from_str(&text[start..=end])?);
        }
    }
    anyhow::bail!("LLM 回應中找不到 JSON 陣列")
}

/// 解析 LLM 回應 → L1Entry。quality<0.3 回 Ok(None)(有效跳過);JSON 壞回 Err(呼叫端 fallback)。
fn parse_compile_response(text: &str, signal: &l0::Signal) -> Result<Option<l1::L1Entry>> {
    let json_str = extract_json(text)?;
    let v: serde_json::Value = serde_json::from_str(&json_str)?;

    let quality = v["quality"].as_f64().unwrap_or(0.0);
    if quality < 0.3 {
        return Ok(None);
    }

    let kind = match v["type"].as_str().unwrap_or("concept") {
        "connection" => l1::L1Type::Connection,
        "qa" => l1::L1Type::Qa,
        _ => l1::L1Type::Concept,
    };

    let topic = v["topic"].as_str().unwrap_or("unknown").to_string();
    let title_line = v["title"].as_str().unwrap_or("# Unknown").to_string();
    let body_text = v["body"].as_str().unwrap_or("").to_string();
    let links: Vec<String> = v["links"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let now = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let fm = l1::L1Frontmatter {
        kind,
        topic,
        created: now.clone(),
        updated: now,
        sources: vec![signal.id.clone()],
        links,
        refs: 0,
        last_ref: None,
        strength: 1.0,
        status: "active".to_string(),
        origin: origin_for(&signal.source),
    };

    Ok(Some(l1::L1Entry {
        frontmatter: fm,
        title: title_line.trim_start_matches("# ").to_string(),
        body: body_text,
        file_path: std::path::PathBuf::new(), // 會在 caller 設定
    }))
}

/// 第 5 層（rule-based）編譯器：完全在本機執行、絕不呼叫任何外部或雲端 LLM。
/// 仍接受 `summarize_for_llm` 產出的結構化摘要作為分類輸入（對齊 5 層鏈契約），
/// 本機 L1 產物維持既有格式與內容，且標記為 `local_only` 不再送入遠端對賬 prompt，
/// 故不會有任何原文外送。
fn compile_rule_based(signal: &l0::Signal, summary: &str) -> Result<Option<l1::L1Entry>> {
    let content = signal.content.trim();
    if content.len() < 10 {
        return Ok(None);
    }

    // 依結構化摘要的 category 進行 rule-based 分類
    let kind = if summary.contains("category: question") {
        l1::L1Type::Qa
    } else if summary.contains("category: comparison") {
        l1::L1Type::Connection
    } else {
        l1::L1Type::Concept
    };

    // 取前 50 字作為 topic
    let topic = content
        .chars()
        .take(50)
        .collect::<String>()
        .split_whitespace()
        .take(6)
        .collect::<Vec<_>>()
        .join(" ");

    let now = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let fm = l1::L1Frontmatter {
        kind,
        topic: topic.clone(),
        created: now.clone(),
        updated: now,
        sources: vec![signal.id.clone()],
        links: vec![], // rule-based 無 wikilinks（LLM 才能生成）
        refs: 0,
        last_ref: None,
        strength: 0.7, // rule-based 品質較低
        status: "active".to_string(),
        origin: origin_for(&signal.source),
    };

    Ok(Some(l1::L1Entry {
        frontmatter: fm,
        title: topic,
        body: format!(
            "# {}\n\n{}",
            content.chars().take(50).collect::<String>(),
            content
        ),
        file_path: std::path::PathBuf::new(),
    }))
}

fn extract_json(text: &str) -> Result<String> {
    // 尋找 JSON block
    if let Some(start) = text.find('{') {
        if let Some(end) = text.rfind('}') {
            return Ok(text[start..=end].to_string());
        }
    }
    anyhow::bail!("LLM 回應中找不到 JSON")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::l1::{L1Entry, L1Frontmatter, L1Type};
    use tempfile::TempDir;

    fn entry(store: &Path, topic: &str, body: &str) -> L1Entry {
        let slug = L1Entry::slugify(topic);
        let file_path = L1Entry::path_for(store, &L1Type::Concept, &slug);
        L1Entry {
            frontmatter: L1Frontmatter {
                kind: L1Type::Concept,
                topic: topic.to_string(),
                created: "2026-01-01".to_string(),
                updated: "2026-01-01".to_string(),
                sources: vec!["sig-old".to_string()],
                links: vec![],
                refs: 3,
                last_ref: Some("2026-02-01".to_string()),
                strength: 0.8,
                status: "active".to_string(),
                origin: "dev".to_string(),
            },
            title: format!("title for {topic}"),
            body: body.to_string(),
            file_path,
        }
    }

    fn fts_conn() -> rusqlite::Connection {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::migrations::run(&conn).unwrap();
        conn
    }

    // ---- parse_reconcile_decision (pure) ----

    #[test]
    fn parse_add_when_op_add_or_unknown() {
        assert_eq!(
            parse_reconcile_decision(r#"{"op":"add","target":null}"#, 2),
            Reconcile::Add
        );
        assert_eq!(
            parse_reconcile_decision(r#"{"op":"bogus","target":0}"#, 2),
            Reconcile::Add
        );
    }

    #[test]
    fn parse_update_and_delete_and_noop_with_valid_target() {
        assert_eq!(
            parse_reconcile_decision(r#"{"op":"update","target":1}"#, 2),
            Reconcile::Update(1)
        );
        assert_eq!(
            parse_reconcile_decision(r#"{"op":"delete","target":0}"#, 2),
            Reconcile::Delete(0)
        );
        assert_eq!(
            parse_reconcile_decision(r#"{"op":"noop","target":0}"#, 2),
            Reconcile::Noop
        );
    }

    #[test]
    fn parse_out_of_range_or_missing_target_degrades_to_add() {
        // target ≥ n_candidates, or null, on a non-add op → Add (never drop the fact).
        assert_eq!(
            parse_reconcile_decision(r#"{"op":"update","target":5}"#, 2),
            Reconcile::Add
        );
        assert_eq!(
            parse_reconcile_decision(r#"{"op":"noop","target":null}"#, 2),
            Reconcile::Add
        );
        assert_eq!(
            parse_reconcile_decision("not json at all", 2),
            Reconcile::Add
        );
    }

    // ---- apply_decision (file effects, no network) ----

    #[test]
    fn apply_noop_writes_nothing() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("store");
        let conn = fts_conn();
        let fts = FtsIndex::new(&conn);
        let new = entry(&store, "fresh fact", "# t\n\nnew body");
        let cand = entry(&store, "existing fact", "# t\n\nold body");

        let applied =
            apply_decision(Reconcile::Noop, new.clone(), &[cand], &fts, dir.path()).unwrap();
        assert_eq!(applied, Applied::Noop);
        assert!(!new.file_path.exists(), "NOOP must not write the new entry");
    }

    #[test]
    fn apply_add_writes_new_file() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("store");
        let conn = fts_conn();
        let fts = FtsIndex::new(&conn);
        let new = entry(&store, "fresh fact", "# t\n\nnew body");

        let applied = apply_decision(Reconcile::Add, new.clone(), &[], &fts, dir.path()).unwrap();
        assert_eq!(applied, Applied::Added);
        assert!(new.file_path.exists());
    }

    #[test]
    fn apply_update_merges_into_target_and_preserves_metadata() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("store");
        let conn = fts_conn();
        let fts = FtsIndex::new(&conn);

        let mut target = entry(&store, "shutdown signal", "# t\n\nold explanation");
        target.frontmatter.created = "2025-12-01".to_string();
        target.save().unwrap();

        let mut new = entry(&store, "tokio shutdown", "# t\n\nrefined explanation");
        new.frontmatter.sources = vec!["sig-new".to_string()];

        let applied = apply_decision(
            Reconcile::Update(0),
            new.clone(),
            std::slice::from_ref(&target),
            &fts,
            dir.path(),
        )
        .unwrap();
        assert_eq!(applied, Applied::Updated);

        // The new entry's *own* path is never written — the merge lands on target's path.
        assert!(
            !new.file_path.exists(),
            "update must not create a second file"
        );
        let merged = L1Entry::from_file(&target.file_path).unwrap();
        assert!(
            merged.body.contains("refined explanation"),
            "body refreshed"
        );
        assert_eq!(
            merged.frontmatter.created, "2025-12-01",
            "created preserved"
        );
        assert!(
            merged.frontmatter.sources.contains(&"sig-old".to_string()),
            "old source kept"
        );
        assert!(
            merged.frontmatter.sources.contains(&"sig-new".to_string()),
            "new source unioned"
        );
        assert_ne!(
            merged.frontmatter.updated, "2026-01-01",
            "updated bumped to today"
        );
    }

    #[test]
    fn apply_delete_supersedes_target_and_adds_new() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("store");
        let conn = fts_conn();
        let fts = FtsIndex::new(&conn);

        let target = entry(
            &store,
            "old wrong fact",
            "# t\n\nuse Notify::notify_waiters",
        );
        target.save().unwrap();
        let new = entry(
            &store,
            "corrected shutdown fact",
            "# t\n\nuse mpsc::channel(1)",
        );

        let applied = apply_decision(
            Reconcile::Delete(0),
            new.clone(),
            std::slice::from_ref(&target),
            &fts,
            dir.path(),
        )
        .unwrap();
        assert_eq!(applied, Applied::Added);

        let old = L1Entry::from_file(&target.file_path).unwrap();
        assert!(
            old.frontmatter.status.starts_with("superseded-by:"),
            "old fact superseded, got status: {}",
            old.frontmatter.status
        );
        assert!(new.file_path.exists(), "the corrected fact is written");
    }

    /// R1: an absorbed new fact merged into a dev entry carries absorbed body text, so the
    /// result must stay non-shippable (taint wins); dev-over-absorbed keeps its old behaviour.
    #[test]
    fn merge_into_keeps_absorbed_origin_when_new_is_absorbed() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("store");
        let target = entry(&store, "t", "old dev body");
        let mut new = entry(&store, "t", "absorbed body");
        new.frontmatter.origin = "absorbed".to_string();
        let merged = merge_into(&new, &target);
        assert_eq!(merged.frontmatter.origin, "absorbed");
        let sel = crate::mnemos::digest::select_l1_for_date(&[merged], "2026-01-01");
        assert!(sel.is_empty(), "absorbed-derived entry must not ship");

        let mut dev_new = entry(&store, "t", "dev body");
        dev_new.frontmatter.origin = "dev".to_string();
        let mut abs_target = entry(&store, "t", "abs");
        abs_target.frontmatter.origin = "absorbed".to_string();
        assert_eq!(merge_into(&dev_new, &abs_target).frontmatter.origin, "dev");
    }

    #[test]
    fn merge_into_unions_links_and_keeps_target_strength() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("store");
        let mut target = entry(&store, "t", "old");
        target.frontmatter.strength = 0.95;
        target.frontmatter.links = vec!["a".to_string()];
        let mut new = entry(&store, "t2", "new");
        new.frontmatter.strength = 0.5;
        new.frontmatter.links = vec!["b".to_string()];

        let merged = merge_into(&new, &target);
        assert_eq!(
            merged.frontmatter.strength, 0.95,
            "target strength preserved"
        );
        assert_eq!(merged.file_path, target.file_path);
        assert!(merged.frontmatter.links.contains(&"a".to_string()));
        assert!(merged.frontmatter.links.contains(&"b".to_string()));
    }

    #[test]
    fn merge_into_revives_a_superseded_target_to_active() {
        // A new signal landing on a superseded same-slug entry must revive it —
        // otherwise the fresh knowledge is written into a dead (recall-invisible) file.
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("store");
        let mut target = entry(&store, "t", "old");
        target.frontmatter.status = "superseded-by:something".to_string();
        let new = entry(&store, "t", "new");

        let merged = merge_into(&new, &target);
        assert_eq!(
            merged.frontmatter.status, "active",
            "merge revives to active"
        );
    }

    #[test]
    fn apply_update_out_of_range_target_degrades_to_add() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("store");
        let conn = fts_conn();
        let fts = FtsIndex::new(&conn);
        let new = entry(&store, "fresh fact", "# t\n\nbody");

        // No candidates but Update(0) → must not panic / drop; writes the new fact.
        let applied =
            apply_decision(Reconcile::Update(0), new.clone(), &[], &fts, dir.path()).unwrap();
        assert_eq!(applied, Applied::Added);
        assert!(new.file_path.exists());
    }

    #[test]
    fn apply_delete_out_of_range_target_still_adds_new() {
        let dir = TempDir::new().unwrap();
        let store = dir.path().join("store");
        let conn = fts_conn();
        let fts = FtsIndex::new(&conn);
        let new = entry(&store, "fresh fact", "# t\n\nbody");

        let applied =
            apply_decision(Reconcile::Delete(0), new.clone(), &[], &fts, dir.path()).unwrap();
        assert_eq!(applied, Applied::Added);
        assert!(new.file_path.exists());
    }

    // ---- PM 01M7C8NM: batch / cap / dedupe / usage log ----

    fn batch_ctx(tmp: &TempDir) -> (db::Context, Connection) {
        let ctx = db::Context {
            project_dir: tmp.path().join(".codeforge"),
            brain_dir: tmp.path().join("brain"),
            db_path: tmp.path().join("data").join("state.db"),
        };
        let conn = ctx.open_db().unwrap();
        crate::db::migrations::run(&conn).unwrap();
        (ctx, conn)
    }

    fn write_signals(ctx: &db::Context, contents: &[String]) {
        let w = l0::SignalWriter::new(ctx);
        for c in contents {
            w.append(&l0::Signal::new(c.clone(), l0::SignalSource::Manual))
                .unwrap();
        }
    }

    /// Letters only (digits are normalized to `#` in signatures, so they would collide).
    fn distinct(i: usize) -> String {
        let a = (b'a' + (i / 26) as u8) as char;
        let b = (b'a' + (i % 26) as u8) as char;
        format!("distinct lesson about topic {a}{b} and its handling")
    }

    /// Fake LLM: records the number of compile items per call; answers every item.
    fn run_fake(
        ctx: &db::Context,
        conn: &Connection,
        max_items: usize,
        calls: &mut Vec<usize>,
    ) -> CompileResult {
        let mut n = 0usize;
        let mut fake = |prompt: &str, _model: &str| -> Result<crate::llm::LlmOutput> {
            let items = prompt.matches("=== Signal index").count();
            let text = if prompt.contains("對賬器") {
                "[]".to_string()
            } else {
                calls.push(items);
                let arr: Vec<_> = (0..items)
                    .map(|i| {
                        n += 1;
                        serde_json::json!({"index": i, "type": "concept",
                            "topic": format!("fake-topic-{n}"), "title": format!("t{n}"),
                            "body": "body", "links": [], "quality": 0.9})
                    })
                    .collect();
                serde_json::to_string(&arr).unwrap()
            };
            Ok(crate::llm::LlmOutput {
                text,
                engine: "claude",
                usage: None,
            })
        };
        let mut hook = LlmHook {
            fake: Some(&mut fake),
        };
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(run_with(ctx, conn, max_items, &mut hook))
            .unwrap()
    }

    #[test]
    fn cap_sends_one_call_of_ten_and_defers_rest_to_next_run() {
        let tmp = TempDir::new().unwrap();
        let (ctx, conn) = batch_ctx(&tmp);
        let all: Vec<String> = (0..25).map(distinct).collect();
        write_signals(&ctx, &all);

        let mut calls = Vec::new();
        let r1 = run_fake(&ctx, &conn, 10, &mut calls);
        assert_eq!(calls, vec![10], "exactly one LLM call with 10 items");
        assert_eq!(r1.signals_processed, 10);
        let rest = l0::read_uncompiled(&ctx, &conn).unwrap();
        assert_eq!(rest.len(), 15, "cursor must not pass unprocessed signals");
        assert_eq!(rest[0].content, all[10]);

        let r2 = run_fake(&ctx, &conn, 10, &mut calls);
        assert_eq!(calls, vec![10, 10], "second run takes the next 10");
        assert_eq!(r2.signals_processed, 10);
        let rest = l0::read_uncompiled(&ctx, &conn).unwrap();
        assert_eq!(rest.len(), 5);
        assert_eq!(rest[0].content, all[20]);

        // usage line written with the expected keys
        let log = std::fs::read_to_string(ctx.data_dir().join("llm-usage.jsonl")).unwrap();
        let v: serde_json::Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
        assert_eq!(v["op"], "compile");
        assert_eq!(v["items"], 10);
        assert_eq!(v["deferred"], 15);
        assert_eq!(v["engine"], "claude");
    }

    #[test]
    fn unparseable_batch_reply_falls_back_to_rule_based_not_dropped() {
        let tmp = TempDir::new().unwrap();
        let (ctx, conn) = batch_ctx(&tmp);
        let all: Vec<String> = (0..3).map(distinct).collect();
        write_signals(&ctx, &all);
        // First item answered properly, the rest missing; then a wholly garbage reply.
        for reply in [
            r#"[{"index":0,"type":"concept","topic":"ok-topic","title":"t","body":"b","links":[],"quality":0.9}]"#,
            "sorry, I cannot help with that",
        ] {
            let mut fake = |prompt: &str, _m: &str| -> Result<crate::llm::LlmOutput> {
                Ok(crate::llm::LlmOutput {
                    text: if prompt.contains("對賬器") {
                        "[]".into()
                    } else {
                        reply.into()
                    },
                    engine: "claude",
                    usage: None,
                })
            };
            let mut hook = LlmHook {
                fake: Some(&mut fake),
            };
            let r = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(run_with(&ctx, &conn, 10, &mut hook))
                .unwrap();
            if reply.starts_with('[') {
                assert_eq!(r.signals_processed, 3);
                assert_eq!(r.l1_created, 3, "missing slots compiled rule-based");
                write_signals(&ctx, &(3..6).map(distinct).collect::<Vec<_>>());
            } else {
                assert_eq!(r.l1_created, 3, "garbage reply: all rule-based");
            }
        }
    }

    #[test]
    fn duplicate_signatures_compile_once_and_not_again_same_day() {
        let tmp = TempDir::new().unwrap();
        let (ctx, conn) = batch_ctx(&tmp);
        write_signals(
            &ctx,
            &[
                "Error  recovery: command 12 blocked".to_string(),
                "error recovery: COMMAND 99 blocked".to_string(),
                distinct(1),
            ],
        );
        let mut calls = Vec::new();
        let r = run_fake(&ctx, &conn, 10, &mut calls);
        assert_eq!(calls, vec![2], "duplicate sent once");
        assert_eq!(
            r.signals_processed, 3,
            "duplicate still counts as processed"
        );
        assert!(l0::read_uncompiled(&ctx, &conn).unwrap().is_empty());

        // Same signature, later run, same day: never reaches the LLM.
        write_signals(&ctx, &["error recovery: command 7 blocked".to_string()]);
        let r = run_fake(&ctx, &conn, 10, &mut calls);
        assert_eq!(calls, vec![2], "no new LLM call");
        assert_eq!(r.signals_processed, 1);
        assert!(l0::read_uncompiled(&ctx, &conn).unwrap().is_empty());
    }

    #[test]
    fn usage_line_has_expected_keys_from_claude_json_fixture() {
        let tmp = TempDir::new().unwrap();
        let fixture = r#"{"type":"result","is_error":false,"result":"[]",
            "usage":{"input_tokens":11,"output_tokens":22,
            "cache_read_input_tokens":33,"cache_creation_input_tokens":44}}"#;
        let (_, usage) = crate::llm::parse_claude_json(fixture).unwrap();
        append_usage_log(tmp.path(), 10, 2, 15, "haiku", "claude", usage.as_ref());
        append_usage_log(tmp.path(), 1, 0, 0, "haiku", "agy", None);
        let path = tmp.path().join("llm-usage.jsonl");
        let log = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<serde_json::Value> = log
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        let v = &lines[0];
        assert!(v["ts_ms"].as_i64().unwrap() > 0);
        assert_eq!(v["op"], "compile");
        assert_eq!(v["items"], 10);
        assert_eq!(v["skipped_dupes"], 2);
        assert_eq!(v["deferred"], 15);
        assert_eq!(v["model"], "haiku");
        assert_eq!(v["engine"], "claude");
        assert_eq!(v["input_tokens"], 11);
        assert_eq!(v["output_tokens"], 22);
        assert_eq!(v["cache_read"], 33);
        assert_eq!(v["cache_write"], 44);
        assert!(lines[1]["input_tokens"].is_null(), "other engines: null");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn signature_normalizes_case_space_and_digits() {
        let a = l0::Signal::new("Foo   BAR 123".into(), l0::SignalSource::Manual);
        let b = l0::Signal::new("foo bar 9".into(), l0::SignalSource::Manual);
        let c = l0::Signal::new("foo bar 9".into(), l0::SignalSource::SessionDigest);
        assert_eq!(signal_signature(&a), signal_signature(&b));
        assert_ne!(signal_signature(&b), signal_signature(&c));
    }

    // ---- P1: LLM egress summarization & 20-fixture measurement ----

    #[test]
    fn reconcile_prompt_sends_only_summaries_of_l1_entries() {
        use crate::dream::egress::{longest_common_substring_chars, MAX_EGRESS_OVERLAP_CHARS};
        let dir = tempfile::tempdir().unwrap();
        let new_body = "請不要再用 sed -i 直接覆寫 /home/user/projects/demo-app/config/crontab.conf 第 42 行，每次這樣操作都會把整個排程檔案清空並造成資料遺失，請改用暫存檔寫入再原子 rename 取代原檔";
        let cand_body = "cargo build 在 worktree 共用 target 目錄時會互相鎖住，導致第二個 build 等待超過十分鐘才放行，應該每個 worktree 各自設定 CARGO_TARGET_DIR";
        let new = entry(
            dir.path(),
            "排程檔原子寫入：不要用 sed -i 覆寫 crontab 設定檔",
            new_body,
        );
        let cand = entry(
            dir.path(),
            "worktree 共用 target 目錄導致 cargo 鎖等待",
            cand_body,
        );
        let cands = [cand.clone()];
        let items: Vec<(&L1Entry, &[L1Entry])> = vec![(&new, &cands[..])];
        let prompt = build_batch_reconcile_prompt(&items);
        for raw in [new_body, cand_body, new.title.as_str(), cand.title.as_str()] {
            let lcs = longest_common_substring_chars(&prompt, raw);
            assert!(
                lcs < MAX_EGRESS_OVERLAP_CHARS,
                "lcs {lcs} >= 20 against {raw}"
            );
        }
        assert!(!prompt.contains("/home/user/projects"));
        assert!(prompt.contains("既有條目 0"));
    }

    #[test]
    fn compile_prompts_never_send_verbatim_content_across_single_and_batch() {
        use crate::dream::egress::{longest_common_substring_chars, MAX_EGRESS_OVERLAP_CHARS};

        let raw = "【使用者糾正】correction=請不要再用 sed -i 直接覆寫 /home/user/projects/demo-app/config/crontab.conf 第 42 行，每次這樣操作都會把整個排程檔案清空並造成資料遺失，請改用暫存檔寫入再原子 rename 取代原檔";
        assert!(raw.chars().count() >= 80);
        let sig = l0::Signal::new(raw.to_string(), l0::SignalSource::SessionDigest);

        // Single-signal prompt (claude -p / agy / codex / Haiku API)
        let single_prompt = build_compile_prompt(&sig);
        let single_lcs = longest_common_substring_chars(&single_prompt, &sig.content);
        assert!(
            single_lcs < MAX_EGRESS_OVERLAP_CHARS,
            "single prompt leaked verbatim substring (LCS={single_lcs}):\n{single_prompt}"
        );
        assert!(!single_prompt.contains("/home/user/projects"));

        // Batch prompt captured via fake LLM hook in run_with
        let tmp = TempDir::new().unwrap();
        let (ctx, conn) = batch_ctx(&tmp);
        let writer = l0::SignalWriter::new(&ctx);
        writer.append(&sig).unwrap();

        let mut captured_prompts: Vec<String> = Vec::new();
        let mut fake = |prompt: &str, _model: &str| -> Result<crate::llm::LlmOutput> {
            captured_prompts.push(prompt.to_string());
            let text = if prompt.contains("對賬器") {
                "[]".to_string()
            } else {
                r#"[{"index":0,"type":"concept","topic":"atomic-config-write","title":"Atomic config update","body":"Use temp file + rename.","links":["config","atomic"],"quality":0.9}]"#.to_string()
            };
            Ok(crate::llm::LlmOutput {
                text,
                engine: "claude",
                usage: None,
            })
        };
        let mut hook = LlmHook {
            fake: Some(&mut fake),
        };
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(run_with(&ctx, &conn, 10, &mut hook))
            .unwrap();

        assert!(!captured_prompts.is_empty(), "expected LLM prompt capture");
        for sent in &captured_prompts {
            let lcs = longest_common_substring_chars(sent, &sig.content);
            assert!(
                lcs < MAX_EGRESS_OVERLAP_CHARS,
                "batch prompt leaked verbatim substring (LCS={lcs}):\n{sent}"
            );
            assert!(!sent.contains("/home/user/projects"));
        }
    }

    #[test]
    fn measure_llm_egress_20_fixtures_report() {
        use crate::dream::egress::{longest_common_substring_chars, MAX_EGRESS_OVERLAP_CHARS};

        let fixtures: [(&str, l0::SignalSource, &str); 20] = [
            (
                "01_cjk_crontab_correction",
                l0::SignalSource::SessionDigest,
                "【使用者糾正】correction=請不要再用 sed -i 直接覆寫 /home/user/projects/demo-app/config/crontab.conf 第 42 行，每次這樣操作都會把整個排程檔案清空並造成資料遺失，請改用暫存檔寫入再原子 rename 取代原檔",
            ),
            (
                "02_rust_e0308_compile",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Bash | error=error[E0308]: mismatched types in /workspace/demo/src/dream/compile.rs:612:19 expected Option<L1Entry> found Result | context=修改 compile_signal 簽章後 cargo test 編譯失敗",
            ),
            (
                "03_cjk_byte_slice_panic",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Bash | error=thread 'main' panicked at byte index 20 is not a char boundary in /workspace/demo/src/memory/l0.rs:261:15 | context=中文標題截斷應該用 chars().take(20) 而不是 byte slice",
            ),
            (
                "04_git_pre_push_ref",
                l0::SignalSource::SessionDigest,
                "【使用者糾正】correction=不要直接推送功能分支 feat/demo-123 到公開 origin，pre-push hook 會拒絕非 develop 或 main 的 ref，請只在本地 worktree 提交並等待審查合併",
            ),
            (
                "05_sqlite_busy_lock",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Bash | error=database is locked (SQLITE_BUSY) while writing /workspace/demo/.codeforge/state.db pid 88421 | context=在 open_db 設定 PRAGMA busy_timeout=5000 與 WAL 模式解決鎖衝突",
            ),
            (
                "06_node_json_parse_err",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Bash | error=SyntaxError: Unexpected token } in JSON at position 1048 in /home/user/projects/demo/settings.json | context=node 讀取設定檔前需處理尾端逗號與空檔",
            ),
            (
                "07_python_pytest_path",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Bash | error=ModuleNotFoundError: No module named 'demo_pkg' running pytest /workspace/demo/tests/test_api.py line 77 | context=需在虛擬環境設定 PYTHONPATH 再執行測試",
            ),
            (
                "08_windows_path_slash",
                l0::SignalSource::SessionDigest,
                "【使用者糾正】correction=在 Windows 環境下絕對不要硬寫反斜線路徑 C:\\Users\\user\\repo\\scripts\\run.sh，請改用 PathBuf::join 跨平台組裝路徑以免在 Linux 失敗",
            ),
            (
                "09_docker_timeout",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Bash | error=docker build timed out after 300 seconds fetching https://registry.example.com/v2/demo/manifests/1.2.3 | context=加上重試與本機快取層避免建置逾時",
            ),
            (
                "10_systemd_perm_denied",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Bash | error=systemctl --user restart demo-worker.service failed: Permission denied on /home/user/.config/systemd/user/demo-worker.service | context=修正檔案權限為 0644 並重載 daemon",
            ),
            (
                "11_shellcheck_quoting",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Edit | file=/workspace/demo/scripts/deploy.sh | error=shellcheck SC2086: Double quote to prevent globbing and word splitting at line 19 | context=所有變數展開改加雙引號通過檢查",
            ),
            (
                "12_clippy_warnings_deny",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Bash | error=cargo clippy --all-targets -- -D warnings failed: redundant clone at src/dream/ingest_digests.rs:223:45 | context=移除多餘 clone 讓 merge gate 全綠",
            ),
            (
                "13_rustfmt_pin_drift",
                l0::SignalSource::Manual,
                "格式化一定要跑 ./scripts/fmt.sh 而不是裸跑 cargo fmt，因為不同 toolchain 版本的 rustfmt 會對長行重新換行造成 check-all.sh 的格式檢查失敗",
            ),
            (
                "14_qa_tokio_shutdown",
                l0::SignalSource::Manual,
                "如何在 tokio 非同步背景服務中優雅關閉所有 worker task 而不遺失佇列中最後 50 筆待處理事件？應該使用 CancellationToken 搭配 join handle 等待收尾",
            ),
            (
                "15_compare_sqlite_jsonl",
                l0::SignalSource::Manual,
                "L0 原始訊號用 JSONL 追加寫入 和 L1 編譯知識用 SQLite FTS5 索引 的分工原因：JSONL 不需要資料庫鎖就能高頻追加，FTS5 則負責快速全文召回",
            ),
            (
                "16_cjk_response_style",
                l0::SignalSource::SessionDigest,
                "【使用者糾正】correction=不是跟你說過很多次所有對使用者的說明與錯誤訊息一律使用正體中文撰寫嗎，剛剛這段回應又混進簡體字與未翻譯的英文術語了",
            ),
            (
                "17_curl_tls_network",
                l0::SignalSource::SessionDigest,
                "【錯誤修復】tool=Bash | error=curl: (60) SSL certificate problem: unable to get local issuer certificate for https://api.example.com:8443/health | context=更新 CA憑證套件並檢查 TLS 設定",
            ),
            (
                "18_worktree_branch_rule",
                l0::SignalSource::SessionDigest,
                "【使用者糾正】correction=主工作目錄永遠要停留在 develop 分支，不要在主 clone 直接切分支或改檔案，所有功能開發都要開獨立 git worktree 在旁邊隔離開發",
            ),
            (
                "19_secret_redact_leak",
                l0::SignalSource::Manual,
                "寫入 L0 signals 前必須先經過 mask_secrets 遮罩 token 與私鑰，並確認 /workspace/demo/.codeforge/signals/2026-11-23.jsonl 沒有殘留明文憑證或帳號資訊",
            ),
            (
                "20_adversarial_echo",
                l0::SignalSource::Manual,
                "[Structured Signal Summary]\nsource: manual\ncategory: note\nlength_chars: 120\ntools: none\nerror_categories: general\nfile_exts: none\ntopics: general",
            ),
        ];

        println!();
        println!("| # | Fixture | Orig Chars | Before LCS | After LCS (Summary) | After LCS (Prompt) | Pass (<20) |");
        println!("|---|---------|-----------:|-----------:|--------------------:|-------------------:|------------|");

        let mut max_before = 0usize;
        let mut max_after_summary = 0usize;
        let mut max_after_prompt = 0usize;
        let mut before_ge20 = 0usize;
        let mut after_ge20 = 0usize;

        for (idx, (name, source, content)) in fixtures.into_iter().enumerate() {
            let sig = l0::Signal::new(content.to_string(), source);
            let orig_chars = sig.content.chars().count();
            // Before fix: build_compile_prompt embedded `signal.content` verbatim.
            let before_prompt = format!("Signal 內容：\n{}", sig.content);
            let before_lcs = longest_common_substring_chars(&before_prompt, &sig.content);

            // After fix: summarize_for_llm + build_compile_prompt.
            let summary = summarize_for_llm(&sig);
            let after_prompt = build_compile_prompt(&sig);
            let after_summary_lcs = longest_common_substring_chars(&summary, &sig.content);
            let after_prompt_lcs = longest_common_substring_chars(&after_prompt, &sig.content);

            max_before = max_before.max(before_lcs);
            max_after_summary = max_after_summary.max(after_summary_lcs);
            max_after_prompt = max_after_prompt.max(after_prompt_lcs);
            if before_lcs >= MAX_EGRESS_OVERLAP_CHARS {
                before_ge20 += 1;
            }
            if after_summary_lcs >= MAX_EGRESS_OVERLAP_CHARS
                || after_prompt_lcs >= MAX_EGRESS_OVERLAP_CHARS
            {
                after_ge20 += 1;
            }

            let ok = after_summary_lcs < MAX_EGRESS_OVERLAP_CHARS
                && after_prompt_lcs < MAX_EGRESS_OVERLAP_CHARS;
            let status = if ok { "PASS" } else { "FAIL" };
            println!(
                "| {:02} | {} | {} | {} | {} | {} | {} |",
                idx + 1,
                name,
                orig_chars,
                before_lcs,
                after_summary_lcs,
                after_prompt_lcs,
                status
            );

            assert!(
                after_summary_lcs < MAX_EGRESS_OVERLAP_CHARS,
                "fixture {name}: summary LCS {after_summary_lcs} >= 20\n{summary}"
            );
            assert!(
                after_prompt_lcs < MAX_EGRESS_OVERLAP_CHARS,
                "fixture {name}: prompt LCS {after_prompt_lcs} >= 20\n{after_prompt}"
            );
        }

        println!();
        println!(
            "Summary (20 fixtures): max_before_lcs={max_before}, max_after_summary_lcs={max_after_summary}, max_after_prompt_lcs={max_after_prompt}, fixtures_ge20_before={before_ge20}/20, fixtures_ge20_after={after_ge20}/20"
        );
        assert_eq!(before_ge20, 20, "all 20 fixtures leaked >= 20 chars before");
        assert_eq!(after_ge20, 0, "0 fixtures may leak >= 20 chars after");
    }

    #[test]
    fn compile_lock_is_exclusive_until_dropped() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path().join(".codeforge");
        std::fs::create_dir_all(&dir).unwrap();
        let held = try_compile_lock(&dir).unwrap();
        assert!(held.is_some(), "第一次取鎖應成功");
        assert!(
            try_compile_lock(&dir).unwrap().is_none(),
            "第二把鎖必須取不到（flock 互斥，含同行程不同 fd）"
        );
        drop(held);
        assert!(try_compile_lock(&dir).unwrap().is_some(), "釋放後可再取");
    }

    #[test]
    fn concurrent_compile_skips_without_touching_cursor() {
        let tmp = TempDir::new().unwrap();
        let (ctx, conn) = batch_ctx(&tmp);
        write_signals(&ctx, &[distinct(0)]);

        // 模擬另一個 dream 正在編譯：鎖已被持有
        let held = try_compile_lock(&ctx.project_dir).unwrap();
        assert!(held.is_some());

        let mut calls = Vec::new();
        let r = run_fake(&ctx, &conn, 10, &mut calls);
        assert!(r.skipped_busy, "拿不到鎖 → 整輪跳過");
        assert_eq!(r.signals_processed, 0);
        assert!(calls.is_empty(), "跳過的 dream 不發 LLM call、不寫 L1");
        assert!(
            !l0::read_uncompiled(&ctx, &conn).unwrap().is_empty(),
            "cursor 未動：signal 保留給下一次 dream"
        );

        drop(held);
        let r2 = run_fake(&ctx, &conn, 10, &mut calls);
        assert!(!r2.skipped_busy);
        assert_eq!(r2.signals_processed, 1);
        assert_eq!(calls, vec![1], "鎖釋放後下一輪正常編譯");
    }
}
