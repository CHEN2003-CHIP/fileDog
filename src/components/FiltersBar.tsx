import { useMemo } from "react";
import { useAppStore } from "../store/useAppStore";

export function FiltersBar() {
  const { settings, filters, setExtensionFilter, setRootFilter, search } = useAppStore((state) => ({
    settings: state.settings,
    filters: state.filters,
    setExtensionFilter: state.setExtensionFilter,
    setRootFilter: state.setRootFilter,
    search: state.search
  }));

  const extensions = useMemo(() => ["", "ts", "tsx", "js", "json", "md", "txt", "png", "jpg"], []);

  return (
    <div className="grid gap-3 rounded-3xl border border-line bg-white p-4 md:grid-cols-2">
      <label className="grid gap-2 text-sm text-slate-600">
        <span>Filter by extension</span>
        <select
          value={filters.extension ?? ""}
          className="rounded-2xl border border-line bg-mist px-4 py-3 outline-none"
          onChange={async (event) => {
            setExtensionFilter(event.target.value);
            await search();
          }}
        >
          {extensions.map((extension) => (
            <option key={extension || "all"} value={extension}>
              {extension ? `.${extension}` : "All types"}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-2 text-sm text-slate-600">
        <span>Filter by root</span>
        <select
          value={filters.rootPath ?? ""}
          className="rounded-2xl border border-line bg-mist px-4 py-3 outline-none"
          onChange={async (event) => {
            setRootFilter(event.target.value);
            await search();
          }}
        >
          <option value="">All indexed roots</option>
          {(settings?.roots ?? []).map((root) => (
            <option key={root} value={root}>
              {root}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
