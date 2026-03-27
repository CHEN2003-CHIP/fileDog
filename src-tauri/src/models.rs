use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub path: String,
    pub drive: String,
    pub file_name: String,
    pub extension: Option<String>,
    pub size: u64,
    pub modified_at: DateTime<Utc>,
    pub is_dir: bool,
    pub root_path: String,
    pub score: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    pub query: String,
    pub extension: Option<String>,
    pub root_path: Option<String>,
    pub drive: Option<String>,
    pub directory_scope: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub items: Vec<SearchResult>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStatus {
    pub total_files: u64,
    pub total_dirs: u64,
    pub roots_count: u64,
    pub excludes_count: u64,
    pub is_indexing: bool,
    pub last_indexed_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    pub roots: Vec<String>,
    pub excludes: Vec<String>,
    pub indexed_drives: Vec<String>,
    pub status: IndexStatus,
}

#[derive(Debug, Clone)]
pub struct IndexEntry {
    pub path: String,
    pub drive: String,
    pub root_path: String,
    pub file_name: String,
    pub file_name_normalized: String,
    pub extension: Option<String>,
    pub size: u64,
    pub modified_at: DateTime<Utc>,
    pub is_dir: bool,
}