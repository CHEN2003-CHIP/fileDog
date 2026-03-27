import { FormEvent, useEffect, useMemo } from "react";
import { useAppStore } from "../store/useAppStore";

type SearchBarProps = {
  onOpenSettings: () => void;
};

const SEARCH_DEBOUNCE_MS = 180;

function getRootLabel(path: string) {
  const parts = path.split("/").filter(Boolean);
  const tail = parts[parts.length - 1];
  return tail ?? path;
}

export function SearchBar({ onOpenSettings }: SearchBarProps) {
  const filters = useAppStore((state) => state.filters);
  const loading = useAppStore((state) => state.loading);
  const settings = useAppStore((state) => state.settings);
  const activeDirectoryScope = useAppStore((state) => state.activeDirectoryScope);
  const setQuery = useAppStore((state) => state.setQuery);
  const setRootPath = useAppStore((state) => state.setRootPath);
  const search = useAppStore((state) => state.search);

  const rootOptions = useMemo(() => {
    const roots = settings?.roots ?? [];
    if (!activeDirectoryScope || roots.includes(activeDirectoryScope)) {
      return roots;
    }
    return [activeDirectoryScope, ...roots];
  }, [activeDirectoryScope, settings?.roots]);

  const rootFilterEnabled = Boolean(filters.rootPath);
  const canFilterByRoot = rootOptions.length > 0;

  useEffect(() => {
    if (!filters.query.trim()) {
      return;
    }

    const timer = window.setTimeout(() => {
      void search();
    }, SEARCH_DEBOUNCE_MS);

    return () => {
      window.clearTimeout(timer);
    };
  }, [filters.query, filters.rootPath, filters.directoryScope, search]);

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    await search();
  };

  const handleToggleRootFilter = () => {
    if (!canFilterByRoot) {
      return;
    }
    setRootPath(rootFilterEnabled ? undefined : activeDirectoryScope ?? rootOptions[0]);
  };

  return (
    <div className="search-stack">
      <form className="mx-auto flex w-full max-w-5xl items-center gap-4" onSubmit={handleSubmit}>
        <button
          type="button"
          onClick={onOpenSettings}
          className="search-icon-button shrink-0"
          title="Settings"
        >
          Roots
        </button>
        <div className="search-shell flex-1">
          <input
            className="search-input"
            value={filters.query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={activeDirectoryScope ? "Search this directory tree" : "Search file or folder name"}
          />
          <button type="submit" disabled={loading} className="search-submit">
            {loading ? "..." : "Search"}
          </button>
        </div>
      </form>

      <div className="root-filter-row">
        <button
          type="button"
          className={rootFilterEnabled ? "root-filter-toggle active" : "root-filter-toggle"}
          disabled={!canFilterByRoot}
          onClick={handleToggleRootFilter}
        >
          {rootFilterEnabled ? "Root on" : "Root off"}
        </button>
        <select
          className="root-filter-select"
          value={filters.rootPath ?? ""}
          disabled={!rootFilterEnabled || !canFilterByRoot}
          onChange={(event) => setRootPath(event.target.value || undefined)}
        >
          <option value="">All indexed roots</option>
          {rootOptions.map((root) => (
            <option key={root} value={root}>
              {root === activeDirectoryScope ? `[Current] ${root}` : `${getRootLabel(root)} - ${root}`}
            </option>
          ))}
        </select>
      </div>
    </div>
  );
}
