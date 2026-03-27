import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ResultsList } from "./components/ResultsList";
import { SearchBar } from "./components/SearchBar";
import { SettingsPanel } from "./components/SettingsPanel";
import { useAppStore } from "./store/useAppStore";

function App() {
  const initialize = useAppStore((state) => state.initialize);
  const settings = useAppStore((state) => state.settings);
  const search = useAppStore((state) => state.search);
  const clearResults = useAppStore((state) => state.clearResults);
  const [settingsOpen, setSettingsOpen] = useState(false);

  useEffect(() => {
    void initialize();
  }, [initialize]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;

    void listen("index-updated", () => {
      void initialize();
      void search();
    }).then((dispose) => {
      unlisten = dispose;
    });

    return () => {
      unlisten?.();
    };
  }, [initialize, search]);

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
          {!settings?.roots.length ? <div className="hint-line">Set a root first before searching.</div> : null}
        </div>

        <ResultsList />
      </main>

      <SettingsPanel open={settingsOpen} onClose={() => setSettingsOpen(false)} />

      <button className="brand-reset" onClick={clearResults} title="Clear results">
        Reset
      </button>
    </div>
  );
}

export default App;
