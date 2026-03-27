import { create } from "zustand";
import { api } from "../lib/tauri";
import type { IndexStatus, SearchFilters, SearchResult, SettingsSnapshot } from "../types";

type AppState = {
  settings: SettingsSnapshot | null;
  results: SearchResult[];
  loading: boolean;
  statusLoading: boolean;
  error: string | null;
  filters: SearchFilters;
  view: "search" | "settings";
  initialize: () => Promise<void>;
  setView: (view: "search" | "settings") => void;
  setQuery: (query: string) => void;
  setExtensionFilter: (extension?: string) => void;
  setRootFilter: (rootPath?: string) => void;
  search: () => Promise<void>;
  refreshStatus: () => Promise<IndexStatus | undefined>;
};

const DEFAULT_FILTERS: SearchFilters = {
  query: "",
  extension: undefined,
  rootPath: undefined,
  limit: 200
};

export const useAppStore = create<AppState>((set, get) => ({
  settings: null,
  results: [],
  loading: false,
  statusLoading: false,
  error: null,
  filters: DEFAULT_FILTERS,
  view: "search",
  initialize: async () => {
    try {
      const settings = await api.loadSettings();
      set({ settings, error: null });
      await get().search();
    } catch (error) {
      set({ error: error instanceof Error ? error.message : String(error) });
    }
  },
  setView: (view) => set({ view }),
  setQuery: (query) => set((state) => ({ filters: { ...state.filters, query } })),
  setExtensionFilter: (extension) =>
    set((state) => ({ filters: { ...state.filters, extension: extension || undefined } })),
  setRootFilter: (rootPath) =>
    set((state) => ({ filters: { ...state.filters, rootPath: rootPath || undefined } })),
  search: async () => {
    set({ loading: true, error: null });
    try {
      const results = await api.searchFiles(get().filters);
      set({ results, loading: false });
      await get().refreshStatus();
    } catch (error) {
      set({ loading: false, error: error instanceof Error ? error.message : String(error) });
    }
  },
  refreshStatus: async () => {
    set({ statusLoading: true });
    try {
      const status = await api.getStatus();
      set((state) =>
        state.settings
          ? { settings: { ...state.settings, status }, statusLoading: false }
          : { statusLoading: false }
      );
      return status;
    } catch (error) {
      set({ statusLoading: false, error: error instanceof Error ? error.message : String(error) });
      return undefined;
    }
  }
}));
