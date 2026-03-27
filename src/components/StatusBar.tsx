import { useAppStore } from "../store/useAppStore";

export function StatusBar() {
  const settings = useAppStore((state) => state.settings);

  if (!settings) return null;

  const { status } = settings;

  return (
    <div className="grid gap-3 rounded-3xl border border-line bg-white p-4 md:grid-cols-4">
      <div>
        <div className="text-xs uppercase tracking-wide text-slate-500">Indexed files</div>
        <div className="text-lg font-semibold text-ink">{status.totalFiles.toLocaleString()}</div>
      </div>
      <div>
        <div className="text-xs uppercase tracking-wide text-slate-500">Roots</div>
        <div className="text-lg font-semibold text-ink">{status.rootsCount}</div>
      </div>
      <div>
        <div className="text-xs uppercase tracking-wide text-slate-500">Excludes</div>
        <div className="text-lg font-semibold text-ink">{status.excludesCount}</div>
      </div>
      <div>
        <div className="text-xs uppercase tracking-wide text-slate-500">Index state</div>
        <div className={`text-lg font-semibold ${status.isIndexing ? "text-accent" : "text-success"}`}>
          {status.isIndexing ? "Indexing" : "Idle"}
        </div>
      </div>
    </div>
  );
}
