import { useAppStore } from "../store/useAppStore";

const LOADING_COPY: Record<string, string> = {
  resolving: "Reading the current directory...",
  searching: "Searching files in the current directory tree..."
};

export function LoadingOverlay() {
  const contextLoadingState = useAppStore((state) => state.contextLoadingState);

  if (!contextLoadingState || contextLoadingState === "indexing") {
    return null;
  }

  return (
    <div className="loading-overlay" role="status" aria-live="polite">
      <div className="loading-card">
        <div className="dog-runner" aria-hidden="true">
          <div className="dog-body">
            <div className="dog-ear" />
            <div className="dog-head">
              <div className="dog-eye" />
              <div className="dog-nose" />
            </div>
            <div className="dog-tail" />
            <div className="dog-leg dog-leg-front" />
            <div className="dog-leg dog-leg-back" />
          </div>
          <div className="dog-ground" />
        </div>
        <div className="loading-title">FileDog is running</div>
        <div className="loading-copy">{LOADING_COPY[contextLoadingState]}</div>
      </div>
    </div>
  );
}
