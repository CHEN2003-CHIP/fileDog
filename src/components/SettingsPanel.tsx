import { FormEvent, useState } from "react";
import { api } from "../lib/tauri";
import { useAppStore } from "../store/useAppStore";

export function SettingsPanel() {
  const [rootInput, setRootInput] = useState("");
  const [excludeInput, setExcludeInput] = useState("");
  const { settings, initialize } = useAppStore((state) => ({
    settings: state.settings,
    initialize: state.initialize
  }));

  const handleRootSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (!rootInput.trim()) return;
    await api.addIndexRoot(rootInput.trim());
    setRootInput("");
    await initialize();
  };

  const handleExcludeSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (!excludeInput.trim()) return;
    await api.addExcludeRule(excludeInput.trim());
    setExcludeInput("");
    await initialize();
  };

  if (!settings) return null;

  return (
    <div className="grid gap-6">
      <section className="grid gap-4 rounded-3xl border border-line bg-white p-5 shadow-panel">
        <div>
          <h2 className="text-lg font-semibold text-ink">Indexed roots</h2>
          <p className="text-sm text-slate-500">Only manually added directories are indexed in v0.1.</p>
        </div>
        <form className="flex gap-3" onSubmit={handleRootSubmit}>
          <input
            value={rootInput}
            onChange={(event) => setRootInput(event.target.value)}
            placeholder="E:\\Projects"
            className="w-full rounded-2xl border border-line bg-mist px-4 py-3 outline-none"
          />
          <button className="rounded-2xl bg-accent px-4 py-3 font-semibold text-white">Add</button>
        </form>
        <ul className="grid gap-2">
          {settings.roots.map((root) => (
            <li key={root} className="flex items-center justify-between rounded-2xl border border-line px-4 py-3">
              <span className="truncate text-sm text-ink">{root}</span>
              <button
                className="text-sm font-semibold text-danger"
                onClick={async () => {
                  await api.removeIndexRoot(root);
                  await initialize();
                }}
              >
                Remove
              </button>
            </li>
          ))}
        </ul>
      </section>

      <section className="grid gap-4 rounded-3xl border border-line bg-white p-5 shadow-panel">
        <div>
          <h2 className="text-lg font-semibold text-ink">Exclude rules</h2>
          <p className="text-sm text-slate-500">FileDog also ignores `node_modules`, `.git`, `dist`, `target` by default.</p>
        </div>
        <form className="flex gap-3" onSubmit={handleExcludeSubmit}>
          <input
            value={excludeInput}
            onChange={(event) => setExcludeInput(event.target.value)}
            placeholder="E:\\Projects\\legacy\\vendor"
            className="w-full rounded-2xl border border-line bg-mist px-4 py-3 outline-none"
          />
          <button className="rounded-2xl bg-accent px-4 py-3 font-semibold text-white">Add</button>
        </form>
        <ul className="grid gap-2">
          {settings.excludes.map((path) => (
            <li key={path} className="flex items-center justify-between rounded-2xl border border-line px-4 py-3">
              <span className="truncate text-sm text-ink">{path}</span>
              <button
                className="text-sm font-semibold text-danger"
                onClick={async () => {
                  await api.removeExcludeRule(path);
                  await initialize();
                }}
              >
                Remove
              </button>
            </li>
          ))}
        </ul>
      </section>

      <section className="grid gap-4 rounded-3xl border border-line bg-white p-5 shadow-panel">
        <div>
          <h2 className="text-lg font-semibold text-ink">Recovery</h2>
          <p className="text-sm text-slate-500">Use this when the index looks stale or corrupted.</p>
        </div>
        <button
          className="w-fit rounded-2xl border border-line px-4 py-3 font-semibold text-ink"
          onClick={async () => {
            await api.rebuildIndex();
            await initialize();
          }}
        >
          Rebuild index
        </button>
      </section>
    </div>
  );
}
