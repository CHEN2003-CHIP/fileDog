import { FormEvent, useEffect, useState } from "react";
import { api } from "../lib/tauri";
import { useAppStore } from "../store/useAppStore";

type SettingsPanelProps = {
  open: boolean;
  onClose: () => void;
};

export function SettingsPanel({ open, onClose }: SettingsPanelProps) {
  const [rootInput, setRootInput] = useState("");
  const settings = useAppStore((state) => state.settings);
  const initialize = useAppStore((state) => state.initialize);

  useEffect(() => {
    if (!open || !settings || settings.roots.length > 0 || rootInput) {
      return;
    }

    void api.getDefaultRoot().then((root) => {
      if (root) {
        setRootInput(root);
      }
    });
  }, [open, settings, rootInput]);

  if (!open || !settings) {
    return null;
  }

  const handleRootSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (!rootInput.trim()) return;
    await api.addIndexRoot(rootInput.trim());
    setRootInput("");
    await initialize();
  };

  return (
    <div className="settings-overlay" onClick={onClose}>
      <div className="settings-modal" onClick={(event) => event.stopPropagation()}>
        <div className="settings-header">
          <div>
            <div className="settings-title">Roots</div>
            <div className="settings-subtitle">Choose which directories FileDog can search.</div>
          </div>
          <button className="settings-close" onClick={onClose}>
            Close
          </button>
        </div>

        <form className="settings-form" onSubmit={handleRootSubmit}>
          <input
            value={rootInput}
            onChange={(event) => setRootInput(event.target.value)}
            placeholder="C:/"
            className="settings-input"
          />
          <button className="settings-add">Add</button>
        </form>

        <div className="settings-list">
          {settings.roots.length === 0 ? (
            <div className="settings-empty">No roots configured yet.</div>
          ) : (
            settings.roots.map((root) => (
              <div key={root} className="settings-row">
                <span>{root}</span>
                <button
                  className="settings-remove"
                  onClick={async () => {
                    await api.removeIndexRoot(root);
                    await initialize();
                  }}
                >
                  Remove
                </button>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
