use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use tauri::State;
use tracing::{error, info};
use walkdir::WalkDir;

use crate::{
    db::{Database, DEFAULT_EXCLUDES},
    models::{IndexEntry, IndexStatus, SearchRequest, SearchResult, SettingsSnapshot},
    watcher::spawn_watchers,
};

/// 应用运行时共享状态。
///
/// 说明：
/// 1. `db` 负责所有持久化访问。
/// 2. `indexing` 表示当前是否处于全量索引阶段。
/// 3. `watch_generation` 用于让旧 watcher 自行退出，避免重复监听。
#[derive(Clone)]
pub struct AppHandleState {
    pub db: Database,
    indexing: Arc<AtomicBool>,
    watch_generation: Arc<AtomicU64>,
}

impl AppHandleState {
    /// 解析项目根目录下的运行时目录。
    ///
    /// 约束：所有运行时文件必须保存在项目目录内，因此统一落到
    /// `<project_root>/.runtime/filedog/`。
    fn project_data_dir() -> Result<PathBuf> {
        let root = resolve_project_root()?;
        Ok(root.join(".runtime").join("filedog"))
    }

    /// 初始化应用共享状态。
    ///
    /// 行为：
    /// 1. 创建项目内运行目录。
    /// 2. 初始化 SQLite 数据库文件。
    fn new() -> Result<Self> {
        let data_dir = Self::project_data_dir()?;
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(data_dir.join("logs"))?;
        let database = Database::new(data_dir.join("filedog.sqlite3"));
        database.initialize()?;
        Ok(Self {
            db: database,
            indexing: Arc::new(AtomicBool::new(false)),
            watch_generation: Arc::new(AtomicU64::new(0)),
        })
    }

    /// 更新全量索引状态。
    fn set_indexing(&self, value: bool) {
        self.indexing.store(value, Ordering::SeqCst);
    }

    /// 读取当前是否处于全量索引状态。
    fn is_indexing(&self) -> bool {
        self.indexing.load(Ordering::SeqCst)
    }

    /// 递增 watcher 代际号。
    ///
    /// 旧 watcher 检测到代际号变化后会主动退出，保证同一时间只有最新一批监听生效。
    pub fn advance_watch_generation(&self) -> u64 {
        self.watch_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// 获取当前 watcher 代际号。
    pub fn current_watch_generation(&self) -> u64 {
        self.watch_generation.load(Ordering::SeqCst)
    }

    /// 获取全部索引根目录。
    fn roots(&self) -> Result<Vec<String>> {
        self.db.list_roots()
    }

    /// 获取全部排除规则。
    fn excludes(&self) -> Result<Vec<String>> {
        self.db.list_excludes()
    }

    /// 将路径统一转换为 `/` 分隔格式，避免跨平台分隔符差异影响索引与匹配。
    pub fn normalize_path(&self, path: &Path) -> String {
        normalize_path(path)
    }

    /// 同步单个路径到索引库。
    ///
    /// 适用场景：
    /// 1. watcher 收到文件创建或修改事件。
    /// 2. 目录被整体修改，需要重新扫描该目录树。
    pub fn sync_single_path(&self, path: PathBuf) -> Result<()> {
        let normalized = self.normalize_path(&path);
        let roots = self.roots()?;
        let excludes = self.effective_excludes()?;

        if should_skip(&normalized, &excludes) {
            self.db.remove_path(&normalized)?;
            return Ok(());
        }

        let root = roots.into_iter().find(|candidate| is_under(&normalized, candidate));
        if let Some(root_path) = root {
            if !path.exists() {
                self.db.remove_path(&normalized)?;
                return Ok(());
            }

            if path.is_dir() {
                let entries = scan_dir_entries(&path, &root_path, &excludes)?;
                self.db.upsert_entries(&entries)?;
            } else if let Some(entry) = build_entry(&path, &root_path) {
                self.db.upsert_entries(&[entry])?;
            }
        }
        Ok(())
    }

    /// 合并用户排除规则与内置排除规则。
    fn effective_excludes(&self) -> Result<Vec<String>> {
        let mut excludes = self.excludes()?;
        excludes.extend(DEFAULT_EXCLUDES.iter().map(|value| value.to_string()));
        Ok(excludes)
    }

    /// 对全部索引根目录执行全量重建。
    ///
    /// 说明：
    /// 1. 这是最稳定的索引基线能力。
    /// 2. 添加根目录、修改排除规则、执行重建时都会调用该流程。
    fn index_all_roots(&self) -> Result<()> {
        self.set_indexing(true);
        self.db.set_last_error(None)?;

        let result = (|| -> Result<()> {
            let roots = self.roots()?;
            let excludes = self.effective_excludes()?;
            for root in roots {
                let path = PathBuf::from(&root);
                if !path.exists() {
                    continue;
                }
                let entries = scan_dir_entries(&path, &root, &excludes)?;
                self.db.replace_all_files_for_root(&root, &entries)?;
                info!(root, count = entries.len(), "indexed root");
            }
            Ok(())
        })();

        self.set_indexing(false);

        if let Err(error) = result {
            self.db.set_last_error(Some(error.to_string()))?;
            return Err(error);
        }

        Ok(())
    }
}

/// Tauri 全局状态包装类型。
pub struct SharedState {
    inner: AppHandleState,
}

impl SharedState {
    /// 创建全局状态对象。
    fn new() -> Result<Self> {
        Ok(Self {
            inner: AppHandleState::new()?,
        })
    }
}

/// 前端搜索命令的入参结构。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchCommandRequest {
    query: String,
    extension: Option<String>,
    root_path: Option<String>,
    limit: Option<u32>,
}

/// 读取当前设置快照。
#[tauri::command]
fn load_settings(state: State<'_, SharedState>) -> Result<SettingsSnapshot, String> {
    state
        .inner
        .db
        .load_settings_snapshot(state.inner.is_indexing())
        .map_err(to_string)
}

/// 读取索引状态。
#[tauri::command]
fn get_status(state: State<'_, SharedState>) -> Result<IndexStatus, String> {
    state.inner.db.get_status(state.inner.is_indexing()).map_err(to_string)
}

/// 执行文件搜索。
#[tauri::command]
fn search_files(payload: SearchCommandRequest, state: State<'_, SharedState>) -> Result<Vec<SearchResult>, String> {
    state
        .inner
        .db
        .search(&SearchRequest {
            query: payload.query,
            extension: payload.extension.map(|value| value.trim_start_matches('.').to_lowercase()),
            root_path: payload.root_path,
            limit: payload.limit,
        })
        .map_err(to_string)
}

/// 新增索引根目录，并立即执行一次全量索引和 watcher 重挂载。
#[tauri::command]
fn add_index_root(path: String, state: State<'_, SharedState>) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.add_root(&normalized).map_err(to_string)?;
    state.inner.index_all_roots().map_err(to_string)?;
    spawn_watchers(state.inner.clone()).map_err(to_string)
}

/// 删除索引根目录，并同步移除该根目录下的已索引记录。
#[tauri::command]
fn remove_index_root(path: String, state: State<'_, SharedState>) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.remove_root(&normalized).map_err(to_string)?;
    spawn_watchers(state.inner.clone()).map_err(to_string)
}

/// 新增排除规则，并触发全量重建保证结果一致。
#[tauri::command]
fn add_exclude_rule(path: String, state: State<'_, SharedState>) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.add_exclude_rule(&normalized).map_err(to_string)?;
    state.inner.index_all_roots().map_err(to_string)?;
    spawn_watchers(state.inner.clone()).map_err(to_string)
}

/// 删除排除规则，并触发全量重建恢复被排除的目录内容。
#[tauri::command]
fn remove_exclude_rule(path: String, state: State<'_, SharedState>) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.remove_exclude_rule(&normalized).map_err(to_string)?;
    state.inner.index_all_roots().map_err(to_string)?;
    spawn_watchers(state.inner.clone()).map_err(to_string)
}

/// 重建整个索引库。
#[tauri::command]
fn rebuild_index(state: State<'_, SharedState>) -> Result<(), String> {
    state.inner.db.clear_files().map_err(to_string)?;
    state.inner.index_all_roots().map_err(to_string)?;
    spawn_watchers(state.inner.clone()).map_err(to_string)
}

/// 用系统默认程序打开文件。
#[tauri::command]
fn open_file(path: String) -> Result<(), String> {
    open::that_detached(path).map_err(to_string)
}

/// 打开文件所在目录。
#[tauri::command]
fn open_parent(path: String) -> Result<(), String> {
    let parent = Path::new(&path).parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(path));
    open::that_detached(parent).map_err(to_string)
}

/// 应用启动入口。
pub fn run() {
    let log_guard = setup_logging().ok();

    let shared_state = SharedState::new().expect("failed to initialize shared state");
    let watcher_state = shared_state.inner.clone();

    tauri::Builder::default()
        .manage(shared_state)
        .invoke_handler(tauri::generate_handler![
            load_settings,
            get_status,
            search_files,
            add_index_root,
            remove_index_root,
            add_exclude_rule,
            remove_exclude_rule,
            rebuild_index,
            open_file,
            open_parent
        ])
        .setup(move |_app| {
            if let Err(error) = watcher_state.index_all_roots() {
                error!(?error, "initial indexing failed");
            }
            if let Err(error) = spawn_watchers(watcher_state.clone()) {
                error!(?error, "failed to start watchers");
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");

    drop(log_guard);
}

/// 初始化日志系统。
///
/// 约束：日志文件固定写入项目目录 `.runtime/filedog/logs/`。
fn setup_logging() -> Result<tracing_appender::non_blocking::WorkerGuard> {
    let data_dir = AppHandleState::project_data_dir()?;
    fs::create_dir_all(data_dir.join("logs"))?;
    let file_appender = tracing_appender::rolling::daily(data_dir.join("logs"), "filedog.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
    tracing_subscriber::fmt()
        .with_writer(non_blocking)
        .with_env_filter("info")
        .with_ansi(false)
        .try_init()
        .ok();
    Ok(guard)
}

/// 扫描指定根目录下的全部可索引条目。
fn scan_dir_entries(root: &Path, root_path: &str, excludes: &[String]) -> Result<Vec<IndexEntry>> {
    let mut entries = Vec::new();
    for item in WalkDir::new(root)
        .into_iter()
        .filter_entry(|entry| !should_skip(&normalize_path(entry.path()), excludes))
    {
        let entry = match item {
            Ok(value) => value,
            Err(error) => {
                error!(?error, "failed to read entry");
                continue;
            }
        };
        if let Some(index_entry) = build_entry(entry.path(), root_path) {
            entries.push(index_entry);
        }
    }
    Ok(entries)
}

/// 将文件系统路径转换为可写入数据库的索引记录。
fn build_entry(path: &Path, root_path: &str) -> Option<IndexEntry> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata.modified().ok().map(DateTime::<Utc>::from).unwrap_or_else(Utc::now);
    let file_name = path.file_name()?.to_string_lossy().to_string();
    let extension = path.extension().map(|value| value.to_string_lossy().to_lowercase());
    Some(IndexEntry {
        path: normalize_path(path),
        root_path: root_path.to_string(),
        file_name_normalized: file_name.to_lowercase(),
        file_name,
        extension,
        size: metadata.len(),
        modified_at: modified,
        is_dir: metadata.is_dir(),
    })
}

/// 统一路径分隔符，确保数据库中的路径格式稳定。
fn normalize_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// 判断路径是否命中排除规则。
fn should_skip(path: &str, excludes: &[String]) -> bool {
    excludes.iter().any(|rule| {
        let normalized_rule = rule.replace('\\', "/");
        path.ends_with(&format!("/{normalized_rule}"))
            || path.contains(&format!("/{normalized_rule}/"))
            || path == normalized_rule
            || path.starts_with(&format!("{normalized_rule}/"))
    })
}

/// 判断路径是否位于某个索引根目录下。
fn is_under(path: &str, root: &str) -> bool {
    path == root || path.starts_with(&format!("{root}/"))
}

/// 将错误统一转换为前端可展示的字符串。
fn to_string(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// 解析项目根目录。
///
/// 搜索顺序：
/// 1. 当前工作目录。
/// 2. 当前可执行文件所在目录。
/// 3. 编译时工作区目录。
fn resolve_project_root() -> Result<PathBuf> {
    if let Ok(current_dir) = env::current_dir() {
        if let Some(root) = locate_workspace_root(&current_dir) {
            return Ok(root);
        }
    }

    if let Ok(current_exe) = env::current_exe() {
        if let Some(parent) = current_exe.parent() {
            if let Some(root) = locate_workspace_root(parent) {
                return Ok(root);
            }
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(root) = manifest_dir.parent() {
        return Ok(root.to_path_buf());
    }

    Err(anyhow!("failed to resolve project root"))
}

/// 自底向上寻找工作区根目录。
fn locate_workspace_root(start: &Path) -> Option<PathBuf> {
    let mut current = Some(start);
    while let Some(path) = current {
        let has_package_json = path.join("package.json").exists();
        let has_src_tauri = path.join("src-tauri").exists();
        if has_package_json && has_src_tauri {
            return Some(path.to_path_buf());
        }
        current = path.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{is_under, locate_workspace_root, normalize_path, should_skip};

    #[test]
    fn normalizes_path_separators() {
        assert_eq!(normalize_path(Path::new(r"C:\Temp\foo.txt")), "C:/Temp/foo.txt");
    }

    #[test]
    fn detects_excluded_segments() {
        let excludes = vec!["node_modules".to_string(), "C:/Temp/cache".to_string()];
        assert!(should_skip("C:/app/node_modules/react/index.js", &excludes));
        assert!(should_skip("C:/Temp/cache/output.txt", &excludes));
        assert!(!should_skip("C:/app/src/main.ts", &excludes));
    }

    #[test]
    fn detects_root_membership() {
        assert!(is_under("C:/app/src/main.ts", "C:/app"));
        assert!(!is_under("C:/apple/file.txt", "C:/app"));
    }

    #[test]
    fn locates_workspace_root_from_child_dir() {
        let start = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let root = locate_workspace_root(&start);
        assert!(root.is_some());
    }
}



