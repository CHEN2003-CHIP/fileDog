use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use crate::{
    models::{IndexEntry, IndexStatus, SearchRequest, SearchResult, SettingsSnapshot},
    search::{normalize_query, score_match},
};

/// 默认排除目录。
///
/// 这些目录通常体积大、噪声多、对首版文件名搜索价值低，因此默认跳过。
pub const DEFAULT_EXCLUDES: [&str; 4] = ["node_modules", ".git", "dist", "target"];

/// 数据库访问对象。
///
/// 说明：
/// 1. 当前设计采用“短连接 + 本地 SQLite 文件”的方式，避免长期持有连接导致状态复杂。
/// 2. 所有索引数据、设置数据都由该对象统一读写。
#[derive(Clone)]
pub struct Database {
    path: PathBuf,
}

impl Database {
    /// 创建数据库访问对象。
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// 打开数据库连接并设置基础性能参数。
    fn connect(&self) -> Result<Connection> {
        let connection = Connection::open(&self.path)
            .with_context(|| format!("failed to open database at {}", self.path.display()))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(connection)
    }

    /// 初始化数据库表结构和索引。
    pub fn initialize(&self) -> Result<()> {
        let connection = self.connect()?;
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS files (
              path TEXT PRIMARY KEY,
              root_path TEXT NOT NULL,
              file_name TEXT NOT NULL,
              file_name_normalized TEXT NOT NULL,
              extension TEXT,
              size INTEGER NOT NULL,
              modified_at TEXT NOT NULL,
              modified_ts INTEGER NOT NULL,
              is_dir INTEGER NOT NULL,
              indexed_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_files_root_path ON files(root_path);
            CREATE INDEX IF NOT EXISTS idx_files_file_name_normalized ON files(file_name_normalized);
            CREATE INDEX IF NOT EXISTS idx_files_extension ON files(extension);

            CREATE TABLE IF NOT EXISTS index_roots (
              path TEXT PRIMARY KEY,
              created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS exclude_rules (
              path TEXT PRIMARY KEY,
              created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS app_settings (
              key TEXT PRIMARY KEY,
              value TEXT NOT NULL
            );
            "#,
        )?;
        Ok(())
    }

    /// 读取前端设置页所需的完整快照。
    pub fn load_settings_snapshot(&self, is_indexing: bool) -> Result<SettingsSnapshot> {
        Ok(SettingsSnapshot {
            roots: self.list_roots()?,
            excludes: self.list_excludes()?,
            status: self.get_status(is_indexing)?,
        })
    }

    /// 查询全部索引根目录。
    pub fn list_roots(&self) -> Result<Vec<String>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT path FROM index_roots ORDER BY path ASC")?;
        let roots = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(roots)
    }

    /// 新增索引根目录。
    pub fn add_root(&self, path: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute(
            "INSERT OR IGNORE INTO index_roots(path, created_at) VALUES (?1, ?2)",
            params![path, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    /// 删除索引根目录，并清理该根目录对应的所有索引记录。
    pub fn remove_root(&self, path: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute("DELETE FROM index_roots WHERE path = ?1", params![path])?;
        connection.execute(
            "DELETE FROM files WHERE root_path = ?1 OR path = ?1 OR path LIKE ?2",
            params![path, format!("{path}/%")],
        )?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

    /// 查询全部排除规则。
    pub fn list_excludes(&self) -> Result<Vec<String>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT path FROM exclude_rules ORDER BY path ASC")?;
        let excludes = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(excludes)
    }

    /// 新增排除规则，并即时删除已索引的命中路径。
    pub fn add_exclude_rule(&self, path: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute(
            "INSERT OR IGNORE INTO exclude_rules(path, created_at) VALUES (?1, ?2)",
            params![path, Utc::now().to_rfc3339()],
        )?;
        connection.execute(
            "DELETE FROM files WHERE path = ?1 OR path LIKE ?2",
            params![path, format!("{path}/%")],
        )?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

    /// 删除排除规则。
    pub fn remove_exclude_rule(&self, path: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute("DELETE FROM exclude_rules WHERE path = ?1", params![path])?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

    /// 用某个根目录的全量扫描结果替换该根目录在数据库中的现有数据。
    pub fn replace_all_files_for_root(&self, root: &str, entries: &[IndexEntry]) -> Result<()> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM files WHERE root_path = ?1", params![root])?;
        Self::insert_entries(&transaction, entries)?;
        Self::touch_last_indexed_at(&transaction)?;
        transaction.commit()?;
        Ok(())
    }

    /// 增量写入或更新索引记录。
    pub fn upsert_entries(&self, entries: &[IndexEntry]) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        Self::insert_entries(&transaction, entries)?;
        Self::touch_last_indexed_at(&transaction)?;
        transaction.commit()?;
        Ok(())
    }

    /// 批量插入索引记录。
    fn insert_entries(connection: &Connection, entries: &[IndexEntry]) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let mut statement = connection.prepare(
            r#"
            INSERT INTO files (
              path, root_path, file_name, file_name_normalized, extension, size, modified_at, modified_ts, is_dir, indexed_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(path) DO UPDATE SET
              root_path = excluded.root_path,
              file_name = excluded.file_name,
              file_name_normalized = excluded.file_name_normalized,
              extension = excluded.extension,
              size = excluded.size,
              modified_at = excluded.modified_at,
              modified_ts = excluded.modified_ts,
              is_dir = excluded.is_dir,
              indexed_at = excluded.indexed_at
            "#,
        )?;

        for entry in entries {
            statement.execute(params![
                entry.path,
                entry.root_path,
                entry.file_name,
                entry.file_name_normalized,
                entry.extension,
                entry.size as i64,
                entry.modified_at.to_rfc3339(),
                entry.modified_at.timestamp(),
                i64::from(entry.is_dir),
                now,
            ])?;
        }
        Ok(())
    }

    /// 删除某个路径及其子路径的索引记录。
    pub fn remove_path(&self, path: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute(
            "DELETE FROM files WHERE path = ?1 OR path LIKE ?2",
            params![path, format!("{path}/%")],
        )?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

    /// 根据搜索条件执行查询。
    ///
    /// 当前版本策略：
    /// 1. 先用 SQLite 做基础过滤。
    /// 2. 再在 Rust 层做相关度评分与排序。
    pub fn search(&self, request: &SearchRequest) -> Result<Vec<SearchResult>> {
        let query = normalize_query(&request.query);
        let limit = i64::from(request.limit.unwrap_or(200).clamp(1, 500));

        let connection = self.connect()?;
        let mut statement = connection.prepare(
            r#"
            SELECT path, root_path, file_name, file_name_normalized, extension, size, modified_at, modified_ts, is_dir
            FROM files
            WHERE (?1 = '' OR file_name_normalized LIKE ?2)
              AND (?3 IS NULL OR extension = ?3)
              AND (?4 IS NULL OR root_path = ?4)
            LIMIT ?5
            "#,
        )?;

        let pattern = if query.is_empty() {
            "%".to_string()
        } else {
            let escaped = query.replace('%', "\\%").replace('_', "\\_");
            format!("%{escaped}%")
        };

        let rows = statement.query_map(
            params![query, pattern, request.extension, request.root_path, limit * 5],
            |row| {
                let modified_at_text: String = row.get(6)?;
                let modified_at = DateTime::parse_from_rfc3339(&modified_at_text)
                    .map(|value| value.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now());

                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)? as u64,
                    modified_at,
                    row.get::<_, i64>(7)?,
                    row.get::<_, i64>(8)? == 1,
                ))
            },
        )?;

        let mut results = Vec::new();
        for row in rows {
            let (path, root_path, file_name, normalized_name, extension, size, modified_at, modified_ts, is_dir) = row?;
            if let Some(score) = score_match(&file_name, &normalized_name, &query, modified_ts) {
                results.push(SearchResult {
                    path,
                    root_path,
                    file_name,
                    extension,
                    size,
                    modified_at,
                    is_dir,
                    score,
                });
            }
        }

        results.sort_by(|left, right| right.score.cmp(&left.score).then_with(|| left.path.cmp(&right.path)));
        results.truncate(limit as usize);
        Ok(results)
    }

    /// 清空全部文件索引数据。
    pub fn clear_files(&self) -> Result<()> {
        let connection = self.connect()?;
        connection.execute("DELETE FROM files", [])?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

    /// 统计当前索引状态，用于首页状态栏和设置页展示。
    pub fn get_status(&self, is_indexing: bool) -> Result<IndexStatus> {
        let connection = self.connect()?;
        let total_files = connection.query_row("SELECT COUNT(*) FROM files WHERE is_dir = 0", [], |row| row.get::<_, i64>(0))?;
        let total_dirs = connection.query_row("SELECT COUNT(*) FROM files WHERE is_dir = 1", [], |row| row.get::<_, i64>(0))?;
        let roots_count = connection.query_row("SELECT COUNT(*) FROM index_roots", [], |row| row.get::<_, i64>(0))?;
        let excludes_count =
            connection.query_row("SELECT COUNT(*) FROM exclude_rules", [], |row| row.get::<_, i64>(0))?;
        let last_indexed_at = connection
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'last_indexed_at'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
            .map(|value| value.with_timezone(&Utc));
        let last_error = connection
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'last_error'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?;

        Ok(IndexStatus {
            total_files: total_files as u64,
            total_dirs: total_dirs as u64,
            roots_count: roots_count as u64,
            excludes_count: excludes_count as u64,
            is_indexing,
            last_indexed_at,
            last_error,
        })
    }

    /// 记录或清除最近一次错误信息。
    pub fn set_last_error(&self, error: Option<String>) -> Result<()> {
        let connection = self.connect()?;
        match error {
            Some(message) => {
                connection.execute(
                    "INSERT INTO app_settings(key, value) VALUES ('last_error', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![message],
                )?;
            }
            None => {
                connection.execute("DELETE FROM app_settings WHERE key = 'last_error'", [])?;
            }
        }
        Ok(())
    }

    /// 刷新最后一次索引时间。
    fn touch_last_indexed_at(connection: &Connection) -> Result<()> {
        connection.execute(
            "INSERT INTO app_settings(key, value) VALUES ('last_indexed_at', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }
}

