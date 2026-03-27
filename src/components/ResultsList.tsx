import { useState } from "react";
import { api } from "../lib/tauri";
import { useAppStore } from "../store/useAppStore";

function formatBytes(bytes: number) {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const power = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  return `${(bytes / 1024 ** power).toFixed(power === 0 ? 0 : 1)} ${units[power]}`;
}

export function ResultsList() {
  const results = useAppStore((state) => state.results);
  const loading = useAppStore((state) => state.loading);
  const loadingMore = useAppStore((state) => state.loadingMore);
  const hasMore = useAppStore((state) => state.hasMore);
  const error = useAppStore((state) => state.error);
  const hasSearched = useAppStore((state) => state.hasSearched);
  const settings = useAppStore((state) => state.settings);
  const activeDirectoryScope = useAppStore((state) => state.activeDirectoryScope);
  const loadMore = useAppStore((state) => state.loadMore);
  const [expandedPath, setExpandedPath] = useState<string | null>(null);

  const handleScroll = async (event: React.UIEvent<HTMLDivElement>) => {
    const viewport = event.currentTarget;
    const nearBottom = viewport.scrollTop + viewport.clientHeight >= viewport.scrollHeight - 120;
    if (nearBottom && hasMore && !loadingMore) {
      await loadMore();
    }
  };

  if (error) {
    return <div className="result-feedback error-state">{error}</div>;
  }

  if (!hasSearched && !settings?.status.isIndexing) {
    return null;
  }

  if (!hasSearched && settings?.status.isIndexing) {
    return <div className="result-feedback">Indexing files in the background...</div>;
  }

  if (loading && results.length === 0) {
    return <div className="result-feedback">Searching...</div>;
  }

  if (!loading && results.length === 0) {
    return (
      <div className="result-feedback">
        {activeDirectoryScope ? "No matching files in the current directory tree." : "No matching files."}
      </div>
    );
  }

  return (
    <div className="results-panel">
      {settings?.status.isIndexing ? (
        <div className="results-status">Indexing is still running. Results may be incomplete.</div>
      ) : null}
      <div className="results-scroll results-scroll-natural" onScroll={(event) => void handleScroll(event)}>
        <div className="results-list">
          {results.map((item) => {
            const expanded = expandedPath === item.path;
            return (
              <div key={item.path} className={expanded ? "result-card expanded" : "result-card"}>
                <button
                  type="button"
                  className="result-row"
                  onClick={() => setExpandedPath((current) => (current === item.path ? null : item.path))}
                  title={item.path}
                >
                  <div className="result-main">
                    <div className="result-name">{item.fileName}</div>
                    <div className="result-path">{item.path}</div>
                  </div>
                  <div className="result-meta">
                    <span>{item.drive}</span>
                    <span>{item.isDir ? "Folder" : formatBytes(item.size)}</span>
                    <span>{new Date(item.modifiedAt).toLocaleString()}</span>
                  </div>
                </button>

                {expanded ? (
                  <div className="result-actions">
                    <button type="button" className="result-action secondary" onClick={() => api.openParent(item.path)}>
                      Open in folder
                    </button>
                    {!item.isDir ? (
                      <button type="button" className="result-action primary" onClick={() => api.openFile(item.path)}>
                        Open file
                      </button>
                    ) : null}
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      </div>
      {loadingMore ? <div className="results-more">Loading more results...</div> : null}
      {!hasMore && results.length > 0 ? <div className="results-more">End of results.</div> : null}
    </div>
  );
}
