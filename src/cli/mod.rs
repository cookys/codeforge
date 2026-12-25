use anyhow::Result;
use clap::{Parser, Subcommand};

mod adopt;
mod attach;
mod bootstrap;
mod commentary;
mod craft;
mod daemon;
pub mod doctor;
mod dream;
mod emit;
pub mod hook;
mod ingest;
mod init;
mod install;
mod inventory;
mod learn;
mod lessons;
mod mnemos_cli;
mod pet;
mod recall;
mod search;
mod selfupdate;
mod ship;
mod snapshot;
pub(crate) mod proc_start;
pub(crate) mod statusline;
mod strategy;
mod subagent_statusline;
mod tui;
mod usage;
mod use_item;
mod world;

#[derive(Parser)]
#[command(name = "codeforge", version, about = "Claude Code power-user toolkit")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// 初始化 .codeforge/ 目錄結構
    Init,
    /// 將 codeforge 寫進 ~/.claude/settings.json（statusLine + 可選 hooks）
    Install {
        /// 安裝 global hooks：emit-session、session-digest、SessionStart recall 注入（memory context）、SessionEnd 記憶 pipeline（dream → ship）
        #[arg(long)]
        hooks: bool,
        /// 同時安裝 statusLine 與 hooks（等同 --hooks 加 statusLine 預設）
        #[arg(long)]
        all: bool,
        /// 額外安裝 subagentStatusLine（讀取子代理任務清單、寫 live context tasks 檔）；opt-in，不改變預設安裝行為
        #[arg(long)]
        subagent_statusline: bool,
        /// 安裝 codeforge-clone-only dev hooks（2 個：check-improvements SessionStart、check-dev-flow PreToolUse）到 $CWD/.claude/settings.json；只能在 codeforge clone 內執行
        #[arg(long)]
        project_hooks: bool,
        /// 印出將要套用的 settings.json 內容與 extraction 計畫，不做任何寫入
        #[arg(long)]
        dry_run: bool,
        /// 清掉 hooks 內所有 entries（包含非 codeforge）再寫入 codeforge 的條目；需搭配 --yes
        #[arg(long)]
        force: bool,
        /// 覆蓋其他程式設定的 statusLine／subagentStatusLine，只換這兩個欄位、不動任何 hook（--force 則會清掉所有 hook）
        #[arg(long, conflicts_with = "project_hooks")]
        replace_statusline: bool,
        /// 跳過 --force 的確認提示
        #[arg(long)]
        yes: bool,
        /// 覆蓋 settings.json 路徑（預設 ~/.claude/settings.json 或 $CWD/.claude/settings.json for --project-hooks）
        #[arg(long, value_name = "PATH")]
        settings_path: Option<std::path::PathBuf>,
        /// 安靜模式：不輸出 stdout（exit code 仍會反映結果）
        #[arg(long)]
        quiet: bool,
        /// 保留 session transcript 的天數（cleanupPeriodDays）。共用的 settings.json（symlink 或在 git 版控中）只有加這個旗標才會寫入
        #[arg(long, value_name = "DAYS", value_parser = clap::value_parser!(u64).range(1..), conflicts_with = "project_hooks")]
        cleanup_period_days: Option<u64>,
    },
    /// 執行 codeforge 內建的 hook 腳本（供 settings.json 呼叫；不帶本機路徑與版號）
    Hook {
        /// hook 名稱：emit-session 或 session-digest
        name: String,
        /// 原樣傳給腳本的參數
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// 從最新 GitHub release 原地更新 codeforge 二進位（B20）
    SelfUpdate {
        /// 只檢查有沒有新版，不下載/替換
        #[arg(long)]
        check: bool,
        /// 安靜模式：不輸出 stdout（exit code 仍會反映結果）
        #[arg(long)]
        quiet: bool,
    },
    /// 一鍵多機部署：install --all + fmt pin toolchain + Mnemos opt-in 狀態（B14）
    Bootstrap {
        /// 預覽三步計畫，不做任何寫入
        #[arg(long)]
        dry_run: bool,
        /// 安靜模式：不輸出 stdout（exit code 仍會反映結果）
        #[arg(long)]
        quiet: bool,
        /// 保留 session transcript 的天數（cleanupPeriodDays）。共用的 settings.json（symlink 或在 git 版控中）只有加這個旗標才會寫入
        #[arg(long, value_name = "DAYS", value_parser = clap::value_parser!(u64).range(1..))]
        cleanup_period_days: Option<u64>,
    },
    /// 移除 codeforge 寫入的 settings.json 條目與 hooks scripts
    Uninstall {
        /// 只移除 statusLine（若指向 current_exe）
        #[arg(long)]
        statusline: bool,
        /// 只移除 hooks 與 extracted scripts
        #[arg(long)]
        hooks: bool,
        /// 覆蓋 settings.json 路徑
        #[arg(long, value_name = "PATH")]
        settings_path: Option<std::path::PathBuf>,
        /// 安靜模式
        #[arg(long)]
        quiet: bool,
    },
    /// 手動新增知識條目
    Learn {
        /// 知識內容（省略時從 stdin 讀取）
        text: Option<String>,
        /// 從剪貼簿讀取
        #[arg(long)]
        paste: bool,
        /// 從檔案讀取
        #[arg(long, value_name = "FILE")]
        file: Option<std::path::PathBuf>,
    },
    /// 知識管線段 1：本席 L0 的候選教訓（受限詞彙＋證據指標，不輸出原文）
    Lessons {
        #[command(subcommand)]
        cmd: LessonsCmd,
    },
    /// 搜尋記憶知識庫
    Memory {
        #[command(subcommand)]
        action: MemoryAction,
    },
    /// 執行 Dream cycle（compile/lint/dedup/absorb/decay/track）
    Dream {
        /// 只跑特定操作（compile/lint/dedup/absorb/decay/track）
        #[arg(long)]
        only: Option<String>,
        /// 靜默模式（session-end hook 使用，不輸出任何文字）
        #[arg(long)]
        quiet: bool,
        /// Dry-run 預覽：印出會 ingest 的 signal + 會編出的 L1，不寫 L0、不刪 digest、不產 L1
        #[arg(long)]
        dry_run: bool,
        /// 只計數稽核：輸出 L0 裡 absorbed 列的跨專案與無 slug 舊列數量（不印內容與路徑）
        #[arg(long)]
        audit: bool,
    },
    /// 批量匯入知識來源（web chat export、markdown 檔）
    Ingest {
        /// 匯入檔案路徑
        path: std::path::PathBuf,
        /// 來源類型（claude/chatgpt/markdown/auto）
        #[arg(long, default_value = "auto")]
        source: String,
    },
    /// 選擇村落與本命寵物
    Adopt,
    /// 查看寵物狀態
    Pet,
    /// 輸出 statusline（Claude Code 呼叫）
    Statusline,
    /// 讀一行 subagent 任務清單 JSON，寫 live context tasks 檔（Claude Code subagentStatusLine hook 呼叫）；不印任何東西，解析失敗也 exit 0
    #[command(name = "subagent-statusline")]
    SubagentStatusline,
    /// 送一筆事件進 event_inbox（Claude Code hook 用）
    Emit {
        /// 事件名稱（如 session_start / file_saved / git_commit）
        event: Option<String>,
        /// 額外欄位，重複使用（--field sha=abc --field files=7）
        #[arg(short = 'f', long = "field", value_name = "KEY=VALUE")]
        fields: Vec<String>,
        /// 直接傳完整 JSON payload（與 event/fields 互斥）
        #[arg(long, conflicts_with_all = ["event", "fields"])]
        json: Option<String>,
    },
    /// 管理背景 daemon（tick loop）
    Daemon {
        #[command(subcommand)]
        action: DaemonAction,
    },
    /// 啟動 alt-screen TUI 面板（pet / local map / combat log）
    Tui,
    /// 在 tmux session 裡切出一個旁邊 pane 跑 TUI（需 `$TMUX`）
    Attach {
        /// Companion pane 寬度百分比（預設 30，範圍 20–70）
        #[arg(long)]
        size: Option<u16>,
    },
    /// 切換或查看戰鬥策略（aggressive / defensive / explorer / scholar）
    Strategy {
        /// 省略時顯示當前策略
        name: Option<String>,
    },
    /// Phase 3c AI Commentary — pet 垃圾話 / 感性評論系統
    Commentary {
        #[command(subcommand)]
        action: CommentaryAction,
    },
    /// 顯示世界地圖（5 村 + Nation 預留格；--refresh 重新掃描 L1）
    World {
        /// 重新掃描 L1 memory 更新 concept 分佈
        #[arg(long)]
        refresh: bool,
    },
    /// 印出可分享的 ASCII 月報卡（spec §3.6，本月戰績 + 世界地圖 + pet 身份）
    Snapshot {
        /// 自訂回顧天數（預設 30 天）
        #[arg(long)]
        days: Option<i64>,
    },
    /// 顯示 Inventory + 生效中 effects + 可用配方
    Inventory,
    /// 合成 item（`codeforge craft` 無參數會列出配方）
    Craft {
        /// 配方 / 產品名（大小寫不敏感；包含空白請用引號）
        name: Option<String>,
    },
    /// 使用 item 觸發主動效果（spec §3.5/§3.7）
    Use {
        /// Item 名稱（大小寫不敏感）
        name: String,
    },
    /// 把今日 L2 ledger digest 後送進 Mnemos（active-memory source）
    Ship {
        /// 指定日期 YYYY-MM-DD（預設今日 UTC）
        #[arg(long)]
        date: Option<String>,
        /// 印出完整 ledger envelope JSON，不送、不寫任何 state
        #[arg(long)]
        dry_run: bool,
        /// SessionEnd hook 模式：單次嘗試，失敗靜默落 ship-failed/，永不阻塞
        #[arg(long)]
        no_hook: bool,
        /// 只補送 ship-failed/ queue，不重新 digest 今日
        #[arg(long)]
        resend: bool,
    },
    /// Mnemos client：取 context 注入 / 回報 atom 引用（cite write-back）
    MnemosCli {
        #[command(subcommand)]
        action: MnemosCliAction,
    },
    /// 腦部健康診斷：即時 probe + 本地/央腦全維度報告 + next-step 建議
    Doctor,
    /// 用量：讀轉錄檔的數字欄位（增量）、寫 summary.json、印日 × model 表（API 等值估算）
    Usage {
        #[command(subcommand)]
        action: Option<UsageAction>,
        /// 顯示最近幾天（1–35）
        #[arg(long, default_value = "7")]
        days: u32,
        /// 分組：model、project 或 account
        #[arg(long, default_value = "model", value_parser = ["model", "project", "account"])]
        by: String,
        /// 輸出 JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum MnemosCliAction {
    /// 取相關 atom，格式化成 markdown（供 SessionStart 注入）
    Context {
        /// 查詢主題（省略時從 git branch + 近期 commit 推導）
        #[arg(long)]
        topic: Option<String>,
        /// 最多取幾筆（預設由 Mnemos 端決定，通常 5）
        #[arg(long)]
        max: Option<usize>,
        /// 最高敏感度層級（public/work/private，預設 public）
        #[arg(long)]
        max_sensitivity: Option<String>,
        /// 附 top-3 相關 theme summary（粗粒度上下文，排在 atoms 前；舊 server 無此欄則靜默略過）
        #[arg(long)]
        with_themes: bool,
        /// SessionStart hook 模式（fleet recall 下行）：未 opt-in 則乾淨 no-op；空/錯不注入空區塊
        #[arg(long)]
        hook: bool,
    },
    /// 回報某 atom 被引用（POST cite，bump citation_count）
    Cite {
        /// 被引用的 atom id
        atom_id: String,
        /// 引用到的字串片段（省略時用 atom_id）
        #[arg(long)]
        matched_text: Option<String>,
    },
    /// SessionEnd 啟發式：掃 transcript 比對 atom 標題 → 對命中者觸發 cite
    CiteDetect {
        /// transcript 檔路徑（Claude session jsonl 或純文字）
        transcript: std::path::PathBuf,
        /// 候選 atom 的查詢主題（省略時推導）
        #[arg(long)]
        topic: Option<String>,
        /// 取多少候選 atom 做比對（預設 20）
        #[arg(long)]
        max: Option<usize>,
    },
    /// 前景探測 Mnemos /health（spec §7.4）
    Probe {
        /// 印 stderr 詳情、不寫 liveness 快取（供手動 debug）
        #[arg(long)]
        verbose: bool,
    },
}

#[derive(Subcommand)]
pub enum UsageAction {
    /// 只收集並寫 summary.json（hook 用）
    Collect {
        /// 不印 stdout
        #[arg(long)]
        quiet: bool,
        /// 額外收集的 Claude 設定目錄（絕對路徑，可重複；之後自動重掃）
        #[arg(long = "claude-dir", value_name = "PATH")]
        claude_dirs: Vec<std::path::PathBuf>,
        /// 只重探一個帳號（需與 --alias 一起給）：該 harness 強制探測一次（忽略 10 分鐘快取），其他網路
        /// fetcher 只讀快取、不 spawn、不連網
        #[arg(
            long,
            value_name = "HARNESS",
            value_parser = clap::value_parser!(usage::CollectHarness),
            requires = "alias"
        )]
        harness: Option<usage::CollectHarness>,
        /// 要重探的別名（需與 --harness 一起給）
        #[arg(long, value_name = "ALIAS", requires = "harness")]
        alias: Option<String>,
    },
    /// 收集、寫 summary.json，驗證後以 `fleet upload` 上傳，印出 blob sha
    Push,
    /// 印出 push 會上傳的 bytes（驗證後拿掉各帳號的 email 與 name，不連線），供 hangar 用 ssh 收集
    Export {
        /// 改印每小時（UTC）每帳號每模型的 token 列（codeforge.usage-hourly/1），不印 summary
        #[arg(long, conflicts_with = "sessions")]
        hourly: bool,
        /// 改印每 session 每帳號每模型的 Claude token 列（codeforge.usage-sessions/1），不印 summary
        #[arg(long, conflicts_with = "hourly")]
        sessions: bool,
    },
    /// 匯入 trinity 自報配額（trinity-usage/1：observed_at、pct、resets_at，一行一個 JSON）
    TrinityImport {
        /// 配額檔路徑；`-` 表示從標準輸入讀
        #[arg(value_name = "FILE", allow_hyphen_values = true)]
        file: String,
    },
    /// 配額檢視：讀 autopilot 的配額 mirror 並畫出每個帳號（只讀，不探測、不連網）
    Accounts {
        /// 輸出解讀後的清單（JSON）
        #[arg(long)]
        json: bool,
    },
    /// usage.v1 配額池（fleet 唯讀端點；環境變數 CODEFORGE_USAGE_V1 未設就是關）
    Pools {
        /// 印解讀後的 JSON
        #[arg(long)]
        json: bool,
    },
    /// 全帳號配額表：合併資料夾裡各主機的 usage-summary，標出會浪費／會不夠（估）
    Fleet {
        /// 資料夾：每台主機一個 `*.json`（codeforge.usage-summary/1），檔名（不含副檔名）就是主機標籤
        /// 省略時用環境變數 CODEFORGE_FLEET_USAGE_DIR
        #[arg(long)]
        dir: Option<std::path::PathBuf>,
        /// 印 JSON（codeforge.fleet-quota/1）而不是表
        #[arg(long)]
        json: bool,
        /// 同時把 JSON 寫到這個檔（暫存檔＋rename，原子替換）
        #[arg(long)]
        out: Option<std::path::PathBuf>,
        /// 週視窗用量目標：重置前不到這個比例就算會浪費
        #[arg(long, default_value_t = crate::usage::fleet_quota::DEFAULT_USE_TARGET)]
        use_target: f64,
    },
    /// 帳號顯示名：statusline、全帳號表、全部帳號分頁都用這個名字（存在 ~/.config/codeforge/accounts.toml）
    Alias {
        #[command(subcommand)]
        action: AliasAction,
    },
    /// 備註：在全帳號表與全部帳號分頁的列尾顯示（只存在本機 ~/.config/codeforge/accounts.toml，不上傳）
    Note {
        #[command(subcommand)]
        action: NoteAction,
    },
    /// 訂閱方案（pro、max5x、max20x、team、enterprise、api）：顯示在全帳號表與全部帳號分頁（只存在本機 ~/.config/codeforge/accounts.toml，不上傳）
    Plan {
        #[command(subcommand)]
        action: PlanAction,
    },
}

#[derive(Subcommand)]
pub enum PlanAction {
    /// 設定方案：`set <provider 或帳號> <方案>`（provider 套用到該 provider 的每一列；帳號的方案優先）
    Set {
        /// provider 名（小寫，如 codex），或帳號的 email／`alias list` 顯示的名字
        target: String,
        /// pro、max5x、max20x、team、enterprise、api（5x、20x 是 max5x、max20x 的簡寫）
        plan: String,
    },
    /// 清除方案
    Clear {
        /// provider 名，或帳號的 email／顯示名
        target: String,
    },
}

#[derive(Subcommand)]
pub enum NoteAction {
    /// 設定備註：`set <provider 或帳號> <文字>`（provider 如 kimi，套用到該 provider 的每一列；帳號的備註優先）
    Set {
        /// provider 名（小寫，如 kimi、codex），或帳號的 email／`alias list` 顯示的名字
        target: String,
        /// 備註（最寬 40 欄，不能有 @）
        text: String,
        /// 為「沒有任何資料」的帳號記一筆備註：target 就是它的名字（不可是 email、acct-／codex- key，也不可是已有的帳號名或 provider）
        #[arg(long)]
        new: bool,
        /// 每週重置規則（operator 提供，低可信度）：`<星期>@<HH:MM><±HH:MM>`，星期為 mon tue wed thu fri sat sun，例如 fri@17:00+08:00；`usage fleet` 會算出下一次重置
        #[arg(long, conflicts_with_all = ["reset_monthly", "reset_at"])]
        reset_weekly: Option<String>,
        /// 每月重置規則：`<日>@<HH:MM><±HH:MM>`，日為 1 到 31（不補 0），例如 17@00:00+08:00；該月沒有這一天就在月底重置
        #[arg(long, conflicts_with = "reset_at")]
        reset_monthly: Option<String>,
        /// 一次性重置時間（RFC 3339）：`YYYY-MM-DDTHH:MM:SS±HH:MM` 或結尾 Z，例如 2026-11-21T00:00:00+08:00；過了就不再顯示倒數
        #[arg(long)]
        reset_at: Option<String>,
    },
    /// 只設重置規則（該 target 已有備註，或是已知的帳號／provider）：`reset <target> <規則>`
    Reset {
        /// provider 名、有備註的名字，或帳號的 email／顯示名
        target: String,
        /// 每週 fri@17:00+08:00、每月 17@00:00+08:00，或一次性 2026-11-21T00:00:00+08:00
        rule: String,
    },
    /// 清除備註與重置規則
    Clear {
        /// provider 名，或帳號的 email／顯示名
        target: String,
    },
}

#[derive(Subcommand)]
pub enum AliasAction {
    /// 列出每個帳號的顯示名、org、email
    List,
    /// 設定顯示名：`set <email 或現在的顯示名> <新名字>`
    Set {
        /// 帳號的 email，或 `alias list` 顯示的名字
        who: String,
        /// 新名字（1 到 24 個字，不能有 @）
        name: String,
    },
}

#[derive(Subcommand)]
pub enum CommentaryAction {
    /// 啟用 commentary（settings.commentary_opt_in = 1）
    On,
    /// 關閉 commentary
    Off,
    /// 列出最近 N 條 commentary（預設 10）
    List {
        #[arg(short = 'n', long, default_value = "10")]
        n: u32,
    },
    /// 手動觸發一條 commentary（繞過 rate limit；用於驗證 pipeline）
    Test {
        /// 指定 kind（boss_kill/level_up/session_long/long_idle/zone_unlock/manual_test）
        /// 省略時預設 manual_test
        kind: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum DaemonAction {
    /// 前景啟動 daemon（systemd 建議用此；手動使用請搭配 nohup/tmux）
    Start,
    /// 發 SIGTERM 終止目前執行中的 daemon
    Stop,
    /// 顯示 daemon 狀態（pid / last_tick / pending events）
    Status,
    /// 安裝 systemd user unit 到 ~/.config/systemd/user/
    Install,
}

#[derive(Subcommand)]
pub enum LessonsCmd {
    /// 候選教訓串流（唯讀本席 L0；受限詞彙欄位＋證據指標，無原文）
    Candidates {
        /// 輸出 JSON 陣列（唯一輸出形式；供段 2 的 distill-scan 消費）
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum MemoryAction {
    /// 全文搜尋知識庫
    Search {
        query: String,
        #[arg(long, default_value = "10")]
        limit: usize,
    },
    /// 顯示記憶系統狀態
    Status,
    /// 本地知識 recall：ranked lean index（供 SessionStart 注入；對稱於 mnemos-cli context，免 mnemos）
    Context {
        /// lean index token 預算（約值，超出截斷）
        #[arg(long, default_value_t = crate::memory::recall::DEFAULT_MAX_TOKENS)]
        max_tokens: usize,
        /// SessionStart hook 模式：輸出 additionalContext JSON（無 active L1 則不輸出）
        #[arg(long)]
        hook: bool,
    },
    /// 把 ranked L1 index 投影到 .codeforge/projections/AGENTS.md（供非 Claude agent 讀，B7）
    Project,
}

pub fn run(cli: Cli) -> Result<()> {
    // A hook runs inside Claude Code on every session event: answer before loading
    // anything else, and turn every forwarder failure into exit 1 (never 2, which
    // Claude Code treats as blocking).
    if let Commands::Hook { name, args } = &cli.command {
        let code = hook::run(name, args).unwrap_or_else(|e| {
            eprintln!("{e:#}");
            1
        });
        std::process::exit(code);
    }

    let ctx = crate::db::Context::load()?;

    match cli.command {
        Commands::Init => init::run(&ctx),
        Commands::Install {
            hooks,
            all,
            subagent_statusline,
            project_hooks,
            dry_run,
            force,
            replace_statusline,
            yes,
            settings_path,
            quiet,
            cleanup_period_days,
        } => install::run(install::InstallOpts {
            hooks,
            all,
            subagent_statusline,
            project_hooks,
            dry_run,
            force,
            replace_statusline,
            yes,
            settings_path,
            quiet,
            cleanup_period_days,
        }),
        Commands::Uninstall {
            statusline,
            hooks,
            settings_path,
            quiet,
        } => install::run_uninstall(install::UninstallOpts {
            statusline,
            hooks,
            settings_path,
            quiet,
        }),
        Commands::Hook { .. } => unreachable!("handled before Context::load"),
        Commands::SelfUpdate { check, quiet } => {
            selfupdate::run(selfupdate::SelfUpdateOpts { check, quiet })
        }
        Commands::Bootstrap {
            dry_run,
            quiet,
            cleanup_period_days,
        } => bootstrap::run(bootstrap::BootstrapOpts {
            dry_run,
            quiet,
            cleanup_period_days,
        }),
        Commands::Learn { text, paste, file } => learn::run(&ctx, text, paste, file),
        Commands::Lessons { cmd } => match cmd {
            LessonsCmd::Candidates { json } => lessons::run(&ctx, json),
        },
        Commands::Memory { action } => match action {
            MemoryAction::Search { query, limit } => search::run(&ctx, &query, limit),
            MemoryAction::Status => search::status(&ctx),
            MemoryAction::Context { max_tokens, hook } => recall::run(&ctx, max_tokens, hook),
            MemoryAction::Project => recall::run_project(&ctx),
        },
        Commands::Dream {
            only,
            quiet,
            dry_run,
            audit,
        } => dream::run(&ctx, only.as_deref(), quiet, dry_run, audit),
        Commands::Ingest { path, source } => ingest::run(&ctx, &path, &source),
        Commands::Adopt => adopt::run(&ctx),
        Commands::Pet => pet::run(&ctx),
        Commands::Statusline => statusline::run(&ctx),
        Commands::SubagentStatusline => subagent_statusline::run(),
        Commands::Emit {
            event,
            fields,
            json,
        } => emit::run(&ctx, event, fields, json),
        Commands::Daemon { action } => daemon::run(
            &ctx,
            match action {
                DaemonAction::Start => daemon::DaemonCmd::Start,
                DaemonAction::Stop => daemon::DaemonCmd::Stop,
                DaemonAction::Status => daemon::DaemonCmd::Status,
                DaemonAction::Install => daemon::DaemonCmd::Install,
            },
        ),
        Commands::Tui => tui::run(&ctx),
        Commands::Attach { size } => attach::run(size),
        Commands::Strategy { name } => strategy::run(&ctx, name.as_deref()),
        Commands::Commentary { action } => commentary::run(
            &ctx,
            match action {
                CommentaryAction::On => commentary::CommentaryCmd::On,
                CommentaryAction::Off => commentary::CommentaryCmd::Off,
                CommentaryAction::List { n } => commentary::CommentaryCmd::List { n },
                CommentaryAction::Test { kind } => commentary::CommentaryCmd::Test { kind },
            },
        ),
        Commands::World { refresh } => world::run(&ctx, refresh),
        Commands::Snapshot { days } => snapshot::run(&ctx, days),
        Commands::Inventory => inventory::run(&ctx),
        Commands::Craft { name } => craft::run(&ctx, name),
        Commands::Use { name } => use_item::run(&ctx, name),
        Commands::Ship {
            date,
            dry_run,
            no_hook,
            resend,
        } => ship::run(
            &ctx,
            ship::ShipOpts {
                date,
                dry_run,
                no_hook,
                resend,
            },
        ),
        Commands::Doctor => doctor::run(&ctx),
        Commands::Usage {
            action,
            days,
            by,
            json,
        } => usage::run(match action {
            Some(UsageAction::Collect {
                quiet,
                claude_dirs,
                harness,
                alias,
            }) => {
                // clap 的 requires 已保證兩者同給或同缺
                let probe = match (harness, alias) {
                    (Some(harness), Some(alias)) => Some((harness, alias)),
                    _ => None,
                };
                usage::Action::Collect {
                    quiet,
                    claude_dirs,
                    probe,
                }
            }
            Some(UsageAction::Push) => usage::Action::Push,
            Some(UsageAction::Export { hourly, sessions }) => {
                usage::Action::Export { hourly, sessions }
            }
            Some(UsageAction::TrinityImport { file }) => usage::Action::TrinityImport { file },
            Some(UsageAction::Accounts { json }) => usage::Action::Accounts { json },
            Some(UsageAction::Pools { json }) => usage::Action::Pools { json },
            Some(UsageAction::Fleet {
                dir,
                json,
                out,
                use_target,
            }) => usage::Action::Fleet {
                dir,
                json,
                out,
                use_target,
            },
            Some(UsageAction::Alias { action }) => match action {
                AliasAction::List => usage::Action::AliasList,
                AliasAction::Set { who, name } => usage::Action::AliasSet { who, name },
            },
            Some(UsageAction::Plan { action }) => match action {
                PlanAction::Set { target, plan } => usage::Action::PlanSet { target, plan },
                PlanAction::Clear { target } => usage::Action::PlanClear { target },
            },
            Some(UsageAction::Note { action }) => match action {
                NoteAction::Set {
                    target,
                    text,
                    new,
                    reset_weekly,
                    reset_monthly,
                    reset_at,
                } => {
                    use crate::usage::reset_rule::Kind;
                    let reset = reset_weekly
                        .map(|r| (Kind::Weekly, r))
                        .or(reset_monthly.map(|r| (Kind::Monthly, r)))
                        .or(reset_at.map(|r| (Kind::At, r)));
                    usage::Action::NoteSet {
                        target,
                        text,
                        new,
                        reset,
                    }
                }
                NoteAction::Reset { target, rule } => usage::Action::NoteReset { target, rule },
                NoteAction::Clear { target } => usage::Action::NoteClear { target },
            },
            None => usage::Action::Show { days, by, json },
        }),
        Commands::MnemosCli { action } => mnemos_cli::run(
            &ctx,
            match action {
                MnemosCliAction::Context {
                    topic,
                    max,
                    max_sensitivity,
                    with_themes,
                    hook,
                } => mnemos_cli::MnemosCliCmd::Context {
                    topic,
                    max,
                    max_sensitivity,
                    with_themes,
                    hook,
                },
                MnemosCliAction::Cite {
                    atom_id,
                    matched_text,
                } => mnemos_cli::MnemosCliCmd::Cite {
                    atom_id,
                    matched_text,
                },
                MnemosCliAction::CiteDetect {
                    transcript,
                    topic,
                    max,
                } => mnemos_cli::MnemosCliCmd::CiteDetect {
                    transcript,
                    topic,
                    max,
                },
                MnemosCliAction::Probe { verbose } => mnemos_cli::MnemosCliCmd::Probe { verbose },
            },
        ),
    }
}
