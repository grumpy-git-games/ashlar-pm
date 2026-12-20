import { useMemo } from 'react';
import {
  Activity,
  Calendar,
  CalendarDays,
  Columns3,
  FilePlus2,
  FileText,
  Lock,
  MessageSquareText,
  Settings,
  Table2,
  TrendingDown,
} from 'lucide-react';
import type {
  BoardCategory,
  BoardStateResponse,
  BoardViewMode,
  BurndownResponse,
  CardTemplate,
  Sprint,
  TeamWithMembers,
} from '../types';
import { getAccentBadgeClass, getAccentDotClass } from '../utils/itemMeta';
import { BurndownChart } from './BurndownChart';

interface BoardHeaderProps {
  boardState: BoardStateResponse;
  categories: BoardCategory[];
  sprints: Sprint[];
  teams: TeamWithMembers[];
  selectedSprintId: string;
  activeView: BoardViewMode;
  burndown: BurndownResponse | null;
  showBurndown: boolean;
  toggling: boolean;
  onChangeView: (view: BoardViewMode) => void;
  onSelectSprint: (sprintId: string) => void;
  onToggleBurndown: () => void;
  onOpenSprintManager: () => void;
  onOpenDiscussion: () => void;
  onOpenReleaseNotes: () => void;
  onOpenSettings: () => void;
  onToggleGamification: (enabled: boolean) => Promise<void>;
  templates?: CardTemplate[];
  onInstantiateTemplate?: (template: CardTemplate) => Promise<void> | void;
}

export function BoardHeader({
  boardState,
  categories,
  sprints,
  teams,
  selectedSprintId,
  activeView,
  burndown,
  showBurndown,
  toggling,
  onChangeView,
  onSelectSprint,
  onToggleBurndown,
  onOpenSprintManager,
  onOpenDiscussion,
  onOpenReleaseNotes,
  onOpenSettings,
  onToggleGamification,
  templates = [],
  onInstantiateTemplate,
}: BoardHeaderProps) {
  const { board, columns, items, untriaged_feedback_count, total_feedback_count } =
    boardState;

  const { doneCount, totalItems, milestonePct, triagedCount, triagePct } =
    useMemo(() => {
      const doneColIds = new Set(
        columns.filter((c) => c.is_done_column).map((c) => c.id)
      );
      const activeItems = items.filter((i) => !i.archived_at);
      const scopedItems = selectedSprintId
        ? activeItems.filter((i) => i.sprint_id === selectedSprintId)
        : activeItems;
      const total = scopedItems.length;
      const done = scopedItems.filter((i) => doneColIds.has(i.column_id)).length;
      const mPct = total === 0 ? 0 : Math.round((done / total) * 100);

      const triaged = Math.max(0, total_feedback_count - untriaged_feedback_count);
      const tPct =
        total_feedback_count === 0
          ? 100
          : Math.round((triaged / total_feedback_count) * 100);

      return {
        doneCount: done,
        totalItems: total,
        milestonePct: mPct,
        triagedCount: triaged,
        triagePct: tPct,
      };
    }, [
      columns,
      items,
      selectedSprintId,
      untriaged_feedback_count,
      total_feedback_count,
    ]);

  const activeOrSelectedSprint = useMemo(() => {
    if (selectedSprintId) {
      return sprints.find((s) => s.id === selectedSprintId) ?? null;
    }
    return sprints.find((s) => s.status === 'active') ?? sprints[0] ?? null;
  }, [sprints, selectedSprintId]);

  const category = useMemo(
    () =>
      board.category_id
        ? categories.find((c) => c.id === board.category_id) ?? null
        : null,
    [board.category_id, categories]
  );

  const restrictedLabel = useMemo(() => {
    if (board.visibility !== 'restricted') return null;
    const nameById = new Map(teams.map((t) => [t.id, t.name]));
    const teamNames = (board.allowed_team_ids ?? [])
      .map((id) => nameById.get(id))
      .filter((name): name is string => Boolean(name));
    const namedCount = (board.allowed_user_ids ?? []).length;
    const parts: string[] = [];
    if (teamNames.length > 0) parts.push(teamNames.join(', '));
    if (namedCount > 0) {
      parts.push(`${namedCount} ${namedCount === 1 ? 'member' : 'members'}`);
    }
    return parts.length > 0
      ? `Confidential · ${parts.join(' + ')}`
      : 'Confidential · Owner only';
  }, [board.visibility, board.allowed_team_ids, board.allowed_user_ids, teams]);

  return (
    <div className="border-b border-slate-200/80 dark:border-slate-700/70 bg-white/70 dark:bg-[#232A33]/70">
      <div className="mx-auto max-w-[1600px] px-4 sm:px-6 py-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h1 className="text-sm font-semibold text-slate-900 dark:text-slate-100 truncate">
                {board.name}
              </h1>
              {category && (
                <span
                  className={`inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[10px] font-semibold ${getAccentBadgeClass(category.color)}`}
                >
                  <span
                    className={`h-1.5 w-1.5 rounded-full ${getAccentDotClass(category.color)}`}
                  />
                  {category.name}
                </span>
              )}
              {restrictedLabel && (
                <span
                  title="Confidential board: hidden from non-member admins and non-members; org Owner retains recovery access"
                  className="inline-flex items-center gap-1 rounded-full border border-[#C59B27]/40 bg-[#C59B27]/10 dark:bg-[#D4AF37]/15 px-2 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]"
                >
                  <Lock className="h-2.5 w-2.5" />
                  {restrictedLabel}
                </span>
              )}
            </div>
            {board.description && (
              <p className="text-xs text-slate-500 dark:text-slate-400 truncate mt-0.5">
                {board.description}
              </p>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {/* Multi-View Switcher (Kanban | Table | Calendar) */}
            <div
              role="tablist"
              aria-label="Board view"
              className="inline-flex items-center rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] p-0.5"
            >
              {(
                [
                  { id: 'kanban', label: 'Kanban', icon: Columns3 },
                  { id: 'table', label: 'Table', icon: Table2 },
                  { id: 'calendar', label: 'Calendar', icon: CalendarDays },
                ] as const
              ).map(({ id, label, icon: Icon }) => {
                const selected = activeView === id;
                return (
                  <button
                    key={id}
                    type="button"
                    role="tab"
                    aria-selected={selected}
                    aria-label={`${label} view`}
                    title={`${label} view`}
                    onClick={() => onChangeView(id)}
                    className={`inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-[#C59B27] ${
                      selected
                        ? 'bg-[#C59B27] dark:bg-[#D4AF37] text-slate-950 font-semibold shadow-sm'
                        : 'text-slate-600 dark:text-slate-300 hover:text-slate-900 dark:hover:text-slate-100'
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5 shrink-0" />
                    <span className="hidden sm:inline">{label}</span>
                  </button>
                );
              })}
            </div>

            {/* New from Template quick picker */}
            {templates.length > 0 && onInstantiateTemplate && (
              <div className="relative flex items-center">
                <FilePlus2 className="pointer-events-none absolute left-2 h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                <select
                  aria-label="New card from template"
                  defaultValue=""
                  onChange={(e) => {
                    const tplId = e.target.value;
                    e.target.value = '';
                    const found = templates.find((t) => t.id === tplId);
                    if (found) void onInstantiateTemplate(found);
                  }}
                  className="rounded-lg border border-[#C59B27]/50 dark:border-[#D4AF37]/50 bg-[#F8F9FA] dark:bg-[#1E242B] pl-7 pr-2.5 py-1 text-xs font-medium text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                >
                  <option value="" disabled>
                    From Template…
                  </option>
                  {templates.map((t) => (
                    <option key={t.id} value={t.id}>
                      {t.name}
                    </option>
                  ))}
                </select>
              </div>
            )}

            {/* Sprint Selector */}
            <div className="flex items-center gap-1.5">
              <select
                aria-label="Filter by sprint"
                value={selectedSprintId}
                onChange={(e) => onSelectSprint(e.target.value)}
                className="rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] px-2.5 py-1 text-xs font-medium text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              >
                <option value="">All Items</option>
                {sprints.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name} ({s.status})
                  </option>
                ))}
              </select>

              <button
                type="button"
                onClick={onOpenSprintManager}
                className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
              >
                <Calendar className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                <span>Sprints</span>
              </button>

              {activeOrSelectedSprint && (
                <button
                  type="button"
                  onClick={onToggleBurndown}
                  className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors ${
                    showBurndown
                      ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37]'
                      : 'border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] text-slate-700 dark:text-slate-200 hover:border-[#C59B27]/70'
                  }`}
                >
                  <TrendingDown className="h-3.5 w-3.5" />
                  <span>Burndown</span>
                </button>
              )}
            </div>

            <button
              type="button"
              onClick={onOpenDiscussion}
              title="Board Discussion & Notes Feed"
              className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
            >
              <MessageSquareText className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
              <span className="hidden sm:inline">Discussion</span>
            </button>

            <button
              type="button"
              onClick={onOpenReleaseNotes}
              title="Export Markdown Release Notes"
              className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
            >
              <FileText className="h-3.5 w-3.5 text-slate-500 dark:text-slate-400" />
              <span className="hidden md:inline">Release Notes</span>
            </button>

            <button
              type="button"
              onClick={onOpenSettings}
              title="Board settings, Custom Columns, Custom Fields & Confidential Access"
              className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
            >
              <Settings className="h-3.5 w-3.5 text-slate-500 dark:text-slate-400" />
              <span className="hidden sm:inline">Settings</span>
            </button>

            <label className="inline-flex items-center gap-2 cursor-pointer select-none pl-1">
              <span className="inline-flex items-center gap-1 text-xs font-medium text-slate-600 dark:text-slate-300">
                <Activity className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                <span className="hidden lg:inline">Health</span>
              </span>
              <button
                type="button"
                role="switch"
                aria-label="Toggle Health & Progress bar"
                aria-checked={board.gamification_enabled}
                disabled={toggling}
                onClick={() => void onToggleGamification(!board.gamification_enabled)}
                className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors focus:outline-none focus:ring-2 focus:ring-[#C59B27]/60 disabled:opacity-60 ${
                  board.gamification_enabled
                    ? 'bg-[#C59B27] dark:bg-[#D4AF37]'
                    : 'bg-slate-300 dark:bg-slate-600'
                }`}
              >
                <span
                  className={`inline-block h-3.5 w-3.5 transform rounded-full bg-white dark:bg-[#1E242B] shadow-sm transition-transform ${
                    board.gamification_enabled ? 'translate-x-4' : 'translate-x-1'
                  }`}
                />
              </button>
            </label>
          </div>
        </div>

        {board.gamification_enabled && (
          <div className="mt-3 grid grid-cols-1 md:grid-cols-2 gap-3 pt-3 border-t border-slate-200/70 dark:border-slate-700/60">
            <div className="rounded-lg border border-slate-200/80 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5">
              <div className="flex items-center justify-between text-xs mb-1.5">
                <span className="font-medium text-slate-700 dark:text-slate-200">
                  Milestone Progress
                </span>
                <span className="font-mono text-[11px] text-slate-600 dark:text-slate-300">
                  {doneCount} / {totalItems} done ({milestonePct}%)
                </span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700/80">
                <div
                  className="h-full rounded-full bg-[#C59B27] dark:bg-[#D4AF37] transition-all duration-300"
                  style={{ width: `${milestonePct}%` }}
                />
              </div>
            </div>

            <div className="rounded-lg border border-slate-200/80 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5">
              <div className="flex items-center justify-between text-xs mb-1.5">
                <span className="font-medium text-slate-700 dark:text-slate-200">
                  Triage Inbox Health
                </span>
                <span className="font-mono text-[11px] text-slate-600 dark:text-slate-300">
                  {untriaged_feedback_count === 0
                    ? `Inbox clear (${triagePct}%)`
                    : `${triagedCount} / ${total_feedback_count} triaged · ${untriaged_feedback_count} waiting`}
                </span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700/80">
                <div
                  className="h-full rounded-full bg-emerald-600 dark:bg-emerald-500 transition-all duration-300"
                  style={{ width: `${triagePct}%` }}
                />
              </div>
            </div>
          </div>
        )}

        {showBurndown && burndown && (
          <BurndownChart key={burndown.sprint.id} burndown={burndown} />
        )}
      </div>
    </div>
  );
}
