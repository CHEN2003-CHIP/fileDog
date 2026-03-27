use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use crate::{
    models::{IndexEntry, IndexStatus, SearchRequest, SearchResult, SettingsSnapshot},
    search::{normalize_query, score_match},
};

pub const DEFAULT_EXCLUDES: [&str; 5] = ["node_modules", ".git", "dist", "target", ".runtime"];

#[derive(Clone)]
pub struct Database {
    path: PathBuf,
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

    pub fn load_settings_snapshot(&self, is_indexing: bool) -> Result<SettingsSnapshot> {
        Ok(SettingsSnapshot {
            roots: self.list_roots()?,
            excludes: self.list_excludes()?,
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
        let mut statement =
            connection.prepare("SELECT path FROM exclude_rules ORDER BY path ASC")?;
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

    pub fn remove_path(&self, path: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute(
            "DELETE FROM files WHERE path = ?1 OR path LIKE ?2",
            params![path, format!("{path}/%")],
        )?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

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
            params![
                query,
                pattern,
                request.extension,
                request.root_path,
                limit * 5
            ],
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
            let (
                path,
                root_path,
                file_name,
                normalized_name,
                extension,
                size,
                modified_at,
                modified_ts,
                is_dir,
            ) = row?;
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

        results.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.path.cmp(&right.path))
        });
        results.truncate(limit as usize);
        Ok(results)
    }

    pub fn clear_files(&self) -> Result<()> {
        let connection = self.connect()?;
        connection.execute("DELETE FROM files", [])?;
        Self::touch_last_indexed_at(&connection)?;
        Ok(())
    }

    pub fn get_status(&self, is_indexing: bool) -> Result<IndexStatus> {
        let connection = self.connect()?;
        let total_files =
            connection.query_row("SELECT COUNT(*) FROM files WHERE is_dir = 0", [], |row| {
                row.get::<_, i64>(0)
            })?;
        let total_dirs =
            connection.query_row("SELECT COUNT(*) FROM files WHERE is_dir = 1", [], |row| {
                row.get::<_, i64>(0)
            })?;
        let roots_count = connection.query_row("SELECT COUNT(*) FROM index_roots", [], |row| {
            row.get::<_, i64>(0)
        })?;
        let excludes_count =
            connection.query_row("SELECT COUNT(*) FROM exclude_rules", [], |row| {
                row.get::<_, i64>(0)
            })?;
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
}
