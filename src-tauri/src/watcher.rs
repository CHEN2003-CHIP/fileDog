use std::{
    path::Path,
    sync::mpsc::channel,
    time::Duration,
};

use anyhow::Result;
use notify::{recommended_watcher, Event, EventKind, RecursiveMode, Watcher};
use tracing::{error, info};

use crate::app::AppHandleState;

/// 启动目录监听器。
///
/// 说明：
/// 1. 每次根目录或排除规则变化后，都会重建 watcher。
/// 2. 旧 watcher 依靠 generation 检测机制自动退出。
pub fn spawn_watchers(state: AppHandleState) -> Result<()> {
    let roots = state.db.list_roots()?;
    let generation = state.advance_watch_generation();
    if roots.is_empty() {
        return Ok(());
    }

    let app_state = state.clone();
    tauri::async_runtime::spawn(async move {
        let (sender, receiver) = channel::<notify::Result<Event>>();
        let mut watcher = match recommended_watcher(move |event| {
            let _ = sender.send(event);
        }) {
            Ok(watcher) => watcher,
            Err(error) => {
                error!(?error, "failed to create watcher");
                let _ = app_state.db.set_last_error(Some(format!("watcher init failed: {error}")));
                return;
            }
        };

        for root in &roots {
            if Path::new(root).exists() {
                if let Err(error) = watcher.watch(Path::new(root), RecursiveMode::Recursive) {
                    error!(path = root, ?error, "failed to watch root");
                }
            }
        }
        info!(generation, "watchers attached");

        loop {
            if app_state.current_watch_generation() != generation {
                break;
            }
            match receiver.recv_timeout(Duration::from_secs(1)) {
                Ok(Ok(event)) => {
                    if let Err(error) = handle_event(&app_state, event) {
                        error!(?error, "failed to handle watcher event");
                        let _ = app_state.db.set_last_error(Some(format!("watcher update failed: {error}")));
                    }
                }
                Ok(Err(error)) => {
                    error!(?error, "watcher error");
                    let _ = app_state.db.set_last_error(Some(format!("watcher error: {error}")));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    Ok(())
}

/// 处理单次文件系统事件。
fn handle_event(state: &AppHandleState, event: Event) -> Result<()> {
    match event.kind {
        EventKind::Create(_) | EventKind::Modify(_) => {
            for path in event.paths {
                state.sync_single_path(path)?;
            }
        }
        EventKind::Remove(_) => {
            for path in event.paths {
                state.db.remove_path(&state.normalize_path(&path))?;
            }
        }
        _ => {}
    }
    Ok(())
}

