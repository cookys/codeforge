use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// L1 知識條目類型
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum L1Type {
    Concept,
    Connection,
    Qa,
}

impl L1Type {
    pub fn dir_name(&self) -> &str {
        match self {
            L1Type::Concept => "concepts",
            L1Type::Connection => "connections",
            L1Type::Qa => "qa",
        }
    }
}

/// L1 Markdown 檔案的 frontmatter
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct L1Frontmatter {
    #[serde(rename = "type")]
    pub kind: L1Type,
    pub topic: String,
    pub created: String,
    pub updated: String,
    pub sources: Vec<String>,     // L0 signal ids
    pub links: Vec<String>,       // wikilinks [[topic]]（至少 2 個）
    pub refs: usize,              // 被引用次數
    pub last_ref: Option<String>, // 最後被引用時間
    pub strength: f32,            // ACT-R activation（0.0–1.0）
    pub status: String,           // active | superseded | archived
    /// 來源純度：dev（本 repo coding 經驗）| session（session-digest）| absorbed（跨專案 memory）| ""（舊檔/未知）。
    /// ship 用來排除 absorbed，不讓跨專案 memory 污染 Mnemos 腦。`#[serde(default)]` 讓既有無此欄的檔相容。
    #[serde(default)]
    pub origin: String,
}

impl Default for L1Frontmatter {
    fn default() -> Self {
        let now = chrono::Utc::now().format("%Y-%m-%d").to_string();
        Self {
            kind: L1Type::Concept,
            topic: String::new(),
            created: now.clone(),
            updated: now,
            sources: vec![],
            links: vec![],
            refs: 0,
            last_ref: None,
            strength: 1.0,
            status: "active".to_string(),
            origin: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct L1Entry {
    pub frontmatter: L1Frontmatter,
    pub title: String,
    pub body: String,
    pub file_path: PathBuf,
}

impl L1Entry {
    /// 從 Markdown 檔案讀取
    pub fn from_file(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)?;
        Self::parse(&content, path.to_path_buf())
    }

    fn parse(content: &str, path: PathBuf) -> Result<Self> {
        // 解析 YAML frontmatter（---\n...\n---）
        let (frontmatter, body) = if let Some(rest) = content.strip_prefix("---\n") {
            if let Some(end) = rest.find("\n---\n") {
                let yaml = &rest[..end];
                let body = &rest[end + 5..];
                let fm: L1Frontmatter = serde_yaml::from_str(yaml)
                    .with_context(|| format!("frontmatter 解析失敗：{}", path.display()))?;
                (fm, body.to_string())
            } else {
                (L1Frontmatter::default(), content.to_string())
            }
        } else {
            (L1Frontmatter::default(), content.to_string())
        };

        // 從 body 第一行 # 標題提取 title
        let title = body
            .lines()
            .find(|l| l.starts_with("# "))
            .map(|l| l[2..].trim().to_string())
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            });

        Ok(Self {
            frontmatter,
            title,
            body,
            file_path: path,
        })
    }

    /// 寫入 Markdown 檔案
    pub fn save(&self) -> Result<()> {
        if let Some(parent) = self.file_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let yaml = serde_yaml::to_string(&self.frontmatter)?;
        let content = format!("---\n{}---\n\n{}", yaml, self.body);
        std::fs::write(&self.file_path, content)?;
        Ok(())
    }

    /// 產生檔案路徑（store/{type}/{slug}.md）
    pub fn path_for(store_dir: &Path, kind: &L1Type, slug: &str) -> PathBuf {
        store_dir.join(kind.dir_name()).join(format!("{}.md", slug))
    }

    /// 從 topic 生成 slug（去除特殊字元）
    pub fn slugify(topic: &str) -> String {
        topic
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-")
    }
}

/// 快取檔：store_dir 下的隱藏檔，記錄「上次逐檔解析出的 active 數」＋目錄指紋。
const COUNT_CACHE_FILE: &str = ".l1-count-cache.json";

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Eq)]
struct ActiveCountCache {
    /// 目錄指紋：每個 .md 的 (檔名, 大小, mtime 秒, mtime 奈秒) 排序後列表。
    /// 新增／刪除／改寫任一檔都會改變指紋，因此快取不可能比全掃舊。
    fingerprint: Vec<(String, u64, u64, u32)>,
    count: usize,
}

/// 計算 store/concepts/ 目錄中 status="active" 的 L1 條目數量。
/// 失敗（目錄不存在、解析錯誤）回 0，不傳播錯誤（statusline 熱路徑）。
/// 熱路徑優化：先做便宜的 stat 級指紋掃描，指紋與快取相符就跳過逐檔讀取＋解析
/// （dream 之間狀態列重複繪製是常態）。指紋不符才全掃並更新快取。
pub fn count_active(store_dir: &Path) -> usize {
    let dir = store_dir.join("concepts");
    scan_concepts_cached(store_dir, &dir).unwrap_or_else(|| count_active_uncached(&dir))
}

fn count_active_uncached(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| e.path().extension().map(|x| x == "md").unwrap_or(false))
        .filter(|e| {
            L1Entry::from_file(&e.path())
                .map(|entry| entry.frontmatter.status == "active")
                .unwrap_or(false)
        })
        .count()
}

/// 回 None 代表指紋不可信（目錄讀不了、任一檔 stat 不了）→ 呼叫端退回全掃。
fn scan_concepts_cached(store_dir: &Path, dir: &Path) -> Option<usize> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut fingerprint = Vec::new();
    for e in rd.flatten() {
        let path = e.path();
        if !path.extension().map(|x| x == "md").unwrap_or(false) {
            continue;
        }
        let meta = e.metadata().ok()?;
        let mtime = meta.modified().ok()?;
        let dur = mtime.duration_since(std::time::UNIX_EPOCH).ok()?;
        fingerprint.push((
            path.file_name()?.to_string_lossy().into_owned(),
            meta.len(),
            dur.as_secs(),
            dur.subsec_nanos(),
        ));
    }
    fingerprint.sort();
    let cache_path = store_dir.join(COUNT_CACHE_FILE);
    if let Ok(raw) = std::fs::read_to_string(&cache_path) {
        if let Ok(cached) = serde_json::from_str::<ActiveCountCache>(&raw) {
            if cached.fingerprint == fingerprint {
                return Some(cached.count);
            }
        }
    }
    let count = count_active_uncached(dir);
    let cache = ActiveCountCache { fingerprint, count };
    if let Ok(raw) = serde_json::to_string(&cache) {
        let _ = std::fs::write(&cache_path, raw);
    }
    Some(count)
}

/// 掃描 store/ 目錄，回傳所有 L1 entries
pub fn scan_all(store_dir: &Path) -> Result<Vec<L1Entry>> {
    let mut entries = Vec::new();
    for subdir in &["concepts", "connections", "qa"] {
        let dir = store_dir.join(subdir);
        if !dir.exists() {
            continue;
        }
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().map(|e| e == "md").unwrap_or(false) {
                match L1Entry::from_file(&path) {
                    Ok(e) => entries.push(e),
                    Err(err) => eprintln!("警告：解析 {} 失敗：{}", path.display(), err),
                }
            }
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_concept(store: &Path, name: &str, status: &str) {
        std::fs::write(
            store.join("concepts").join(name),
            format!("---\ntype: concept\ntopic: {name}\ncreated: 2026-01-01\nupdated: 2026-01-01\nsources: []\nlinks: [\"[[a]]\", \"[[b]]\"]\nrefs: 0\nstrength: 1.0\nstatus: {status}\n---\n# {name}\nbody\n"),
        )
        .unwrap();
    }

    fn fresh_store() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("store").join("concepts")).unwrap();
        tmp
    }

    #[test]
    fn count_active_counts_only_active_with_and_without_cache() {
        let tmp = fresh_store();
        let store = tmp.path().join("store");
        write_concept(&store, "a.md", "active");
        write_concept(&store, "b.md", "active");
        write_concept(&store, "c.md", "superseded");
        assert_eq!(count_active(&store), 2); // 第一次：全掃並寫快取
        assert!(store.join(COUNT_CACHE_FILE).exists());
        assert_eq!(count_active(&store), 2); // 第二次：指紋命中，值不變
    }

    #[test]
    fn cache_invalidates_when_a_concept_is_edited_in_place() {
        let tmp = fresh_store();
        let store = tmp.path().join("store");
        write_concept(&store, "a.md", "active");
        assert_eq!(count_active(&store), 1); // 寫快取
        write_concept(&store, "a.md", "superseded"); // 檔名與數量不變，只有內容/mtime 變
        assert_eq!(count_active(&store), 0); // 指紋必須抓到這次改寫
    }

    #[test]
    fn cache_invalidates_on_add_and_remove() {
        let tmp = fresh_store();
        let store = tmp.path().join("store");
        write_concept(&store, "a.md", "active");
        assert_eq!(count_active(&store), 1);
        write_concept(&store, "b.md", "active");
        assert_eq!(count_active(&store), 2);
        std::fs::remove_file(store.join("concepts").join("a.md")).unwrap();
        assert_eq!(count_active(&store), 1);
    }

    #[test]
    fn corrupt_cache_falls_back_to_full_scan() {
        let tmp = fresh_store();
        let store = tmp.path().join("store");
        write_concept(&store, "a.md", "active");
        std::fs::write(store.join(COUNT_CACHE_FILE), "not json{{{").unwrap();
        assert_eq!(count_active(&store), 1);
    }

    #[test]
    fn missing_concepts_dir_counts_zero_without_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store"); // concepts 不存在
        assert_eq!(count_active(&store), 0);
        assert!(!store.join(COUNT_CACHE_FILE).exists());
    }
}
