import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  Calendar,
  CheckCircle2,
  ClipboardCheck,
  Clock,
  Eye,
  ListChecks,
  Lock,
  RefreshCw,
  Search,
  Users,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  MyWorkItem,
  MyWorkResponse,
  MyWorkSummary,
  OrganizationItemType,
  Priority,
} from '../types';
import { formatShortUpdated, isLocalOverdue } from '../utils/dateUtils';
import { resolveItemTypeMeta } from '../utils/itemMeta';

type MyWorkTab = 'assigned' | 'overdue' | 'watching';

interface MyWorkViewProps {
  organizationId: string;
  userId: string;
  orgItemTypes: OrganizationItemType[];
  hasActiveBoard: boolean;
  refreshTrigger: number;
  onBackToBoard: () => void;
  onOpenItem: (boardId: string, itemId: string) => void;
  onOpenTeamTriage: () => void;
  onSummaryLoaded?: (summary: MyWorkSummary) => void;
}

const PRIORITY_BADGE: Record<Priority, string> = {
  low: 'bg-slate-100 text-slate-700 dark:bg-slate-700/70 dark:text-slate-300',
  medium:
    'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300',
  high: 'bg-orange-100 text-orange-800 dark:bg-orange-950/60 dark:text-orange-300',
  critical: 'bg-red-100 text-red-800 dark:bg-red-950/70 dark:text-red-300',
};

export function MyWorkView({
  organizationId,
  userId,
  orgItemTypes,
  hasActiveBoard,
  refreshTrigger,
  onBackToBoard,
  onOpenItem,
  onOpenTeamTriage,
  onSummaryLoaded,
}: MyWorkViewProps) {
  const fetchSeqRef = useRef(0);
  const onSummaryLoadedRef = useRef(onSummaryLoaded);
  onSummaryLoadedRef.current = onSummaryLoaded;

  const [data, setData] = useState<MyWorkResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [activeTab, setActiveTab] = useState<MyWorkTab>('assigned');
  const [includeDone, setIncludeDone] = useState(false);
  const [textFilter, setTextFilter] = useState('');
  const [boardFilter, setBoardFilter] = useState('');

  const loadMyWork = useCallback(async (withDone: boolean) => {
    const seq = ++fetchSeqRef.current;
    setLoading(true);
    setError(null);
    try {
      const res = await api.getMyWork({ include_done: withDone, due_days: 14 });
      if (fetchSeqRef.current !== seq) return;
      setData(res);
      onSummaryLoadedRef.current?.(res.summary);
    } catch (err) {
      if (fetchSeqRef.current !== seq) return;
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to load My Work dashboard.'
      );
    } finally {
      if (fetchSeqRef.current === seq) {
        setLoading(false);
      }
    }
  }, []);

  // Prevent unmounted in-flight fetches from overwriting App summary state after org/demo switch
  useEffect(() => {
    const seqRef = fetchSeqRef;
    return () => {
      seqRef.current += 1;
    };
  }, []);

  // Reset filters when user or organization changes
  useEffect(() => {
    setData(null);
    setTextFilter('');
    setBoardFilter('');
    setActiveTab('assigned');
  }, [organizationId, userId]);

  useEffect(() => {
    void loadMyWork(includeDone);
  }, [organizationId, userId, includeDone, refreshTrigger, loadMyWork]);

  const overdueAssignedItems = useMemo(() => {
    if (!data) return [];
    return data.assigned_to_me.filter((item) =>
      isLocalOverdue(item.due_date, item.is_done_column, null)
    );
  }, [data]);

  const availableBoards = useMemo(() => {
    if (!data) return [];
    const map = new Map<string, { id: string; name: string; visibility: string }>();
    for (const item of [...data.assigned_to_me, ...data.watching]) {
      if (!map.has(item.board_id)) {
        map.set(item.board_id, {
          id: item.board_id,
          name: item.board_name,
          visibility: item.board_visibility,
        });
      }
    }
    return Array.from(map.values()).sort((a, b) => a.name.localeCompare(b.name));
  }, [data]);

  // Clear board filter if selected board is no longer present in dataset
  useEffect(() => {
    if (boardFilter && !availableBoards.some((b) => b.id === boardFilter)) {
      setBoardFilter('');
    }
  }, [boardFilter, availableBoards]);

  const displayedItems = useMemo<MyWorkItem[]>(() => {
    if (!data) return [];
    const base =
      activeTab === 'assigned'
        ? data.assigned_to_me
        : activeTab === 'overdue'
          ? overdueAssignedItems
          : data.watching;

    const q = textFilter.trim().toLowerCase();
    return base.filter((item) => {
      if (boardFilter && item.board_id !== boardFilter) return false;
      if (q) {
        const hay =
          `${item.title} ${item.board_name} ${item.column_name} ${item.sprint_name ?? ''} ${item.assignee_team_name ?? ''}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [data, activeTab, overdueAssignedItems, boardFilter, textFilter]);

  const summary = data?.summary;
  const localOverdueCount = data
    ? overdueAssignedItems.length
    : (summary?.overdue_count ?? 0);

  return (
    <div className="mx-auto max-w-[1600px] px-4 sm:px-6 py-5 space-y-5">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="flex items-center gap-2">
            <ClipboardCheck className="h-5 w-5 text-[#C59B27] dark:text-[#D4AF37]" />
            <h1 className="text-base sm:text-lg font-semibold text-slate-900 dark:text-slate-100">
              My Work
            </h1>
          </div>
          <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
            Assigned cards, deadlines, watched work, and team triage across all
            boards you can access.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={loading}
            onClick={() => void loadMyWork(includeDone)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27]/70 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
            <span>Refresh</span>
          </button>
          {hasActiveBoard && (
            <button
              type="button"
              onClick={onBackToBoard}
              className="inline-flex items-center gap-1.5 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 transition-colors"
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              <span>Back to Board</span>
            </button>
          )}
        </div>
      </div>

      {/* Summary Metric Cards */}
      <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-3">
        <button
          type="button"
          onClick={() => setActiveTab('assigned')}
          className={`rounded-xl border p-3.5 text-left transition-colors ${
            activeTab === 'assigned'
              ? 'border-[#C59B27] bg-white dark:bg-[#2A323D] ring-1 ring-[#C59B27]/30'
              : 'border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] hover:border-[#C59B27]/60'
          }`}
        >
          <div className="flex items-center justify-between text-[11px] font-medium text-slate-500 dark:text-slate-400">
            <span>Assigned Open</span>
            <ClipboardCheck className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
          </div>
          <div className="mt-1.5 text-2xl font-semibold font-mono text-slate-900 dark:text-slate-100">
            {summary ? summary.assigned_open : '—'}
          </div>
        </button>

        <button
          type="button"
          onClick={() => setActiveTab('overdue')}
          className={`rounded-xl border p-3.5 text-left transition-colors ${
            activeTab === 'overdue'
              ? 'border-rose-500 bg-white dark:bg-[#2A323D] ring-1 ring-rose-500/30'
              : 'border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] hover:border-rose-400/70'
          }`}
        >
          <div className="flex items-center justify-between text-[11px] font-medium text-slate-500 dark:text-slate-400">
            <span>Overdue</span>
            <AlertTriangle
              className={`h-3.5 w-3.5 ${
                localOverdueCount > 0
                  ? 'text-rose-500'
                  : 'text-slate-400 dark:text-slate-500'
              }`}
            />
          </div>
          <div
            className={`mt-1.5 text-2xl font-semibold font-mono ${
              localOverdueCount > 0
                ? 'text-rose-600 dark:text-rose-400'
                : 'text-slate-900 dark:text-slate-100'
            }`}
          >
            {summary ? localOverdueCount : '—'}
          </div>
        </button>

        <button
          type="button"
          onClick={() => setActiveTab('assigned')}
          className="rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] hover:border-[#C59B27]/60 p-3.5 text-left transition-colors"
        >
          <div className="flex items-center justify-between text-[11px] font-medium text-slate-500 dark:text-slate-400">
            <span>Due in 14d</span>
            <Clock className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
          </div>
          <div className="mt-1.5 text-2xl font-semibold font-mono text-slate-900 dark:text-slate-100">
            {summary ? summary.due_soon_count : '—'}
          </div>
        </button>

        <button
          type="button"
          onClick={() => setActiveTab('watching')}
          className={`rounded-xl border p-3.5 text-left transition-colors ${
            activeTab === 'watching'
              ? 'border-[#C59B27] bg-white dark:bg-[#2A323D] ring-1 ring-[#C59B27]/30'
              : 'border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] hover:border-[#C59B27]/60'
          }`}
        >
          <div className="flex items-center justify-between text-[11px] font-medium text-slate-500 dark:text-slate-400">
            <span>Watching</span>
            <Eye className="h-3.5 w-3.5 text-sky-600 dark:text-sky-400" />
          </div>
          <div className="mt-1.5 text-2xl font-semibold font-mono text-slate-900 dark:text-slate-100">
            {summary ? summary.watching_open : '—'}
          </div>
        </button>

        <button
          type="button"
          disabled={!summary || summary.team_triage_count === 0}
          onClick={onOpenTeamTriage}
          className={`rounded-xl border p-3.5 text-left transition-colors ${
            summary && summary.team_triage_count > 0
              ? 'border-[#C59B27]/60 bg-[#C59B27]/[0.06] dark:bg-[#D4AF37]/10 hover:border-[#C59B27] cursor-pointer'
              : 'border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] opacity-75 cursor-default'
          }`}
        >
          <div className="flex items-center justify-between text-[11px] font-medium text-slate-500 dark:text-slate-400">
            <span>Team Triage</span>
            <Users className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
          </div>
          <div className="mt-1.5 flex items-baseline justify-between gap-2">
            <span className="text-2xl font-semibold font-mono text-slate-900 dark:text-slate-100">
              {summary ? summary.team_triage_count : '—'}
            </span>
            {summary && summary.team_triage_count > 0 && (
              <span className="text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                Open queue →
              </span>
            )}
          </div>
        </button>
      </div>

      {/* Filter Bar & List Container */}
      <div className="rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] shadow-sm overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/80 dark:border-slate-700/70 bg-[#F8F9FA]/80 dark:bg-[#232A33]/80 px-4 py-2.5">
          <div
            role="tablist"
            aria-label="My Work sections"
            className="inline-flex items-center rounded-lg border border-slate-200 dark:border-slate-600 bg-white dark:bg-[#1E242B] p-0.5"
          >
            {(
              [
                {
                  id: 'assigned',
                  label: 'Assigned to Me',
                  count: data?.assigned_to_me.length ?? 0,
                },
                {
                  id: 'overdue',
                  label: 'Overdue',
                  count: overdueAssignedItems.length,
                },
                {
                  id: 'watching',
                  label: 'Watching',
                  count: data?.watching.length ?? 0,
                },
              ] as const
            ).map((tab) => {
              const selected = activeTab === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  onClick={() => setActiveTab(tab.id)}
                  className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                    selected
                      ? 'bg-[#C59B27] dark:bg-[#D4AF37] text-slate-950 font-semibold'
                      : 'text-slate-600 dark:text-slate-300 hover:text-slate-900 dark:hover:text-slate-100'
                  }`}
                >
                  <span>{tab.label}</span>
                  <span
                    className={`rounded-full px-1.5 py-0.2 text-[10px] font-mono ${
                      selected
                        ? 'bg-black/15 text-slate-950'
                        : 'bg-slate-200/80 dark:bg-slate-700 text-slate-700 dark:text-slate-200'
                    }`}
                  >
                    {tab.count}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
              <input
                type="text"
                aria-label="Filter My Work items"
                value={textFilter}
                onChange={(e) => setTextFilter(e.target.value)}
                placeholder="Filter cards…"
                className="w-40 sm:w-48 rounded-lg border border-slate-200 dark:border-slate-600 bg-white dark:bg-[#1E242B] pl-8 pr-2.5 py-1 text-xs text-slate-800 dark:text-slate-100 placeholder:text-slate-400 focus:border-[#C59B27] focus:outline-none"
              />
            </div>

            <select
              aria-label="Filter My Work by board"
              value={boardFilter}
              onChange={(e) => setBoardFilter(e.target.value)}
              className="rounded-lg border border-slate-200 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1 text-xs text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none max-w-[190px]"
            >
              <option value="">All Boards</option>
              {availableBoards.map((b) => (
                <option key={b.id} value={b.id}>
                  {b.visibility === 'restricted' ? '🔒 ' : ''}
                  {b.name}
                </option>
              ))}
            </select>

            <label className="inline-flex items-center gap-1.5 text-xs text-slate-600 dark:text-slate-300 cursor-pointer select-none pl-1">
              <input
                type="checkbox"
                checked={includeDone}
                onChange={(e) => setIncludeDone(e.target.checked)}
                className="h-3.5 w-3.5 rounded accent-[#C59B27]"
              />
              <span>Include Done</span>
            </label>
          </div>
        </div>

        {error && (
          <div
            role="alert"
            className="m-4 flex items-center justify-between gap-2 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3.5 py-2.5 text-xs text-red-700 dark:text-red-300"
          >
            <span>{error}</span>
            <button
              type="button"
              onClick={() => void loadMyWork(includeDone)}
              className="rounded-md border border-red-400/70 bg-white/80 dark:bg-red-950/60 px-2.5 py-1 font-semibold hover:bg-red-100 dark:hover:bg-red-900/50"
            >
              Retry
            </button>
          </div>
        )}

        {!error && loading && !data && (
          <div className="px-6 py-12 text-center text-xs text-slate-500 dark:text-slate-400">
            Loading your cross-board work…
          </div>
        )}

        {!error && data && displayedItems.length === 0 && (
          <div className="px-6 py-12 text-center space-y-1.5">
            <CheckCircle2 className="h-6 w-6 mx-auto text-emerald-500/80" />
            <p className="text-xs font-medium text-slate-700 dark:text-slate-200">
              {textFilter || boardFilter
                ? 'No cards match your current My Work filters.'
                : activeTab === 'overdue'
                  ? 'Nothing overdue — you are all caught up.'
                  : activeTab === 'watching'
                    ? 'No watched cards right now.'
                    : 'No open cards assigned to you.'}
            </p>
            {(textFilter || boardFilter) && (
              <button
                type="button"
                onClick={() => {
                  setTextFilter('');
                  setBoardFilter('');
                }}
                className="mt-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1 text-xs font-semibold text-slate-950"
              >
                Clear filters
              </button>
            )}
          </div>
        )}

        {!error && displayedItems.length > 0 && (
          <div className="divide-y divide-slate-100 dark:divide-slate-700/60">
            {displayedItems.map((item) => {
              const typeInfo = resolveItemTypeMeta(
                item.item_type,
                orgItemTypes
              );
              const TypeIcon = typeInfo.icon;
              const overdue = isLocalOverdue(
                item.due_date,
                item.is_done_column,
                null
              );
              const allSubtasksDone =
                item.subtask_total > 0 &&
                item.subtask_done >= item.subtask_total;

              return (
                <button
                  key={`${activeTab}:${item.id}`}
                  type="button"
                  onClick={() => onOpenItem(item.board_id, item.id)}
                  className="flex w-full flex-col sm:flex-row sm:items-center justify-between gap-2.5 px-4 py-3 text-left hover:bg-slate-50/90 dark:hover:bg-[#232A33]/70 transition-colors focus:outline-none focus-visible:bg-[#C59B27]/10"
                >
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="inline-flex items-center gap-1 rounded bg-slate-100 dark:bg-[#1E242B] border border-slate-200/70 dark:border-slate-700/70 px-1.5 py-0.5 text-[10px] font-medium text-slate-700 dark:text-slate-300">
                        {item.board_visibility === 'restricted' && (
                          <Lock className="h-2.5 w-2.5 text-[#C59B27] dark:text-[#D4AF37]" />
                        )}
                        {item.board_name}
                      </span>
                      <span
                        className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${
                          item.is_done_column
                            ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
                            : 'bg-slate-100 text-slate-600 dark:bg-slate-700/70 dark:text-slate-300'
                        }`}
                      >
                        {item.column_name}
                      </span>
                      <span
                        className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${typeInfo.badgeClass}`}
                      >
                        <TypeIcon className="h-2.5 w-2.5" />
                        {typeInfo.label}
                      </span>
                      <span
                        className={`rounded px-1.5 py-0.5 text-[10px] font-semibold capitalize ${PRIORITY_BADGE[item.priority]}`}
                      >
                        {item.priority}
                      </span>
                    </div>

                    <div className="text-xs sm:text-sm font-medium text-slate-900 dark:text-slate-100 truncate">
                      {item.title}
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-2 shrink-0 text-[11px] text-slate-500 dark:text-slate-400">
                    {item.sprint_name && (
                      <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-2 py-0.5 text-[10px] max-w-[120px] truncate">
                        {item.sprint_name}
                      </span>
                    )}
                    {item.assignee_team_name && (
                      <span className="inline-flex items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-2 py-0.5 text-[10px] max-w-[130px] truncate">
                        <Users className="h-2.5 w-2.5 text-[#C59B27] dark:text-[#D4AF37]" />
                        {item.assignee_team_name}
                      </span>
                    )}
                    {item.subtask_total > 0 && (
                      <span
                        title={`${item.subtask_done} of ${item.subtask_total} subtasks done`}
                        className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-semibold ${
                          allSubtasksDone
                            ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
                            : 'bg-slate-100 text-slate-700 dark:bg-[#1E242B] dark:text-slate-200'
                        }`}
                      >
                        <ListChecks className="h-3 w-3" />
                        {item.subtask_done}/{item.subtask_total}
                      </span>
                    )}
                    {item.due_date && (
                      <span
                        className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-mono font-medium ${
                          overdue
                            ? 'bg-rose-100 text-rose-800 dark:bg-rose-950/60 dark:text-rose-300'
                            : 'bg-slate-100 text-slate-600 dark:bg-[#1E242B] dark:text-slate-300'
                        }`}
                      >
                        <Calendar className="h-2.5 w-2.5" />
                        {item.due_date}
                      </span>
                    )}
                    <span className="font-mono text-[10px] text-slate-400 dark:text-slate-500">
                      {formatShortUpdated(item.updated_at)}
                    </span>
                  </div>
                </button>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
