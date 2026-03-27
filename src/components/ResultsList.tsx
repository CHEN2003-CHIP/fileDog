import { api } from "../lib/tauri";
import { useAppStore } from "../store/useAppStore";

function formatBytes(bytes: number) {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const power = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  return `${(bytes / 1024 ** power).toFixed(power === 0 ? 0 : 1)} ${units[power]}`;
}

export function ResultsList() {
  const { results, loading, error } = useAppStore((state) => ({
    results: state.results,
    loading: state.loading,
    error: state.error
  }));

  if (error) {
    return <div className="rounded-3xl border border-rose-200 bg-rose-50 p-4 text-sm text-danger">{error}</div>;
  }

  if (!loading && results.length === 0) {
    return (
      <div className="rounded-3xl border border-dashed border-line bg-white/80 p-10 text-center text-sm text-slate-500">
        No files matched the current filters.
      </div>
    );
  }

  return (
    <div className="overflow-hidden rounded-3xl border border-line bg-white shadow-panel">
      <div className="grid grid-cols-[minmax(0,2fr)_130px_180px] gap-3 border-b border-line px-5 py-3 text-xs font-semibold uppercase tracking-wide text-slate-500">
        <div>File</div>
        <div>Size</div>
        <div>Modified</div>
      </div>
      <ul className="max-h-[56vh] overflow-auto">
        {results.map((item) => (
          <li
            key={item.path}
            className="grid grid-cols-[minmax(0,2fr)_130px_180px] gap-3 border-b border-slate-100 px-5 py-4 transition hover:bg-accentSoft/70"
          >
            <button
              className="min-w-0 text-left"
              onDoubleClick={() => api.openFile(item.path)}
              onClick={() => api.openParent(item.path)}
              title="Single click opens parent folder, double click opens file"
            >
              <div className="truncate text-sm font-semibold text-ink">{item.fileName}</div>
              <div className="truncate text-xs text-slate-500">{item.path}</div>
            </button>
            <div className="text-sm text-slate-600">{item.isDir ? "Folder" : formatBytes(item.size)}</div>
            <div className="text-sm text-slate-600">{new Date(item.modifiedAt).toLocaleString()}</div>
          </li>
        ))}
      </ul>
    </div>
  );
}
