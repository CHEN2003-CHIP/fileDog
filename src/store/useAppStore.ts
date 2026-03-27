import { create } from "zustand";
import { api } from "../lib/tauri";
import type { IndexStatus, SearchFilters, SearchResult, SettingsSnapshot } from "../types";

type AppState = {
  settings: SettingsSnapshot | null;
  results: SearchResult[];
  loading: boolean;
  statusLoading: boolean;
  hasSearched: boolean;
  error: string | null;
  filters: SearchFilters;
  initialize: () => Promise<void>;
  setQuery: (query: string) => void;
  search: () => Promise<void>;
  refreshStatus: () => Promise<IndexStatus | undefined>;
  clearResults: () => void;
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
  hasSearched: false,
  error: null,
  filters: DEFAULT_FILTERS,
  initialize: async () => {
    try {
      const settings = await api.loadSettings();
      set({ settings, error: null });
    } catch (error) {
      set({ error: error instanceof Error ? error.message : String(error) });
    }
  },
  setQuery: (query) =>
    set((state) => ({
      filters: { ...state.filters, query },
      error: null,
      ...(query.trim() ? {} : { results: [], hasSearched: false })
    })),
  search: async () => {
    const query = get().filters.query.trim();
    if (!query) {
      set({ results: [], hasSearched: false, error: null, loading: false });
      return;
    }

    set({ loading: true, error: null });
    try {
      const results = await api.searchFiles({ ...get().filters, query });
      set({ results, loading: false, hasSearched: true });
      await get().refreshStatus();
    } catch (error) {
      set({ loading: false, hasSearched: true, error: error instanceof Error ? error.message : String(error) });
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
  },
  clearResults: () => set({ results: [], hasSearched: false, error: null })
}));
