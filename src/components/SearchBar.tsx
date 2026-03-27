import { FormEvent } from "react";
import { useAppStore } from "../store/useAppStore";

type SearchBarProps = {
  onOpenSettings: () => void;
};

export function SearchBar({ onOpenSettings }: SearchBarProps) {
  const filters = useAppStore((state) => state.filters);
  const loading = useAppStore((state) => state.loading);
  const setQuery = useAppStore((state) => state.setQuery);
  const search = useAppStore((state) => state.search);

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    await search();
  };

  return (
    <form className="mx-auto flex w-full max-w-5xl items-center gap-4" onSubmit={handleSubmit}>
      <button
        type="button"
        onClick={onOpenSettings}
        className="search-icon-button shrink-0"
        title="Settings"
      >
        Root
      </button>
      <div className="search-shell flex-1">
        <input
          className="search-input"
          value={filters.query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Search file name or suffix"
        />
        <button type="submit" disabled={loading} className="search-submit">
          {loading ? "..." : "Search"}
        </button>
      </div>
    </form>
  );
}
