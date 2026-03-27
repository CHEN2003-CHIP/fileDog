export type SearchResult = {
  path: string;
  fileName: string;
  extension: string | null;
  size: number;
  modifiedAt: string;
  isDir: boolean;
  rootPath: string;
  score: number;
};

export type SearchFilters = {
  query: string;
  extension?: string;
  rootPath?: string;
  limit?: number;
};

export type SettingsSnapshot = {
  roots: string[];
  excludes: string[];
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
