import { useMemo, useState } from 'react';
import {
  Ban,
  Calendar,
  CheckCircle2,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  FilterX,
  Plus,
  User,
} from 'lucide-react';
import type { AccentColor, BoardStateResponse, Item, Priority } from '../types';
import {
  addDaysLocal,
  formatLocalDateIso,
  getLocalTodayIso,
  isLocalOverdue,
  startOfWeekSunday,
} from '../utils/dateUtils';
import {
  getAccentBorderLeftClass,
  getAccentDotClass,
  resolveItemTypeMeta,
} from '../utils/itemMeta';

type CalendarMode = 'month' | 'week';

interface BoardCalendarViewProps {
  boardState: BoardStateResponse;
  allBoardItems: Item[];
  memberNameById: Map<string, string>;
  memberColorById?: Map<string, AccentColor | null>;
  onAddCardWithDate: (dueDateIso: string) => void;
  onEditCard: (item: Item) => void;
  onResetFilters?: () => void;
}

const WEEKDAY_LABELS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MAX_CARDS_PER_MONTH_CELL = 3;

const PRIORITY_CARD_ACCENT: Record<Priority, string> = {
  critical:
    'border-l-2 border-l-red-500 bg-red-50/70 dark:bg-red-950/35 text-slate-900 dark:text-slate-100',
  high: 'border-l-2 border-l-orange-500 bg-orange-50/60 dark:bg-orange-950/30 text-slate-900 dark:text-slate-100',
  medium:
    'border-l-2 border-l-[#C59B27] dark:border-l-[#D4AF37] bg-[#F8F9FA] dark:bg-[#1E242B] text-slate-900 dark:text-slate-100',
  low: 'border-l-2 border-l-slate-400 bg-slate-50 dark:bg-[#1E242B]/80 text-slate-800 dark:text-slate-200',
};

const PRIORITY_BADGE: Record<Priority, string> = {
  low: 'bg-slate-100 text-slate-700 dark:bg-slate-700/70 dark:text-slate-300',
  medium:
    'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300',
  high: 'bg-orange-100 text-orange-800 dark:bg-orange-950/60 dark:text-orange-300',
  critical: 'bg-red-100 text-red-800 dark:bg-red-950/70 dark:text-red-300',
};

export function BoardCalendarView({
  boardState,
  allBoardItems,
  memberNameById,
  memberColorById,
  onAddCardWithDate,
  onEditCard,
  onResetFilters,
}: BoardCalendarViewProps) {
  const [mode, setMode] = useState<CalendarMode>('month');
  const [anchorDate, setAnchorDate] = useState<Date>(() => {
    const now = new Date();
    return new Date(now.getFullYear(), now.getMonth(), now.getDate());
  });
  const [expandedDayIsos, setExpandedDayIsos] = useState<Set<string>>(
    () => new Set()
  );
  const [unscheduledOpen, setUnscheduledOpen] = useState(true);

  const todayIso = getLocalTodayIso();

  const columnById = useMemo(
    () => new Map(boardState.columns.map((c) => [c.id, c])),
    [boardState.columns]
  );

  const { itemsByDate, unscheduledItems } = useMemo(() => {
    const byDate = new Map<string, Item[]>();
    const unscheduled: Item[] = [];
    for (const item of boardState.items) {
      if (item.due_date) {
        const list = byDate.get(item.due_date) ?? [];
        list.push(item);
        byDate.set(item.due_date, list);
      } else {
        unscheduled.push(item);
      }
    }
    const priorityRank: Record<Priority, number> = {
      critical: 0,
      high: 1,
      medium: 2,
      low: 3,
    };
    for (const list of byDate.values()) {
      list.sort((a, b) => {
        const pa = priorityRank[a.priority] ?? 9;
        const pb = priorityRank[b.priority] ?? 9;
        if (pa !== pb) return pa - pb;
        return a.title.localeCompare(b.title);
      });
    }
    return { itemsByDate: byDate, unscheduledItems: unscheduled };
  }, [boardState.items]);

  const calendarDays = useMemo(() => {
    if (mode === 'week') {
      const start = startOfWeekSunday(anchorDate);
      return Array.from({ length: 7 }, (_, i) => {
        const date = addDaysLocal(start, i);
        return {
          date,
          iso: formatLocalDateIso(date),
          inCurrentMonth: true,
        };
      });
    }

    const firstOfMonth = new Date(
      anchorDate.getFullYear(),
      anchorDate.getMonth(),
      1
    );
    const lastOfMonth = new Date(
      anchorDate.getFullYear(),
      anchorDate.getMonth() + 1,
      0
    );
    const gridStart = startOfWeekSunday(firstOfMonth);
    const totalDays =
      Math.ceil(
        (firstOfMonth.getDay() + lastOfMonth.getDate()) / 7
      ) * 7;

    return Array.from({ length: totalDays }, (_, i) => {
      const date = addDaysLocal(gridStart, i);
      return {
        date,
        iso: formatLocalDateIso(date),
        inCurrentMonth: date.getMonth() === anchorDate.getMonth(),
      };
    });
  }, [mode, anchorDate]);

  const headerLabel = useMemo(() => {
    if (mode === 'month') {
      return anchorDate.toLocaleDateString(undefined, {
        month: 'long',
        year: 'numeric',
      });
    }
    const start = calendarDays[0]?.date;
    const end = calendarDays[calendarDays.length - 1]?.date;
    if (!start || !end) return '';
    const startStr = start.toLocaleDateString(undefined, {
      month: 'short',
      day: 'numeric',
    });
    const endStr = end.toLocaleDateString(undefined, {
      month: 'short',
      day: 'numeric',
      year: 'numeric',
    });
    return `${startStr} – ${endStr}`;
  }, [mode, anchorDate, calendarDays]);

  function handlePrev() {
    if (mode === 'month') {
      setAnchorDate(
        (d) => new Date(d.getFullYear(), d.getMonth() - 1, 1)
      );
    } else {
      setAnchorDate((d) => addDaysLocal(d, -7));
    }
  }

  function handleNext() {
    if (mode === 'month') {
      setAnchorDate(
        (d) => new Date(d.getFullYear(), d.getMonth() + 1, 1)
      );
    } else {
      setAnchorDate((d) => addDaysLocal(d, 7));
    }
  }

  function handleToday() {
    const now = new Date();
    setAnchorDate(new Date(now.getFullYear(), now.getMonth(), now.getDate()));
  }

  function toggleExpandDay(iso: string) {
    setExpandedDayIsos((prev) => {
      const next = new Set(prev);
      if (next.has(iso)) next.delete(iso);
      else next.add(iso);
      return next;
    });
  }

  const allFilteredOut =
    allBoardItems.length > 0 && boardState.items.length === 0;

  return (
    <div className="mx-auto max-w-[1600px] px-4 sm:px-6 pt-4 pb-8 space-y-4">
      {allFilteredOut && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[#C59B27]/40 dark:border-[#D4AF37]/40 bg-[#C59B27]/10 dark:bg-[#D4AF37]/10 px-4 py-2.5 text-xs text-slate-800 dark:text-slate-100">
          <div className="flex items-center gap-2">
            <FilterX className="h-4 w-4 text-[#8c6b12] dark:text-[#D4AF37] shrink-0" />
            <span>
              No cards match the active filters ({allBoardItems.length}{' '}
              {allBoardItems.length === 1 ? 'card' : 'cards'} hidden on this
              board).
            </span>
          </div>
          {onResetFilters && (
            <button
              type="button"
              onClick={onResetFilters}
              className="rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1 text-xs font-semibold text-slate-950 transition-colors"
            >
              Reset filters
            </button>
          )}
        </div>
      )}

      {/* Calendar Controls Bar */}
      <div className="rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] shadow-sm overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/80 dark:border-slate-700/70 bg-[#F8F9FA]/80 dark:bg-[#232A33]/80 px-4 py-2.5">
          <div className="flex items-center gap-2">
            <div className="inline-flex items-center rounded-lg border border-slate-200 dark:border-slate-600 bg-white dark:bg-[#1E242B] p-0.5">
              <button
                type="button"
                onClick={handlePrev}
                aria-label={mode === 'month' ? 'Previous month' : 'Previous week'}
                className="rounded-md p-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#2A323D] transition-colors"
              >
                <ChevronLeft className="h-4 w-4" />
              </button>
              <button
                type="button"
                onClick={handleToday}
                className="rounded-md px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-[#2A323D] transition-colors"
              >
                Today
              </button>
              <button
                type="button"
                onClick={handleNext}
                aria-label={mode === 'month' ? 'Next month' : 'Next week'}
                className="rounded-md p-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#2A323D] transition-colors"
              >
                <ChevronRight className="h-4 w-4" />
              </button>
            </div>

            <h2 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
              {headerLabel}
            </h2>
          </div>

          <div
            role="group"
            aria-label="Calendar range"
            className="inline-flex rounded-lg border border-slate-200 dark:border-slate-600 bg-white dark:bg-[#1E242B] p-0.5 text-xs"
          >
            <button
              type="button"
              aria-pressed={mode === 'month'}
              onClick={() => setMode('month')}
              className={`rounded-md px-2.5 py-1 font-medium transition-colors ${
                mode === 'month'
                  ? 'bg-[#C59B27] dark:bg-[#D4AF37] text-slate-950 font-semibold'
                  : 'text-slate-600 dark:text-slate-300 hover:text-slate-900 dark:hover:text-slate-100'
              }`}
            >
              Month
            </button>
            <button
              type="button"
              aria-pressed={mode === 'week'}
              onClick={() => setMode('week')}
              className={`rounded-md px-2.5 py-1 font-medium transition-colors ${
                mode === 'week'
                  ? 'bg-[#C59B27] dark:bg-[#D4AF37] text-slate-950 font-semibold'
                  : 'text-slate-600 dark:text-slate-300 hover:text-slate-900 dark:hover:text-slate-100'
              }`}
            >
              Week
            </button>
          </div>
        </div>

        {/* Calendar Grid */}
        <div className="overflow-x-auto">
          <div className="min-w-[720px]">
            <div className="grid grid-cols-7 border-b border-slate-200 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B]/80">
              {WEEKDAY_LABELS.map((day) => (
                <div
                  key={day}
                  className="px-2.5 py-2 text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400 text-center"
                >
                  {day}
                </div>
              ))}
            </div>

            <div className="grid grid-cols-7 divide-x divide-y divide-slate-200/80 dark:divide-slate-700/70">
              {calendarDays.map(({ date, iso, inCurrentMonth }) => {
                const isToday = iso === todayIso;
                const dayItems = itemsByDate.get(iso) ?? [];
                const isExpanded =
                  mode === 'week' || expandedDayIsos.has(iso);
                const visibleItems = isExpanded
                  ? dayItems
                  : dayItems.slice(0, MAX_CARDS_PER_MONTH_CELL);
                const hiddenCount = dayItems.length - visibleItems.length;

                return (
                  <div
                    key={iso}
                    className={`group flex flex-col p-2 ${
                      mode === 'week' ? 'min-h-[260px]' : 'min-h-[124px]'
                    } ${
                      isToday
                        ? 'bg-[#C59B27]/[0.06] dark:bg-[#D4AF37]/[0.08] ring-1 ring-inset ring-[#C59B27]/50 dark:ring-[#D4AF37]/40'
                        : inCurrentMonth
                          ? 'bg-white dark:bg-[#2A323D]'
                          : 'bg-slate-50/80 dark:bg-[#1E242B]/50'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-1 mb-1.5">
                      <span
                        className={`inline-flex h-6 min-w-6 items-center justify-center rounded-full px-1.5 text-[11px] font-semibold ${
                          isToday
                            ? 'bg-[#C59B27] dark:bg-[#D4AF37] text-slate-950'
                            : inCurrentMonth
                              ? 'text-slate-700 dark:text-slate-200'
                              : 'text-slate-400 dark:text-slate-500'
                        }`}
                      >
                        {date.getDate()}
                      </span>
                      <button
                        type="button"
                        onClick={() => onAddCardWithDate(iso)}
                        aria-label={`Add card due ${iso}`}
                        title={`Add card due ${iso}`}
                        className="rounded p-0.5 text-slate-400 opacity-60 sm:opacity-0 sm:group-hover:opacity-100 focus:opacity-100 hover:bg-slate-200/70 hover:text-slate-800 dark:hover:bg-[#1E242B] dark:hover:text-slate-100 transition-opacity"
                      >
                        <Plus className="h-3.5 w-3.5" />
                      </button>
                    </div>

                    <div className="flex-1 space-y-1">
                      {visibleItems.map((item) => {
                        const col = columnById.get(item.column_id);
                        const isDone = Boolean(
                          col?.is_done_column || item.completed_at
                        );
                        const overdue = isLocalOverdue(
                          item.due_date,
                          col?.is_done_column,
                          item.completed_at
                        );
                        const assignee = item.assignee_user_id
                          ? memberNameById.get(item.assignee_user_id)
                          : undefined;

                        const pillStyle = item.color
                          ? `border-l-4 ${getAccentBorderLeftClass(item.color)} bg-white dark:bg-[#1E242B] text-slate-900 dark:text-slate-100`
                          : isDone
                            ? 'border-l-2 border-l-emerald-500 dark:border-l-emerald-400 bg-emerald-50/70 dark:bg-emerald-950/35 text-slate-600 dark:text-slate-300'
                            : overdue
                              ? 'border-l-2 border-l-rose-500 dark:border-l-rose-400 bg-rose-50/80 dark:bg-rose-950/40 text-rose-950 dark:text-rose-100'
                              : PRIORITY_CARD_ACCENT[item.priority];

                        return (
                          <button
                            key={item.id}
                            type="button"
                            onClick={() => onEditCard(item)}
                            title={`${item.title}${col ? ` · ${col.name}` : ''}${assignee ? ` · ${assignee}` : ''}${item.open_blocker_count > 0 ? ` · Blocked (${item.open_blocker_count})` : ''}`}
                            className={`block w-full rounded border-y border-r border-y-slate-200/80 border-r-slate-200/80 dark:border-y-slate-700/80 dark:border-r-slate-700/80 px-1.5 py-1 text-left text-[11px] leading-tight hover:border-y-[#C59B27]/80 hover:border-r-[#C59B27]/80 dark:hover:border-y-[#D4AF37]/80 dark:hover:border-r-[#D4AF37]/80 transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-[#C59B27] ${pillStyle}`}
                          >
                            <div className="flex items-center gap-1 min-w-0">
                              {isDone && (
                                <CheckCircle2 className="h-3 w-3 shrink-0 text-emerald-600 dark:text-emerald-400" />
                              )}
                              {!isDone && item.open_blocker_count > 0 && (
                                <Ban className="h-3 w-3 shrink-0 text-rose-600 dark:text-rose-400" />
                              )}
                              <span
                                className={`truncate font-medium ${
                                  isDone ? 'line-through opacity-80' : ''
                                }`}
                              >
                                {item.title}
                              </span>
                            </div>
                            {mode === 'week' && (
                              <div className="mt-0.5 flex items-center justify-between gap-1 text-[10px] text-slate-500 dark:text-slate-400">
                                <span className="truncate">
                                  {col?.name ?? ''}
                                </span>
                                {assignee && (
                                  <span className="inline-flex items-center gap-1 truncate">
                                    <span
                                      className={`h-1.5 w-1.5 shrink-0 rounded-full ${getAccentDotClass(
                                        item.assignee_user_id
                                          ? memberColorById?.get(
                                              item.assignee_user_id
                                            )
                                          : undefined
                                      )}`}
                                    />
                                    <span className="truncate">{assignee}</span>
                                  </span>
                                )}
                              </div>
                            )}
                          </button>
                        );
                      })}

                      {hiddenCount > 0 && (
                        <button
                          type="button"
                          onClick={() => toggleExpandDay(iso)}
                          className="w-full rounded px-1.5 py-0.5 text-left text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37] hover:bg-[#C59B27]/10 dark:hover:bg-[#D4AF37]/15 transition-colors"
                        >
                          +{hiddenCount} more
                        </button>
                      )}
                      {mode === 'month' &&
                        expandedDayIsos.has(iso) &&
                        dayItems.length > MAX_CARDS_PER_MONTH_CELL && (
                          <button
                            type="button"
                            onClick={() => toggleExpandDay(iso)}
                            className="w-full rounded px-1.5 py-0.5 text-left text-[10px] font-medium text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200 transition-colors"
                          >
                            Show less
                          </button>
                        )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </div>

      {/* Collapsible Unscheduled Tray */}
      <div className="rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] shadow-sm overflow-hidden">
        <button
          type="button"
          aria-expanded={unscheduledOpen}
          onClick={() => setUnscheduledOpen((prev) => !prev)}
          className="flex w-full items-center justify-between gap-2 px-4 py-2.5 text-left bg-[#F8F9FA]/80 dark:bg-[#232A33]/80 hover:bg-slate-100/80 dark:hover:bg-[#232A33] transition-colors"
        >
          <div className="flex items-center gap-2">
            <Calendar className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
            <span className="text-xs font-semibold text-slate-800 dark:text-slate-100">
              Unscheduled ({unscheduledItems.length})
            </span>
            <span className="text-[11px] text-slate-500 dark:text-slate-400">
              Cards without a due date — click any card to schedule it
            </span>
          </div>
          {unscheduledOpen ? (
            <ChevronUp className="h-4 w-4 text-slate-400" />
          ) : (
            <ChevronDown className="h-4 w-4 text-slate-400" />
          )}
        </button>

        {unscheduledOpen && (
          <div className="p-3 border-t border-slate-200/80 dark:border-slate-700/70">
            {unscheduledItems.length === 0 ? (
              <p className="text-xs text-slate-500 dark:text-slate-400 px-1 py-2">
                All visible cards have due dates scheduled.
              </p>
            ) : (
              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2">
                {unscheduledItems.map((item) => {
                  const col = columnById.get(item.column_id);
                  const typeInfo = resolveItemTypeMeta(
                    item.item_type,
                    boardState.item_types
                  );
                  const TypeIcon = typeInfo.icon;
                  const assignee = item.assignee_user_id
                    ? memberNameById.get(item.assignee_user_id)
                    : undefined;

                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => onEditCard(item)}
                      className="flex flex-col gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-2.5 text-left hover:border-[#C59B27]/80 dark:hover:border-[#D4AF37]/80 transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-[#C59B27]"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span
                          className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide ${typeInfo.badgeClass}`}
                        >
                          <TypeIcon className="h-2.5 w-2.5 shrink-0" />
                          <span>{typeInfo.label}</span>
                        </span>
                        <span
                          className={`rounded px-1.5 py-0.5 text-[10px] font-semibold capitalize ${PRIORITY_BADGE[item.priority]}`}
                        >
                          {item.priority}
                        </span>
                      </div>
                      <span className="text-xs font-medium text-slate-900 dark:text-slate-100 line-clamp-2">
                        {item.title}
                      </span>
                      <div className="flex items-center justify-between gap-2 text-[10px] text-slate-500 dark:text-slate-400">
                        <span className="truncate">{col?.name ?? 'Column'}</span>
                        {assignee && (
                          <span className="inline-flex items-center gap-1 truncate">
                            <User className="h-2.5 w-2.5 shrink-0" />
                            {assignee}
                          </span>
                        )}
                      </div>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
