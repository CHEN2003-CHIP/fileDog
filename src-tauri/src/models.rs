use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// 搜索结果模型。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub path: String,
    pub file_name: String,
    pub extension: Option<String>,
    pub size: u64,
    pub modified_at: DateTime<Utc>,
    pub is_dir: bool,
    pub root_path: String,
    pub score: i64,
}

/// 搜索请求模型。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    pub query: String,
    pub extension: Option<String>,
    pub root_path: Option<String>,
    pub limit: Option<u32>,
}

/// 索引状态模型。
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

/// 设置页快照模型。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    pub roots: Vec<String>,
    pub excludes: Vec<String>,
    pub status: IndexStatus,
}

/// 索引写入模型。
#[derive(Debug, Clone)]
pub struct IndexEntry {
    pub path: String,
    pub root_path: String,
    pub file_name: String,
    pub file_name_normalized: String,
    pub extension: Option<String>,
    pub size: u64,
    pub modified_at: DateTime<Utc>,
    pub is_dir: bool,
}

