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
  const error = useAppStore((state) => state.error);
  const hasSearched = useAppStore((state) => state.hasSearched);

  if (error) {
    return <div className="result-feedback error-state">{error}</div>;
  }

  if (!hasSearched) {
    return null;
  }

  if (!loading && results.length === 0) {
    return <div className="result-feedback">No matching files.</div>;
  }

  return (
    <div className="results-panel">
      <ul className="results-list">
        {results.map((item) => (
          <li key={item.path}>
            <button className="result-row" onClick={() => api.openFile(item.path)} title={item.path}>
              <div className="result-main">
                <div className="result-name">{item.fileName}</div>
                <div className="result-path">{item.path}</div>
              </div>
              <div className="result-meta">
                <span>{item.isDir ? "Folder" : formatBytes(item.size)}</span>
                <span>{new Date(item.modifiedAt).toLocaleString()}</span>
              </div>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
