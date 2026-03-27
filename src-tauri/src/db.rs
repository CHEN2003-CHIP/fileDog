use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use crate::{
    models::{IndexEntry, IndexStatus, SearchRequest, SearchResponse, SearchResult, SettingsSnapshot},
    search::{
        fuzzy_pattern, normalize_query, prefix_pattern, score_match, should_enable_fuzzy,
        should_enable_substring, substring_pattern,
    },
};

pub const DEFAULT_EXCLUDES: [&str; 5] = ["node_modules", ".git", "dist", "target", ".runtime"];
const DEFAULT_PAGE_SIZE: u32 = 50;
const MAX_PAGE_SIZE: u32 = 100;
const PREFIX_CANDIDATE_LIMIT: i64 = 300;
const SUBSTRING_CANDIDATE_LIMIT: i64 = 700;
const FUZZY_CANDIDATE_LIMIT: i64 = 700;

#[derive(Clone)]
pub struct Database {
    path: PathBuf,
}

#[derive(Debug)]
struct SearchCandidate {
    path: String,
    drive: String,
    root_path: String,
    file_name: String,
    file_name_normalized: String,
    extension: Option<String>,
    size: u64,
    modified_at: DateTime<Utc>,
    modified_ts: i64,
    is_dir: bool,
}

impl Database {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn connect(&self) -> Result<Connection> {
        let connection = Connection::open(&self.path)
            .with_context(|| format!("failed to open database at {}", self.path.display()))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(connection)
    }

    pub fn initialize(&self) -> Result<()> {
        let connection = self.connect()?;
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS files (
              path TEXT PRIMARY KEY,
              drive TEXT NOT NULL DEFAULT '',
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
        Self::ensure_drive_column(&connection)?;
        connection.execute_batch(
            r#"
            CREATE INDEX IF NOT EXISTS idx_files_root_path ON files(root_path);
            CREATE INDEX IF NOT EXISTS idx_files_file_name_normalized ON files(file_name_normalized);
            CREATE INDEX IF NOT EXISTS idx_files_extension ON files(extension);
            CREATE INDEX IF NOT EXISTS idx_files_drive_name ON files(drive, file_name_normalized);
            CREATE INDEX IF NOT EXISTS idx_files_drive_extension ON files(drive, extension);
            CREATE INDEX IF NOT EXISTS idx_files_path ON files(path);
            "#,
        )?;
        Ok(())
    }

    pub fn load_settings_snapshot(&self, is_indexing: bool) -> Result<SettingsSnapshot> {
        Ok(SettingsSnapshot {
            roots: self.list_roots()?,
            excludes: self.list_excludes()?,
            indexed_drives: self.list_indexed_drives()?,
            status: self.get_status(is_indexing)?,
        })
    }

    pub fn list_roots(&self) -> Result<Vec<String>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT path FROM index_roots ORDER BY path ASC")?;
        let roots = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(roots)
    }

    pub fn list_indexed_drives(&self) -> Result<Vec<String>> {
        let roots = self.list_roots()?;
        let mut drives = BTreeSet::new();
        for root in roots {
            drives.insert(extract_drive(&root));
        }
        Ok(drives.into_iter().collect())
    }

    pub fn add_root(&self, path: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute(
            "INSERT OR IGNORE INTO index_roots(path, created_at) VALUES (?1, ?2)",
            params![path, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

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

    pub fn list_excludes(&self) -> Result<Vec<String>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT path FROM exclude_rules ORDER BY path ASC")?;
        let excludes = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(excludes)
    }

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

    pub fn remove_exclude_rule(&self, path: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute("DELETE FROM exclude_rules WHERE path = ?1", params![path])?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

    pub fn clear_root_files(&self, root: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute("DELETE FROM files WHERE root_path = ?1", params![root])?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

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

    fn insert_entries(connection: &Connection, entries: &[IndexEntry]) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let mut statement = connection.prepare(
            r#"
            INSERT INTO files (
              path, drive, root_path, file_name, file_name_normalized, extension, size, modified_at, modified_ts, is_dir, indexed_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(path) DO UPDATE SET
              drive = excluded.drive,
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
                entry.drive,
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

    pub fn remove_path(&self, path: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute(
            "DELETE FROM files WHERE path = ?1 OR path LIKE ?2",
            params![path, format!("{path}/%")],
        )?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

    pub fn search(&self, request: &SearchRequest) -> Result<SearchResponse> {
        let query = normalize_query(&request.query);
        if query.is_empty() {
            return Ok(SearchResponse {
                items: Vec::new(),
                has_more: false,
            });
        }

        let page_limit = request.limit.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE) as usize;
        let offset = request.offset.unwrap_or(0) as usize;
        let directory_scope = request.directory_scope.as_deref().filter(|value| !value.is_empty());
        let drive = if directory_scope.is_some() {
            None
        } else {
            request.drive.as_deref().filter(|value| !value.is_empty())
        };

        let connection = self.connect()?;
        let mut merged = HashMap::<String, SearchResult>::new();

        for candidate in self.query_candidates(
            &connection,
            request,
            drive,
            directory_scope,
            &prefix_pattern(&query),
            PREFIX_CANDIDATE_LIMIT,
        )? {
            if let Some(score) = score_match(&candidate.file_name, &candidate.file_name_normalized, &query, candidate.modified_ts) {
                merge_result(&mut merged, candidate, score);
            }
        }

        if should_enable_substring(&query) {
            for candidate in self.query_candidates(
                &connection,
                request,
                drive,
                directory_scope,
                &substring_pattern(&query),
                SUBSTRING_CANDIDATE_LIMIT,
            )? {
                if let Some(score) = score_match(&candidate.file_name, &candidate.file_name_normalized, &query, candidate.modified_ts) {
                    merge_result(&mut merged, candidate, score);
                }
            }
        }

        if should_enable_fuzzy(&query) {
            if let Some(pattern) = fuzzy_pattern(&query) {
                for candidate in self.query_candidates(
                    &connection,
                    request,
                    drive,
                    directory_scope,
                    &pattern,
                    FUZZY_CANDIDATE_LIMIT,
                )? {
                    if let Some(score) = score_match(&candidate.file_name, &candidate.file_name_normalized, &query, candidate.modified_ts) {
                        merge_result(&mut merged, candidate, score);
                    }
                }
            }
        }

        let mut results = merged.into_values().collect::<Vec<_>>();
        results.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.file_name.cmp(&right.file_name))
                .then_with(|| left.path.cmp(&right.path))
        });

        let has_more = results.len() > offset + page_limit;
        let items = results.into_iter().skip(offset).take(page_limit).collect();

        Ok(SearchResponse { items, has_more })
    }

    fn query_candidates(
        &self,
        connection: &Connection,
        request: &SearchRequest,
        drive: Option<&str>,
        directory_scope: Option<&str>,
        pattern: &str,
        limit: i64,
    ) -> Result<Vec<SearchCandidate>> {
        let scope_pattern = directory_scope.map(directory_scope_pattern);
        let mut statement = connection.prepare(
            r#"
            SELECT path, drive, root_path, file_name, file_name_normalized, extension, size, modified_at, modified_ts, is_dir
            FROM files
            WHERE (?1 IS NULL OR drive = ?1)
              AND (?2 IS NULL OR extension = ?2)
              AND (?3 IS NULL OR root_path = ?3)
              AND (?4 IS NULL OR path = ?4 OR path LIKE ?5)
              AND file_name_normalized LIKE ?6 ESCAPE '\'
            ORDER BY modified_ts DESC
            LIMIT ?7
            "#,
        )?;

        let rows = statement.query_map(
            params![
                drive,
                request.extension.as_deref(),
                request.root_path.as_deref(),
                directory_scope,
                scope_pattern.as_deref(),
                pattern,
                limit
            ],
            |row| {
                let modified_at_text: String = row.get(7)?;
                let modified_at = DateTime::parse_from_rfc3339(&modified_at_text)
                    .map(|value| value.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now());

                Ok(SearchCandidate {
                    path: row.get(0)?,
                    drive: row.get(1)?,
                    root_path: row.get(2)?,
                    file_name: row.get(3)?,
                    file_name_normalized: row.get(4)?,
                    extension: row.get(5)?,
                    size: row.get::<_, i64>(6)? as u64,
                    modified_at,
                    modified_ts: row.get(8)?,
                    is_dir: row.get::<_, i64>(9)? == 1,
                })
            },
        )?;

        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn clear_files(&self) -> Result<()> {
        let connection = self.connect()?;
        connection.execute("DELETE FROM files", [])?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

    pub fn get_status(&self, is_indexing: bool) -> Result<IndexStatus> {
        let connection = self.connect()?;
        let total_files = connection.query_row("SELECT COUNT(*) FROM files WHERE is_dir = 0", [], |row| row.get::<_, i64>(0))?;
        let total_dirs = connection.query_row("SELECT COUNT(*) FROM files WHERE is_dir = 1", [], |row| row.get::<_, i64>(0))?;
        let roots_count = connection.query_row("SELECT COUNT(*) FROM index_roots", [], |row| row.get::<_, i64>(0))?;
        let excludes_count = connection.query_row("SELECT COUNT(*) FROM exclude_rules", [], |row| row.get::<_, i64>(0))?;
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

    fn touch_last_indexed_at(connection: &Connection) -> Result<()> {
        connection.execute(
            "INSERT INTO app_settings(key, value) VALUES ('last_indexed_at', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    fn ensure_drive_column(connection: &Connection) -> Result<()> {
        let mut statement = connection.prepare("PRAGMA table_info(files)")?;
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        if !columns.iter().any(|column| column == "drive") {
            connection.execute("ALTER TABLE files ADD COLUMN drive TEXT NOT NULL DEFAULT ''", [])?;
        }

        connection.execute(
            "UPDATE files SET drive = substr(path, 1, 2) WHERE drive = '' AND instr(path, ':/') = 2",
            [],
        )?;
        connection.execute("UPDATE files SET drive = '/' WHERE drive = ''", [])?;
        Ok(())
    }
}

fn merge_result(results: &mut HashMap<String, SearchResult>, candidate: SearchCandidate, score: i64) {
    let entry = SearchResult {
        path: candidate.path.clone(),
        drive: candidate.drive,
        file_name: candidate.file_name,
        extension: candidate.extension,
        size: candidate.size,
        modified_at: candidate.modified_at,
        is_dir: candidate.is_dir,
        root_path: candidate.root_path,
        score,
    };

    match results.get(&candidate.path) {
        Some(existing) if existing.score >= entry.score => {}
        _ => {
            results.insert(candidate.path, entry);
        }
    }
}

fn extract_drive(path: &str) -> String {
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        return path[..2].to_string();
    }
    "/".to_string()
}

fn directory_scope_pattern(scope: &str) -> String {
    if scope.ends_with('/') {
        return format!("{scope}%");
    }
    format!("{scope}/%")
}