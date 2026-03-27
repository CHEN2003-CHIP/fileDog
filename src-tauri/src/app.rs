use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use tauri::{AppHandle, Emitter, State};
use tracing::{error, info};
use walkdir::WalkDir;

use crate::{
    db::{Database, DEFAULT_EXCLUDES},
    models::{IndexEntry, IndexStatus, SearchRequest, SearchResult, SettingsSnapshot},
    watcher::spawn_watchers,
};

const INDEX_UPDATED_EVENT: &str = "index-updated";
const INDEX_BATCH_SIZE: usize = 2_000;
const INDEX_PAUSE_EVERY: usize = 4_000;
const INDEX_PAUSE_MS: u64 = 4;

#[derive(Clone)]
pub struct AppHandleState {
    pub db: Database,
    indexing: Arc<AtomicBool>,
    pending_reindex: Arc<AtomicBool>,
    watch_generation: Arc<AtomicU64>,
}

impl AppHandleState {
    fn project_data_dir() -> Result<PathBuf> {
        let root = resolve_project_root()?;
        Ok(root.join(".runtime").join("filedog"))
    }

    fn new() -> Result<Self> {
        let data_dir = Self::project_data_dir()?;
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(data_dir.join("logs"))?;
        let database = Database::new(data_dir.join("filedog.sqlite3"));
        database.initialize()?;
        Ok(Self {
            db: database,
            indexing: Arc::new(AtomicBool::new(false)),
            pending_reindex: Arc::new(AtomicBool::new(false)),
            watch_generation: Arc::new(AtomicU64::new(0)),
        })
    }

    fn set_indexing(&self, value: bool) {
        self.indexing.store(value, Ordering::SeqCst);
    }

    fn is_indexing(&self) -> bool {
        self.indexing.load(Ordering::SeqCst)
    }

    pub fn advance_watch_generation(&self) -> u64 {
        self.watch_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn current_watch_generation(&self) -> u64 {
        self.watch_generation.load(Ordering::SeqCst)
    }

    fn roots(&self) -> Result<Vec<String>> {
        self.db.list_roots()
    }

    fn excludes(&self) -> Result<Vec<String>> {
        self.db.list_excludes()
    }

    pub fn should_ignore_path(&self, path: &Path) -> Result<bool> {
        let normalized = self.normalize_path(path);
        let excludes = self.effective_excludes()?;
        Ok(should_skip(&normalized, &excludes))
    }

    pub fn normalize_path(&self, path: &Path) -> String {
        normalize_path(path)
    }

    pub fn sync_single_path(&self, path: PathBuf) -> Result<()> {
        let normalized = self.normalize_path(&path);
        let roots = self.roots()?;
        let excludes = self.effective_excludes()?;

        if should_skip(&normalized, &excludes) {
            self.db.remove_path(&normalized)?;
            return Ok(());
        }

        let root = roots
            .into_iter()
            .find(|candidate| is_under(&normalized, candidate));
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

    fn effective_excludes(&self) -> Result<Vec<String>> {
        let mut excludes = self.excludes()?;
        excludes.extend(DEFAULT_EXCLUDES.iter().map(|value| value.to_string()));
        excludes.extend(platform_default_excludes());
        Ok(excludes)
    }

    fn index_all_roots_sync(&self) -> Result<()> {
        self.db.set_last_error(None)?;

        let roots = self.roots()?;
        let excludes = self.effective_excludes()?;
        for root in roots {
            let path = PathBuf::from(&root);
            if !path.exists() {
                continue;
            }
            index_root_streaming(&self.db, &path, &root, &excludes)?;
        }
        Ok(())
    }

    fn run_index_cycle(&self, app: &AppHandle) -> Result<()> {
        self.set_indexing(true);
        let _ = app.emit(INDEX_UPDATED_EVENT, ());

        let result = self.index_all_roots_sync();

        self.set_indexing(false);
        let _ = app.emit(INDEX_UPDATED_EVENT, ());

        if let Err(error) = result {
            self.db.set_last_error(Some(error.to_string()))?;
            return Err(error);
        }

        Ok(())
    }

    fn request_reindex(&self, app: AppHandle) {
        if self.is_indexing() {
            self.pending_reindex.store(true, Ordering::SeqCst);
            return;
        }

        let worker_state = self.clone();
        thread::spawn(move || {
            if worker_state
                .indexing
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                worker_state.pending_reindex.store(true, Ordering::SeqCst);
                return;
            }

            loop {
                worker_state.pending_reindex.store(false, Ordering::SeqCst);
                let result = worker_state.run_index_cycle(&app);
                if let Err(error) = result {
                    error!(?error, "indexing failed");
                }
                if !worker_state.pending_reindex.swap(false, Ordering::SeqCst) {
                    break;
                }
            }

            worker_state.set_indexing(false);
            let _ = app.emit(INDEX_UPDATED_EVENT, ());
        });
    }
}

pub struct SharedState {
    inner: AppHandleState,
}

impl SharedState {
    fn new() -> Result<Self> {
        Ok(Self {
            inner: AppHandleState::new()?,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchCommandRequest {
    query: String,
    extension: Option<String>,
    root_path: Option<String>,
    limit: Option<u32>,
}

#[tauri::command]
fn load_settings(state: State<'_, SharedState>) -> Result<SettingsSnapshot, String> {
    state
        .inner
        .db
        .load_settings_snapshot(state.inner.is_indexing())
        .map_err(to_string)
}

#[tauri::command]
fn get_status(state: State<'_, SharedState>) -> Result<IndexStatus, String> {
    state
        .inner
        .db
        .get_status(state.inner.is_indexing())
        .map_err(to_string)
}

#[tauri::command]
fn search_files(
    payload: SearchCommandRequest,
    state: State<'_, SharedState>,
) -> Result<Vec<SearchResult>, String> {
    state
        .inner
        .db
        .search(&SearchRequest {
            query: payload.query,
            extension: payload
                .extension
                .map(|value| value.trim_start_matches('.').to_lowercase()),
            root_path: payload.root_path,
            limit: payload.limit,
        })
        .map_err(to_string)
}

#[tauri::command]
fn add_index_root(
    path: String,
    state: State<'_, SharedState>,
    app: AppHandle,
) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.add_root(&normalized).map_err(to_string)?;
    spawn_watchers(state.inner.clone(), app.clone()).map_err(to_string)?;
    state.inner.request_reindex(app.clone());
    let _ = app.emit(INDEX_UPDATED_EVENT, ());
    Ok(())
}

#[tauri::command]
fn remove_index_root(
    path: String,
    state: State<'_, SharedState>,
    app: AppHandle,
) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.remove_root(&normalized).map_err(to_string)?;
    spawn_watchers(state.inner.clone(), app.clone()).map_err(to_string)?;
    state.inner.request_reindex(app.clone());
    let _ = app.emit(INDEX_UPDATED_EVENT, ());
    Ok(())
}

#[tauri::command]
fn add_exclude_rule(
    path: String,
    state: State<'_, SharedState>,
    app: AppHandle,
) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state
        .inner
        .db
        .add_exclude_rule(&normalized)
        .map_err(to_string)?;
    spawn_watchers(state.inner.clone(), app.clone()).map_err(to_string)?;
    state.inner.request_reindex(app.clone());
    let _ = app.emit(INDEX_UPDATED_EVENT, ());
    Ok(())
}

#[tauri::command]
fn remove_exclude_rule(
    path: String,
    state: State<'_, SharedState>,
    app: AppHandle,
) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state
        .inner
        .db
        .remove_exclude_rule(&normalized)
        .map_err(to_string)?;
    spawn_watchers(state.inner.clone(), app.clone()).map_err(to_string)?;
    state.inner.request_reindex(app.clone());
    let _ = app.emit(INDEX_UPDATED_EVENT, ());
    Ok(())
}

#[tauri::command]
fn rebuild_index(state: State<'_, SharedState>, app: AppHandle) -> Result<(), String> {
    state.inner.db.clear_files().map_err(to_string)?;
    spawn_watchers(state.inner.clone(), app.clone()).map_err(to_string)?;
    state.inner.request_reindex(app.clone());
    let _ = app.emit(INDEX_UPDATED_EVENT, ());
    Ok(())
}

#[tauri::command]
fn get_default_root() -> Result<String, String> {
    default_root().map_err(to_string)
}

#[tauri::command]
fn open_file(path: String) -> Result<(), String> {
    open::that_detached(path).map_err(to_string)
}

#[tauri::command]
fn open_parent(path: String) -> Result<(), String> {
    let parent = Path::new(&path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(path));
    open::that_detached(parent).map_err(to_string)
}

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
            get_default_root,
            open_file,
            open_parent
        ])
        .setup(move |app| {
            watcher_state.request_reindex(app.handle().clone());
            if let Err(error) = spawn_watchers(watcher_state.clone(), app.handle().clone()) {
                error!(?error, "failed to start watchers");
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");

    drop(log_guard);
}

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

fn index_root_streaming(
    db: &Database,
    root: &Path,
    root_path: &str,
    excludes: &[String],
) -> Result<()> {
    db.clear_root_files(root_path)?;

    let mut entries = Vec::with_capacity(INDEX_BATCH_SIZE);
    let mut processed = 0usize;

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
            processed += 1;
        }

        if entries.len() >= INDEX_BATCH_SIZE {
            db.upsert_entries(&entries)?;
            entries.clear();
        }

        if processed > 0 && processed % INDEX_PAUSE_EVERY == 0 {
            thread::sleep(Duration::from_millis(INDEX_PAUSE_MS));
        }
    }

    if !entries.is_empty() {
        db.upsert_entries(&entries)?;
    }

    info!(root = root_path, count = processed, "indexed root");
    Ok(())
}

fn build_entry(path: &Path, root_path: &str) -> Option<IndexEntry> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .map(DateTime::<Utc>::from)
        .unwrap_or_else(Utc::now);
    let file_name = path.file_name()?.to_string_lossy().to_string();
    let extension = path
        .extension()
        .map(|value| value.to_string_lossy().to_lowercase());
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

fn normalize_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn should_skip(path: &str, excludes: &[String]) -> bool {
    excludes.iter().any(|rule| {
        let normalized_rule = rule.replace('\\', "/");
        path.ends_with(&format!("/{normalized_rule}"))
            || path.contains(&format!("/{normalized_rule}/"))
            || path == normalized_rule
            || path.starts_with(&format!("{normalized_rule}/"))
    })
}

fn is_under(path: &str, root: &str) -> bool {
    path == root || path.starts_with(&format!("{root}/"))
}

fn to_string(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn default_root() -> Result<String> {
    if cfg!(target_os = "windows") {
        if let Ok(system_drive) = env::var("SystemDrive") {
            return Ok(format!("{}/", system_drive.replace('\\', "/")));
        }
    }

    let current_dir = env::current_dir().map_err(|error| anyhow!(error.to_string()))?;
    let current = normalize_path(&current_dir);
    if current.len() >= 2 && current.as_bytes()[1] == b':' {
        return Ok(format!("{}/", &current[..2]));
    }

    Ok("/".to_string())
}

fn platform_default_excludes() -> Vec<String> {
    if cfg!(target_os = "windows") {
        return [
            "$Recycle.Bin",
            "System Volume Information",
            "Windows",
            "Program Files",
            "Program Files (x86)",
            "ProgramData",
            "Recovery",
            "PerfLogs",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
    }

    Vec::new()
}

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

    use super::{
        default_root, is_under, locate_workspace_root, normalize_path, platform_default_excludes,
        should_skip,
    };

    #[test]
    fn normalizes_path_separators() {
        assert_eq!(
            normalize_path(Path::new(r"C:\Temp\foo.txt")),
            "C:/Temp/foo.txt"
        );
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

    #[test]
    fn builds_default_root() {
        let root = default_root().unwrap();
        assert!(!root.is_empty());
    }

    #[test]
    fn includes_windows_heavy_dirs_in_platform_excludes() {
        if cfg!(target_os = "windows") {
            let excludes = platform_default_excludes();
            assert!(excludes.iter().any(|value| value == "Windows"));
            assert!(excludes.iter().any(|value| value == "Program Files"));
        }
    }
}
