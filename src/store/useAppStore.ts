import { create } from "zustand";
import { api } from "../lib/tauri";
import type { IndexStatus, LoadingState, SearchFilters, SearchResult, SettingsSnapshot } from "../types";

type SearchOptions = {
  append?: boolean;
};

type AppState = {
  settings: SettingsSnapshot | null;
  results: SearchResult[];
  loading: boolean;
  loadingMore: boolean;
  statusLoading: boolean;
  hasSearched: boolean;
  hasMore: boolean;
  error: string | null;
  filters: SearchFilters;
  activeSearchId: number;
  activeDirectoryScope: string | null;
  contextLoadingState: LoadingState;
  initialize: () => Promise<void>;
  applyPendingDirectoryScope: () => Promise<void>;
  activateDirectoryScope: (path: string) => Promise<void>;
  clearDirectoryScope: () => void;
  setQuery: (query: string) => void;
  setRootPath: (rootPath: string | undefined) => void;
  search: (options?: SearchOptions) => Promise<void>;
  loadMore: () => Promise<void>;
  refreshStatus: () => Promise<IndexStatus | undefined>;
  setExternalError: (message: string | null) => void;
  clearResults: () => void;
};

const DEFAULT_PAGE_SIZE = 50;

const DEFAULT_FILTERS: SearchFilters = {
  query: "",
  extension: undefined,
  rootPath: undefined,
  drive: undefined,
  directoryScope: undefined,
  limit: DEFAULT_PAGE_SIZE,
  offset: 0
};

function buildScopedFilters(filters: SearchFilters, activeDirectoryScope: string | null, rootPath: string | undefined) {
  return {
    ...filters,
    drive: undefined,
    rootPath,
    directoryScope: rootPath && rootPath === activeDirectoryScope ? rootPath : undefined,
    offset: 0
  };
}

export const useAppStore = create<AppState>((set, get) => ({
  settings: null,
  results: [],
  loading: false,
  loadingMore: false,
  statusLoading: false,
  hasSearched: false,
  hasMore: false,
  error: null,
  filters: DEFAULT_FILTERS,
  activeSearchId: 0,
  activeDirectoryScope: null,
  contextLoadingState: null,
  initialize: async () => {
    try {
      const settings = await api.loadSettings();
      set((state) => ({
        settings,
        error: null,
        contextLoadingState:
          state.contextLoadingState === "indexing" && !settings.status.isIndexing
            ? null
            : state.contextLoadingState,
        filters:
          state.filters.rootPath &&
          state.filters.rootPath !== state.activeDirectoryScope &&
          !settings.roots.includes(state.filters.rootPath)
            ? { ...state.filters, rootPath: undefined, directoryScope: undefined, offset: 0 }
            : state.filters
      }));
    } catch (error) {
      set({ error: error instanceof Error ? error.message : String(error) });
    }
  },
  applyPendingDirectoryScope: async () => {
    const pending = await api.takePendingDirectoryScope();
    if (!pending) {
      return;
    }

    set((state) => ({
      activeDirectoryScope: pending,
      contextLoadingState: "indexing",
      error: null,
      filters: buildScopedFilters(state.filters, pending, pending),
      results: [],
      hasMore: false,
      hasSearched: Boolean(state.filters.query.trim())
    }));

    if (get().filters.query.trim()) {
      await get().search();
    } else {
      await get().refreshStatus();
    }
  },
  activateDirectoryScope: async (path) => {
    set((state) => ({
      activeDirectoryScope: path,
      contextLoadingState: "indexing",
      error: null,
      filters: buildScopedFilters(state.filters, path, path),
      results: [],
      hasMore: false,
      hasSearched: Boolean(state.filters.query.trim())
    }));

    if (get().filters.query.trim()) {
      await get().search();
    } else {
      await get().refreshStatus();
    }
  },
  clearDirectoryScope: () =>
    set((state) => ({
      activeDirectoryScope: null,
      contextLoadingState: null,
      results: [],
      hasMore: false,
      hasSearched: false,
      filters: {
        ...state.filters,
        drive: undefined,
        rootPath: undefined,
        directoryScope: undefined,
        offset: 0
      }
    })),
  setQuery: (query) =>
    set((state) => ({
      filters: { ...state.filters, query, offset: 0 },
      error: null,
      ...(query.trim() ? {} : { results: [], hasSearched: false, hasMore: false, contextLoadingState: null })
    })),
  setRootPath: (rootPath) =>
    set((state) => ({
      filters: buildScopedFilters(state.filters, state.activeDirectoryScope, rootPath),
      error: null,
      results: [],
      hasMore: false,
      hasSearched: Boolean(state.filters.query.trim())
    })),
  search: async ({ append = false } = {}) => {
    const state = get();
    const query = state.filters.query.trim();
    const limit = state.filters.limit ?? DEFAULT_PAGE_SIZE;
    const offset = append ? state.results.length : 0;

    if (!query) {
      set({
        results: [],
        hasSearched: false,
        hasMore: false,
        error: null,
        loading: false,
        loadingMore: false,
        contextLoadingState: state.activeDirectoryScope ? "indexing" : null
      });
      return;
    }

    const searchId = state.activeSearchId + 1;
    set({
      activeSearchId: searchId,
      error: null,
      hasSearched: true,
      contextLoadingState: !append && state.results.length === 0 ? "searching" : state.contextLoadingState,
      ...(append ? { loadingMore: true } : { loading: true, loadingMore: false })
    });

    try {
      const response = await api.searchFiles({
        ...get().filters,
        query,
        limit,
        offset
      });

      if (get().activeSearchId !== searchId) {
        return;
      }

      set((current) => ({
        results: append ? [...current.results, ...response.items] : response.items,
        hasMore: response.hasMore,
        loading: false,
        loadingMore: false,
        hasSearched: true,
        error: null,
        filters: { ...current.filters, offset }
      }));

      const status = await get().refreshStatus();
      if (get().activeSearchId !== searchId) {
        return;
      }
      set({
        contextLoadingState: status?.isIndexing && get().activeDirectoryScope ? "indexing" : null
      });
    } catch (error) {
      if (get().activeSearchId !== searchId) {
        return;
      }
      set({
        loading: false,
        loadingMore: false,
        hasSearched: true,
        contextLoadingState: null,
        error: error instanceof Error ? error.message : String(error)
      });
    }
  },
  loadMore: async () => {
    const state = get();
    if (state.loading || state.loadingMore || !state.hasMore) {
      return;
    }
    await state.search({ append: true });
  },
  refreshStatus: async () => {
    set({ statusLoading: true });
    try {
      const status = await api.getStatus();
      set((state) => ({
        ...(state.settings ? { settings: { ...state.settings, status } } : {}),
        statusLoading: false,
        contextLoadingState:
          state.activeDirectoryScope && status.isIndexing
            ? state.contextLoadingState ?? "indexing"
            : state.contextLoadingState === "indexing"
              ? null
              : state.contextLoadingState
      }));
      return status;
    } catch (error) {
      set({ statusLoading: false, error: error instanceof Error ? error.message : String(error) });
      return undefined;
    }
  },
  setExternalError: (message) => set({ error: message, contextLoadingState: null }),
  clearResults: () =>
    set({
      results: [],
      hasSearched: false,
      hasMore: false,
      error: null,
      loading: false,
      loadingMore: false,
      activeDirectoryScope: null,
      contextLoadingState: null,
      filters: { ...DEFAULT_FILTERS }
    })
}));
