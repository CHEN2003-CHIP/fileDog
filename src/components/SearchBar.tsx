import { FormEvent } from "react";
import { useAppStore } from "../store/useAppStore";

export function SearchBar() {
  const { filters, loading, setQuery, search } = useAppStore((state) => ({
    filters: state.filters,
    loading: state.loading,
    setQuery: state.setQuery,
    search: state.search
  }));

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    await search();
  };

  return (
    <form className="rounded-3xl border border-line bg-white p-3 shadow-panel" onSubmit={handleSubmit}>
      <div className="flex items-center gap-3">
        <input
          className="w-full bg-transparent px-4 py-4 text-lg outline-none placeholder:text-slate-400"
          value={filters.query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Search file names..."
        />
        <button
          type="submit"
          disabled={loading}
          className="rounded-2xl bg-accent px-5 py-3 text-sm font-semibold text-white transition hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-60"
        >
          {loading ? "Searching..." : "Search"}
        </button>
      </div>
    </form>
  );
}
