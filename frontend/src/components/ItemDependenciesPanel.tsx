import { useEffect, useMemo, useState } from 'react';
import {
  Ban,
  CheckCircle2,
  Circle,
  Link2,
  Loader2,
  Plus,
  Search,
  Trash2,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type { DependencyItem, Item, ItemDependenciesResponse } from '../types';
import { getAccentDotClass } from '../utils/itemMeta';

interface ItemDependenciesPanelProps {
  itemId: string;
  boardItems: Item[];
  onNavigateItem?: (itemId: string) => void;
  onDependenciesChanged?: (openBlockerCount: number) => void;
  compact?: boolean;
}

export function ItemDependenciesPanel({
  itemId,
  boardItems,
  onNavigateItem,
  onDependenciesChanged,
  compact = false,
}: ItemDependenciesPanelProps) {
  const [deps, setDeps] = useState<ItemDependenciesResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [query, setQuery] = useState('');

  useEffect(() => {
    let active = true;
    setDeps(null);
    setPickerOpen(false);
    setQuery('');
    setLoading(true);
    setError(null);
    api
      .listItemDependencies(itemId)
      .then((res) => {
        if (!active) return;
        setDeps(res);
      })
      .catch((err) => {
        if (!active) return;
        setError(
          err instanceof ApiError ? err.message : 'Failed to load dependencies'
        );
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [itemId]);

  const existingBlockerIds = useMemo(
    () => new Set((deps?.blockers ?? []).map((b) => b.id)),
    [deps]
  );

  const candidates = useMemo(() => {
    const q = query.trim().toLowerCase();
    return boardItems
      .filter(
        (candidate) =>
          candidate.id !== itemId &&
          !candidate.archived_at &&
          !existingBlockerIds.has(candidate.id)
      )
      .filter((candidate) =>
        q ? candidate.title.toLowerCase().includes(q) : true
      )
      .slice(0, 12);
  }, [boardItems, itemId, existingBlockerIds, query]);

  async function handleAddBlocker(blockerId: string) {
    setBusy(true);
    setError(null);
    try {
      const updated = await api.addItemDependency(itemId, blockerId);
      setDeps(updated);
      setPickerOpen(false);
      setQuery('');
      onDependenciesChanged?.(updated.open_blocker_count);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Could not add blocker'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleRemoveBlocker(blockerId: string) {
    setBusy(true);
    setError(null);
    try {
      await api.removeItemDependency(itemId, blockerId);
      const updated = await api.listItemDependencies(itemId);
      setDeps(updated);
      onDependenciesChanged?.(updated.open_blocker_count);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Could not remove blocker'
      );
    } finally {
      setBusy(false);
    }
  }

  function renderDepRow(dep: DependencyItem, removable: boolean) {
    const isResolved = dep.is_done_column || Boolean(dep.archived_at);
    return (
      <div
        key={dep.id}
        className="flex items-center justify-between gap-2 rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700/80 dark:bg-[#1E242B]"
      >
        <div className="flex min-w-0 flex-1 items-center gap-2">
          {isResolved ? (
            <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-emerald-600 dark:text-emerald-400" />
          ) : (
            <Circle className="h-3.5 w-3.5 shrink-0 text-amber-500 dark:text-amber-400" />
          )}
          {dep.color && (
            <span
              className={`h-2 w-2 shrink-0 rounded-full ${getAccentDotClass(dep.color)}`}
            />
          )}
          <button
            type="button"
            onClick={() => onNavigateItem?.(dep.id)}
            disabled={!onNavigateItem}
            className={`truncate text-left font-medium transition-colors ${
              onNavigateItem
                ? 'hover:text-[#C59B27] dark:hover:text-[#D4AF37]'
                : ''
            } ${
              isResolved
                ? 'text-slate-500 line-through dark:text-slate-400'
                : 'text-slate-800 dark:text-slate-100'
            }`}
          >
            {dep.title}
          </button>
          <span className="shrink-0 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
            {dep.archived_at ? 'Archived' : dep.column_name}
          </span>
        </div>
        {removable && (
          <button
            type="button"
            disabled={busy}
            onClick={() => handleRemoveBlocker(dep.id)}
            title="Remove blocker"
            aria-label={`Remove blocker ${dep.title}`}
            className="shrink-0 rounded p-1 text-slate-400 transition-colors hover:bg-rose-50 hover:text-rose-600 disabled:opacity-50 dark:hover:bg-rose-950/40 dark:hover:text-rose-300"
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
        )}
      </div>
    );
  }

  return (
    <div className={compact ? 'space-y-2.5' : 'space-y-3'}>
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5">
          <Link2 className="h-3.5 w-3.5 text-slate-500 dark:text-slate-400" />
          <h4 className="text-xs font-semibold uppercase tracking-wide text-slate-600 dark:text-slate-300">
            Dependencies
          </h4>
          {deps && deps.open_blocker_count > 0 && (
            <span className="inline-flex items-center gap-1 rounded-full border border-rose-200 bg-rose-50 px-1.5 py-0.5 text-[10px] font-semibold text-rose-700 dark:border-rose-800/70 dark:bg-rose-950/50 dark:text-rose-300">
              <Ban className="h-2.5 w-2.5" />
              Blocked ({deps.open_blocker_count})
            </span>
          )}
        </div>
        <button
          type="button"
          onClick={() => setPickerOpen((prev) => !prev)}
          className="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-700 transition-colors hover:border-[#C59B27] hover:text-[#8c6b12] dark:border-slate-700 dark:bg-[#2A323D] dark:text-slate-200 dark:hover:border-[#D4AF37] dark:hover:text-[#D4AF37]"
        >
          <Plus className="h-3 w-3" />
          Add blocker
        </button>
      </div>

      {error && (
        <div className="rounded-md border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-xs text-rose-700 dark:border-rose-800/70 dark:bg-rose-950/40 dark:text-rose-300">
          {error}
        </div>
      )}

      {pickerOpen && (
        <div className="space-y-1.5 rounded-md border border-slate-200 bg-slate-50 p-2 dark:border-slate-700 dark:bg-[#1E242B]">
          <div className="relative">
            <Search className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search same-board cards..."
              className="w-full rounded border border-slate-200 bg-white py-1 pl-7 pr-2 text-xs text-slate-800 focus:border-[#C59B27] focus:outline-none dark:border-slate-600 dark:bg-[#2A323D] dark:text-slate-100"
            />
          </div>
          <div className="max-h-36 space-y-1 overflow-y-auto">
            {candidates.length === 0 ? (
              <p className="px-2 py-1.5 text-[11px] text-slate-500 dark:text-slate-400">
                No matching cards available.
              </p>
            ) : (
              candidates.map((cand) => (
                <button
                  key={cand.id}
                  type="button"
                  disabled={busy}
                  onClick={() => handleAddBlocker(cand.id)}
                  className="flex w-full items-center gap-2 rounded px-2 py-1 text-left text-xs text-slate-700 transition-colors hover:bg-slate-200/70 disabled:opacity-50 dark:text-slate-200 dark:hover:bg-slate-700/70"
                >
                  {cand.color && (
                    <span
                      className={`h-2 w-2 shrink-0 rounded-full ${getAccentDotClass(cand.color)}`}
                    />
                  )}
                  <span className="truncate">{cand.title}</span>
                </button>
              ))
            )}
          </div>
        </div>
      )}

      {loading ? (
        <div className="flex items-center gap-1.5 text-xs text-slate-500 dark:text-slate-400">
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
          Loading dependencies...
        </div>
      ) : (
        <div className="space-y-2.5">
          {deps && deps.blockers.length > 0 && (
            <div className="space-y-1">
              <div className="text-[11px] font-medium text-slate-500 dark:text-slate-400">
                Blocked by ({deps.blockers.length})
              </div>
              <div className="space-y-1">
                {deps.blockers.map((b) => renderDepRow(b, true))}
              </div>
            </div>
          )}

          {deps && deps.blocking.length > 0 && (
            <div className="space-y-1">
              <div className="text-[11px] font-medium text-slate-500 dark:text-slate-400">
                Blocking ({deps.blocking.length})
              </div>
              <div className="space-y-1">
                {deps.blocking.map((b) => renderDepRow(b, false))}
              </div>
            </div>
          )}

          {deps && deps.blockers.length === 0 && deps.blocking.length === 0 && (
            <p className="text-xs text-slate-500 dark:text-slate-400">
              No linked blockers or dependent cards.
            </p>
          )}
        </div>
      )}
    </div>
  );
}
