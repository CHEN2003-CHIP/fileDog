import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { LoadingOverlay } from "./components/LoadingOverlay";
import { ResultsList } from "./components/ResultsList";
import { SearchBar } from "./components/SearchBar";
import { SettingsPanel } from "./components/SettingsPanel";
import { useAppStore } from "./store/useAppStore";

function App() {
  const initialize = useAppStore((state) => state.initialize);
  const applyPendingDirectoryScope = useAppStore((state) => state.applyPendingDirectoryScope);
  const activateDirectoryScope = useAppStore((state) => state.activateDirectoryScope);
  const setExternalError = useAppStore((state) => state.setExternalError);
  const settings = useAppStore((state) => state.settings);
  const search = useAppStore((state) => state.search);
  const clearResults = useAppStore((state) => state.clearResults);
  const clearDirectoryScope = useAppStore((state) => state.clearDirectoryScope);
  const activeDirectoryScope = useAppStore((state) => state.activeDirectoryScope);
  const filters = useAppStore((state) => state.filters);
  const [settingsOpen, setSettingsOpen] = useState(false);

  useEffect(() => {
    void Promise.all([initialize(), applyPendingDirectoryScope()]);
  }, [applyPendingDirectoryScope, initialize]);

  useEffect(() => {
    let stopIndexListener: (() => void) | undefined;
    let stopScopeListener: (() => void) | undefined;
    let stopScopeErrorListener: (() => void) | undefined;

    void listen("index-updated", () => {
      void initialize();
      if (filters.query.trim()) {
        void search();
      }
    }).then((dispose) => {
      stopIndexListener = dispose;
    });

    void listen<string>("directory-scope-requested", (event) => {
      void activateDirectoryScope(event.payload);
    }).then((dispose) => {
      stopScopeListener = dispose;
    });

    void listen<string>("directory-scope-error", (event) => {
      setExternalError(event.payload);
    }).then((dispose) => {
      stopScopeErrorListener = dispose;
    });

    return () => {
      stopIndexListener?.();
      stopScopeListener?.();
      stopScopeErrorListener?.();
    };
  }, [activateDirectoryScope, filters.query, initialize, search, setExternalError]);

  return (
    <div className="landing-shell">
      <div className="orb orb-blue" />
      <div className="orb orb-green" />
      <div className="orb orb-red" />
      <div className="orb orb-yellow" />

      <main className="landing-main">
        <div className="brand-lockup">
          <div className="brand-mark">F</div>
          <div className="brand-word">FileDog</div>
        </div>

        <div className="search-zone">
          <SearchBar onOpenSettings={() => setSettingsOpen(true)} />
          {activeDirectoryScope ? (
            <div className="scope-banner">
              <div>
                <div className="scope-label">Current directory tree</div>
                <div className="scope-path">{activeDirectoryScope}</div>
              </div>
              <button className="scope-clear" onClick={clearDirectoryScope}>
                Back to global search
              </button>
            </div>
          ) : !settings?.roots.length ? (
            <div className="hint-line">Add a root first. Then you can search by directory when you need a narrower scope.</div>
          ) : null}
        </div>

        <ResultsList />
      </main>

      <SettingsPanel open={settingsOpen} onClose={() => setSettingsOpen(false)} />
      <LoadingOverlay />

      <button className="brand-reset" onClick={clearResults} title="Clear results">
        Reset
      </button>
    </div>
  );
}

export default App;
