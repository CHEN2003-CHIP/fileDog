import { invoke } from "@tauri-apps/api/core";
import type { IndexStatus, SearchFilters, SearchResponse, SettingsSnapshot } from "../types";

export const api = {
  loadSettings: () => invoke<SettingsSnapshot>("load_settings"),
  searchFiles: (payload: SearchFilters) => invoke<SearchResponse>("search_files", { payload }),
  addIndexRoot: (path: string) => invoke<void>("add_index_root", { path }),
  removeIndexRoot: (path: string) => invoke<void>("remove_index_root", { path }),
  addExcludeRule: (path: string) => invoke<void>("add_exclude_rule", { path }),
  removeExcludeRule: (path: string) => invoke<void>("remove_exclude_rule", { path }),
  rebuildIndex: () => invoke<void>("rebuild_index"),
  getStatus: () => invoke<IndexStatus>("get_status"),
  getDefaultRoot: () => invoke<string>("get_default_root"),
  takePendingDirectoryScope: () => invoke<string | null>("take_pending_directory_scope"),
  openDirectoryScope: (path: string) => invoke<string>("open_directory_scope", { path }),
  openFile: (path: string) => invoke<void>("open_file", { path }),
  openParent: (path: string) => invoke<void>("open_parent", { path })
};