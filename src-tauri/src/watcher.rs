use std::{path::Path, sync::mpsc::channel, time::Duration};

use anyhow::Result;
use notify::{recommended_watcher, Event, EventKind, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter};
use tracing::{error, info};

use crate::app::AppHandleState;

const INDEX_UPDATED_EVENT: &str = "index-updated";

pub fn spawn_watchers(state: AppHandleState, app_handle: AppHandle) -> Result<()> {
    let roots = state.db.list_roots()?;
    let generation = state.advance_watch_generation();
    if roots.is_empty() {
        return Ok(());
    }

    let app_state = state.clone();
    let emit_handle = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        let (sender, receiver) = channel::<notify::Result<Event>>();
        let mut watcher = match recommended_watcher(move |event| {
            let _ = sender.send(event);
        }) {
            Ok(watcher) => watcher,
            Err(error) => {
                error!(?error, "failed to create watcher");
                let _ = app_state
                    .db
                    .set_last_error(Some(format!("watcher init failed: {error}")));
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
                    if let Err(error) = handle_event(&app_state, &emit_handle, event) {
                        error!(?error, "failed to handle watcher event");
                        let _ = app_state
                            .db
                            .set_last_error(Some(format!("watcher update failed: {error}")));
                    }
                }
                Ok(Err(error)) => {
                    error!(?error, "watcher error");
                    let _ = app_state
                        .db
                        .set_last_error(Some(format!("watcher error: {error}")));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    Ok(())
}

fn handle_event(state: &AppHandleState, app_handle: &AppHandle, event: Event) -> Result<()> {
    let mut changed = false;

    match event.kind {
        EventKind::Create(_) | EventKind::Modify(_) => {
            for path in event.paths {
                if state.should_ignore_path(&path)? {
                    continue;
                }
                state.sync_single_path(path)?;
                changed = true;
            }
        }
        EventKind::Remove(_) => {
            for path in event.paths {
                if state.should_ignore_path(&path)? {
                    continue;
                }
                state.db.remove_path(&state.normalize_path(&path))?;
                changed = true;
            }
        }
        _ => {}
    }

    if changed {
        let _ = app_handle.emit(INDEX_UPDATED_EVENT, ());
    }

    Ok(())
}
