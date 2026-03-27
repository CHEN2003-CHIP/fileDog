use std::{
    env, fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tracing::{error, info};
use walkdir::WalkDir;

use crate::{
    db::{Database, DEFAULT_EXCLUDES},
    models::{IndexEntry, IndexStatus, SearchRequest, SearchResponse, SettingsSnapshot},
    watcher::spawn_watchers,
};

const INDEX_UPDATED_EVENT: &str = "index-updated";
const DIRECTORY_SCOPE_EVENT: &str = "directory-scope-requested";
const DIRECTORY_SCOPE_ERROR_EVENT: &str = "directory-scope-error";
const INDEX_BATCH_SIZE: usize = 2_000;
const INDEX_PAUSE_EVERY: usize = 4_000;
const INDEX_PAUSE_MS: u64 = 4;
const SINGLE_INSTANCE_ADDR: &str = "127.0.0.1:43145";
const DIRECTORY_SCOPE_ARG: &str = "--directory-scope";

#[derive(Clone)]
pub struct AppHandleState {
    pub db: Database,
    indexing: Arc<AtomicBool>,
    directory_indexing: Arc<AtomicBool>,
    pending_reindex: Arc<AtomicBool>,
    watch_generation: Arc<AtomicU64>,
    pending_directory_scope: Arc<Mutex<Option<String>>>,
}

impl AppHandleState {
    fn project_data_dir() -> Result<PathBuf> {
        let root = resolve_project_root()?;
        Ok(root.join(".runtime").join("filedog"))
    }

    fn new(initial_directory_scope: Option<String>) -> Result<Self> {
        let data_dir = Self::project_data_dir()?;
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(data_dir.join("logs"))?;
        let database = Database::new(data_dir.join("filedog.sqlite3"));
        database.initialize()?;
        Ok(Self {
            db: database,
            indexing: Arc::new(AtomicBool::new(false)),
            directory_indexing: Arc::new(AtomicBool::new(false)),
            pending_reindex: Arc::new(AtomicBool::new(false)),
            watch_generation: Arc::new(AtomicU64::new(0)),
            pending_directory_scope: Arc::new(Mutex::new(initial_directory_scope)),
        })
    }

    fn set_indexing(&self, value: bool) {
        self.indexing.store(value, Ordering::SeqCst);
    }

    fn set_directory_indexing(&self, value: bool) {
        self.directory_indexing.store(value, Ordering::SeqCst);
    }

    fn is_indexing(&self) -> bool {
        self.indexing.load(Ordering::SeqCst) || self.directory_indexing.load(Ordering::SeqCst)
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
        if self.indexing.load(Ordering::SeqCst) {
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

    fn validate_directory_scope(&self, path: &str) -> Result<String> {
        let candidate = PathBuf::from(path);
        if !candidate.exists() {
            return Err(anyhow!("directory does not exist: {path}"));
        }
        if !candidate.is_dir() {
            return Err(anyhow!("path is not a directory: {path}"));
        }

        let canonical = candidate.canonicalize().unwrap_or(candidate);
        Ok(normalize_directory_scope(&canonical))
    }

    fn replace_pending_directory_scope(&self, path: Option<String>) {
        if let Ok(mut pending) = self.pending_directory_scope.lock() {
            *pending = path;
        }
    }

    fn take_pending_directory_scope(&self) -> Option<String> {
        self.pending_directory_scope.lock().ok().and_then(|mut pending| pending.take())
    }

    fn request_directory_index(&self, directory_scope: String, app: AppHandle) {
        let worker_state = self.clone();
        thread::spawn(move || {
            worker_state.set_directory_indexing(true);
            let _ = app.emit(INDEX_UPDATED_EVENT, ());
            let result = (|| -> Result<()> {
                let excludes = worker_state.effective_excludes()?;
                let path = PathBuf::from(&directory_scope);
                if !path.exists() {
                    return Err(anyhow!("directory does not exist: {directory_scope}"));
                }
                worker_state.db.remove_path(&directory_scope)?;
                let entries = scan_dir_entries(&path, &directory_scope, &excludes)?;
                worker_state.db.upsert_entries(&entries)?;
                info!(directory_scope, count = entries.len(), "indexed directory scope");
                Ok(())
            })();

            worker_state.set_directory_indexing(false);
            let _ = app.emit(INDEX_UPDATED_EVENT, ());

            if let Err(error) = result {
                error!(?error, "directory indexing failed");
                let _ = worker_state.db.set_last_error(Some(error.to_string()));
                let _ = app.emit(DIRECTORY_SCOPE_ERROR_EVENT, error.to_string());
            }
        });
    }
}

pub struct SharedState {
    inner: AppHandleState,
}

impl SharedState {
    fn new(initial_directory_scope: Option<String>) -> Result<Self> {
        Ok(Self {
            inner: AppHandleState::new(initial_directory_scope)?,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchCommandRequest {
    query: String,
    extension: Option<String>,
    root_path: Option<String>,
    drive: Option<String>,
    directory_scope: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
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
    state.inner.db.get_status(state.inner.is_indexing()).map_err(to_string)
}

#[tauri::command]
fn search_files(payload: SearchCommandRequest, state: State<'_, SharedState>) -> Result<SearchResponse, String> {
    state
        .inner
        .db
        .search(&SearchRequest {
            query: payload.query,
            extension: payload.extension.map(|value| value.trim_start_matches('.').to_lowercase()),
            root_path: payload.root_path,
            drive: payload.drive,
            directory_scope: payload.directory_scope,
            limit: payload.limit,
            offset: payload.offset,
        })
        .map_err(to_string)
}

#[tauri::command]
fn add_index_root(path: String, state: State<'_, SharedState>, app: AppHandle) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.add_root(&normalized).map_err(to_string)?;
    spawn_watchers(state.inner.clone(), app.clone()).map_err(to_string)?;
    state.inner.request_reindex(app.clone());
    let _ = app.emit(INDEX_UPDATED_EVENT, ());
    Ok(())
}

#[tauri::command]
fn remove_index_root(path: String, state: State<'_, SharedState>, app: AppHandle) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.remove_root(&normalized).map_err(to_string)?;
    spawn_watchers(state.inner.clone(), app.clone()).map_err(to_string)?;
    state.inner.request_reindex(app.clone());
    let _ = app.emit(INDEX_UPDATED_EVENT, ());
    Ok(())
}

#[tauri::command]
fn add_exclude_rule(path: String, state: State<'_, SharedState>, app: AppHandle) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.add_exclude_rule(&normalized).map_err(to_string)?;
    spawn_watchers(state.inner.clone(), app.clone()).map_err(to_string)?;
    state.inner.request_reindex(app.clone());
    let _ = app.emit(INDEX_UPDATED_EVENT, ());
    Ok(())
}

#[tauri::command]
fn remove_exclude_rule(path: String, state: State<'_, SharedState>, app: AppHandle) -> Result<(), String> {
    let normalized = normalize_path(Path::new(&path));
    state.inner.db.remove_exclude_rule(&normalized).map_err(to_string)?;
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
    let parent = Path::new(&path).parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(path));
    open::that_detached(parent).map_err(to_string)
}

#[tauri::command]
fn take_pending_directory_scope(state: State<'_, SharedState>) -> Result<Option<String>, String> {
    Ok(state.inner.take_pending_directory_scope())
}

#[tauri::command]
fn open_directory_scope(path: String, state: State<'_, SharedState>, app: AppHandle) -> Result<String, String> {
    let normalized = state.inner.validate_directory_scope(&path).map_err(to_string)?;
    state.inner.replace_pending_directory_scope(Some(normalized.clone()));
    state.inner.request_directory_index(normalized.clone(), app.clone());
    let _ = app.emit(INDEX_UPDATED_EVENT, ());
    Ok(normalized)
}

pub fn run() {
    let log_guard = setup_logging().ok();

    let launch_scope = parse_directory_scope_arg(env::args().collect());
    match TcpListener::bind(SINGLE_INSTANCE_ADDR) {
        Ok(listener) => {
            let shared_state = SharedState::new(launch_scope.clone()).expect("failed to initialize shared state");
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
                    open_parent,
                    take_pending_directory_scope,
                    open_directory_scope
                ])
                .setup(move |app| {
                    #[cfg(target_os = "windows")]
                    if let Err(error) = register_windows_context_menu() {
                        error!(?error, "failed to register explorer context menu");
                    }

                    start_single_instance_server(listener, watcher_state.clone(), app.handle().clone());
                    if let Some(scope) = launch_scope.clone() {
                        watcher_state.replace_pending_directory_scope(Some(scope.clone()));
                        watcher_state.request_directory_index(scope, app.handle().clone());
                    }
                    schedule_startup_reindex(watcher_state.clone(), app.handle().clone(), 1200);
                    if let Err(error) = spawn_watchers(watcher_state.clone(), app.handle().clone()) {
                        error!(?error, "failed to start watchers");
                    }
                    Ok(())
                })
                .run(tauri::generate_context!())
                .expect("error while running tauri application");
        }
        Err(_) => {
            if let Some(scope) = launch_scope {
                let _ = forward_directory_scope_to_running_instance(&scope);
            }
        }
    }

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

fn index_root_streaming(db: &Database, root: &Path, root_path: &str, excludes: &[String]) -> Result<()> {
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
    let modified = metadata.modified().ok().map(DateTime::<Utc>::from).unwrap_or_else(Utc::now);
    let file_name = path.file_name()?.to_string_lossy().to_string();
    let extension = path.extension().map(|value| value.to_string_lossy().to_lowercase());
    let normalized_path = normalize_path(path);
    Some(IndexEntry {
        drive: extract_drive(&normalized_path),
        path: normalized_path,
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
    sanitize_path(path.to_string_lossy().replace('\\', "/"))
}

fn sanitize_path(path: String) -> String {
    path.trim_start_matches("//?/").trim_end_matches('/').to_string()
}

fn normalize_directory_scope(path: &Path) -> String {
    let normalized = normalize_path(path);
    if normalized.len() == 2 && normalized.as_bytes()[1] == b':' {
        return format!("{normalized}/");
    }
    normalized
}

fn extract_drive(path: &str) -> String {
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        return path[..2].to_string();
    }
    "/".to_string()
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

fn parse_directory_scope_arg(args: Vec<String>) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == DIRECTORY_SCOPE_ARG)
        .map(|pair| pair[1].clone())
}

fn forward_directory_scope_to_running_instance(scope: &str) -> Result<()> {
    let mut stream = TcpStream::connect(SINGLE_INSTANCE_ADDR)?;
    stream.write_all(scope.as_bytes())?;
    Ok(())
}

fn schedule_startup_reindex(state: AppHandleState, app: AppHandle, delay_ms: u64) {
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(delay_ms));
        state.request_reindex(app);
    });
}

fn start_single_instance_server(listener: TcpListener, state: AppHandleState, app: AppHandle) {
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                continue;
            };
            let mut buffer = String::new();
            if stream.read_to_string(&mut buffer).is_err() {
                continue;
            }
            let scope = buffer.trim();
            if scope.is_empty() {
                continue;
            }
            match state.validate_directory_scope(scope) {
                Ok(normalized) => {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.unminimize();
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                    state.replace_pending_directory_scope(Some(normalized.clone()));
                    let _ = app.emit(DIRECTORY_SCOPE_EVENT, normalized.clone());
                    state.request_directory_index(normalized.clone(), app.clone());
                    let _ = app.emit(INDEX_UPDATED_EVENT, ());
                }
                Err(error) => {
                    let _ = state.db.set_last_error(Some(error.to_string()));
                    let _ = app.emit(DIRECTORY_SCOPE_ERROR_EVENT, error.to_string());
                }
            }
        }
    });
}

#[cfg(target_os = "windows")]
fn register_windows_context_menu() -> Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let exe_path = env::current_exe()?;
    let exe = exe_path.to_string_lossy().to_string();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = hkcu.open_subkey_with_flags("Software\\Classes", winreg::enums::KEY_WRITE)?;

    register_shell_entry(
        &classes,
        "Directory\\shell\\FileDog",
        "Directory\\shell\\FileDog\\command",
        "Use FileDog to search this folder",
        &exe,
        "%1",
    )?;
    register_shell_entry(
        &classes,
        "Directory\\Background\\shell\\FileDog",
        "Directory\\Background\\shell\\FileDog\\command",
        "Use FileDog to search this folder",
        &exe,
        "%V",
    )?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn register_shell_entry(
    classes: &winreg::RegKey,
    shell_key: &str,
    command_key: &str,
    label: &str,
    exe: &str,
    placeholder: &str,
) -> Result<()> {
    let (shell, _) = classes.create_subkey(shell_key)?;
    shell.set_value("", &label)?;
    shell.set_value("Icon", &exe)?;

    let (command, _) = classes.create_subkey(command_key)?;
    command.set_value("", &format!("\"{exe}\" {DIRECTORY_SCOPE_ARG} \"{placeholder}\""))?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn register_windows_context_menu() -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        default_root, extract_drive, is_under, locate_workspace_root, normalize_directory_scope,
        normalize_path, parse_directory_scope_arg, platform_default_excludes, should_skip,
        DIRECTORY_SCOPE_ARG,
    };

    #[test]
    fn normalizes_path_separators() {
        assert_eq!(normalize_path(Path::new(r"C:\Temp\foo.txt")), "C:/Temp/foo.txt");
    }

    #[test]
    fn extracts_drive_from_windows_path() {
        assert_eq!(extract_drive("C:/Temp/foo.txt"), "C:");
    }

    #[test]
    fn normalizes_directory_scope_without_trailing_slash() {
        assert_eq!(normalize_directory_scope(Path::new(r"C:\Temp\demo")), "C:/Temp/demo");
    }

    #[test]
    fn parses_directory_scope_arg() {
        let args = vec!["filedog".to_string(), DIRECTORY_SCOPE_ARG.to_string(), "C:/Temp".to_string()];
        assert_eq!(parse_directory_scope_arg(args).as_deref(), Some("C:/Temp"));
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
