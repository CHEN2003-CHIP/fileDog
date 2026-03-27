import { useEffect } from "react";
import { FiltersBar } from "./components/FiltersBar";
import { ResultsList } from "./components/ResultsList";
import { SearchBar } from "./components/SearchBar";
import { SettingsPanel } from "./components/SettingsPanel";
import { StatusBar } from "./components/StatusBar";
import { useAppStore } from "./store/useAppStore";

function App() {
  const { initialize, view, setView, settings } = useAppStore((state) => ({
    initialize: state.initialize,
    view: state.view,
    setView: state.setView,
    settings: state.settings
  }));

  useEffect(() => {
    void initialize();
  }, [initialize]);

  return (
    <div className="min-h-screen bg-[radial-gradient(circle_at_top,_#ffffff,_#e9eff8_58%,_#d7e5fb)] px-6 py-8 text-ink">
      <div className="mx-auto grid max-w-6xl gap-6">
        <header className="flex flex-wrap items-center justify-between gap-4">
          <div>
            <div className="text-sm font-semibold uppercase tracking-[0.28em] text-accent">FileDog</div>
            <h1 className="mt-2 text-3xl font-bold tracking-tight">Fast local file search that stays out of your way.</h1>
            <p className="mt-2 max-w-2xl text-sm text-slate-600">
              Search file names, filter by type or root, and recover the index without leaving the desktop app.
            </p>
          </div>
          <div className="flex rounded-2xl border border-line bg-white p-1">
            <button
              className={`rounded-2xl px-4 py-2 text-sm font-semibold ${view === "search" ? "bg-ink text-white" : "text-slate-600"}`}
              onClick={() => setView("search")}
            >
              Search
            </button>
            <button
              className={`rounded-2xl px-4 py-2 text-sm font-semibold ${view === "settings" ? "bg-ink text-white" : "text-slate-600"}`}
              onClick={() => setView("settings")}
            >
              Settings
            </button>
          </div>
        </header>

        <StatusBar />

        {view === "search" ? (
          <>
            <SearchBar />
            <FiltersBar />
            <ResultsList />
          </>
        ) : (
          <SettingsPanel />
        )}

        {!settings?.roots.length ? (
          <div className="rounded-3xl border border-dashed border-line bg-white/80 p-5 text-sm text-slate-500">
            Add at least one root directory in Settings to begin indexing.
          </div>
        ) : null}
      </div>
    </div>
  );
}

export default App;
