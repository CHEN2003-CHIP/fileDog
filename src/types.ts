export type SearchResult = {
  path: string;
  drive: string;
  fileName: string;
  extension: string | null;
  size: number;
  modifiedAt: string;
  isDir: boolean;
  rootPath: string;
  score: number;
};

export type SearchResponse = {
  items: SearchResult[];
  hasMore: boolean;
};

export type SearchFilters = {
  query: string;
  extension?: string;
  rootPath?: string;
  drive?: string;
  directoryScope?: string;
  limit?: number;
  offset?: number;
};

export type SettingsSnapshot = {
  roots: string[];
  excludes: string[];
  indexedDrives: string[];
  status: IndexStatus;
};

export type IndexStatus = {
  totalFiles: number;
  totalDirs: number;
  rootsCount: number;
  excludesCount: number;
  isIndexing: boolean;
  lastIndexedAt: string | null;
  lastError: string | null;
};

export type LoadingState = "resolving" | "indexing" | "searching" | null;