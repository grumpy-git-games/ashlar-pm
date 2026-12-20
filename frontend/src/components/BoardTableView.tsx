import { useMemo, useState } from 'react';
import {
  Archive,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  Ban,
  Calendar,
  CornerDownRight,
  FilterX,
  ListChecks,
  Plus,
  Users,
} from 'lucide-react';
import type {
  AccentColor,
  BoardCustomField,
  BoardStateResponse,
  Item,
  Priority,
  Sprint,
} from '../types';
import { formatShortUpdated, isLocalOverdue } from '../utils/dateUtils';
import {
  getAccentAvatarClass,
  getAccentDotClass,
  getUserInitials,
  resolveItemTypeMeta,
} from '../utils/itemMeta';

type SortField =
  | 'title'
  | 'status'
  | 'priority'
  | 'due_date'
  | 'assignee'
  | 'updated';
type SortDir = 'asc' | 'desc';

interface BoardTableViewProps {
  boardState: BoardStateResponse;
  allBoardItems: Item[];
  sprints: Sprint[];
  memberNameById: Map<string, string>;
  memberColorById?: Map<string, AccentColor | null>;
  teamNameById: Map<string, string>;
  teamColorById?: Map<string, AccentColor>;
  onMoveItem: (
    itemId: string,
    targetColumnId: string,
    targetPosition: number
  ) => Promise<void>;
  onAddCard: (columnId: string) => void;
  onEditCard: (item: Item) => void;
  onResetFilters?: () => void;
}

const PRIORITY_BADGE: Record<Priority, string> = {
  low: 'bg-slate-100 text-slate-700 dark:bg-slate-700/70 dark:text-slate-300',
  medium:
    'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300',
  high: 'bg-orange-100 text-orange-800 dark:bg-orange-950/60 dark:text-orange-300',
  critical: 'bg-red-100 text-red-800 dark:bg-red-950/70 dark:text-red-300',
};

const PRIORITY_RANK: Record<Priority, number> = {
  critical: 0,
  high: 1,
  medium: 2,
  low: 3,
};

function formatCustomFieldValue(
  field: BoardCustomField,
  value: unknown
): string | null {
  if (value === null || value === undefined || value === '') return null;
  if (field.field_type === 'checkbox') {
    return value === true ? 'Yes' : 'No';
  }
  return String(value);
}

export function BoardTableView({
  boardState,
  allBoardItems,
  sprints,
  memberNameById,
  memberColorById,
  teamNameById,
  teamColorById,
  onMoveItem,
  onAddCard,
  onEditCard,
  onResetFilters,
}: BoardTableViewProps) {
  const [sortField, setSortField] = useState<SortField>('status');
  const [sortDir, setSortDir] = useState<SortDir>('asc');
  const [movingItemIds, setMovingItemIds] = useState<Set<string>>(
    () => new Set()
  );

  const columnById = useMemo(
    () => new Map(boardState.columns.map((c) => [c.id, c])),
    [boardState.columns]
  );

  const sprintNameById = useMemo(
    () => new Map(sprints.map((s) => [s.id, s.name])),
    [sprints]
  );

  const itemTitleById = useMemo(
    () => new Map(allBoardItems.map((i) => [i.id, i.title])),
    [allBoardItems]
  );

  const visibleCustomFields = useMemo(
    () =>
      (boardState.custom_fields ?? [])
        .filter((cf) => cf.show_on_card)
        .slice(0, 3),
    [boardState.custom_fields]
  );

  function toggleSort(field: SortField) {
    if (sortField === field) {
      setSortDir((prev) => (prev === 'asc' ? 'desc' : 'asc'));
    } else {
      setSortField(field);
      setSortDir(field === 'updated' ? 'desc' : 'asc');
    }
  }

  const sortedItems = useMemo(() => {
    const dir = sortDir === 'asc' ? 1 : -1;
    return [...boardState.items].sort((a, b) => {
      switch (sortField) {
        case 'title':
          return dir * a.title.localeCompare(b.title);
        case 'status': {
          const colA = columnById.get(a.column_id)?.position ?? 999;
          const colB = columnById.get(b.column_id)?.position ?? 999;
          if (colA !== colB) return dir * (colA - colB);
          return a.position - b.position;
        }
        case 'priority': {
          const pA = PRIORITY_RANK[a.priority] ?? 9;
          const pB = PRIORITY_RANK[b.priority] ?? 9;
          if (pA !== pB) return dir * (pA - pB);
          return a.title.localeCompare(b.title);
        }
        case 'due_date': {
          if (!a.due_date && !b.due_date) return a.title.localeCompare(b.title);
          if (!a.due_date) return 1;
          if (!b.due_date) return -1;
          const cmp = a.due_date.localeCompare(b.due_date);
          return cmp !== 0 ? dir * cmp : a.title.localeCompare(b.title);
        }
        case 'assignee': {
          const nameA =
            (a.assignee_user_id && memberNameById.get(a.assignee_user_id)) ||
            (a.assignee_team_id && teamNameById.get(a.assignee_team_id)) ||
            '';
          const nameB =
            (b.assignee_user_id && memberNameById.get(b.assignee_user_id)) ||
            (b.assignee_team_id && teamNameById.get(b.assignee_team_id)) ||
            '';
          if (!nameA && !nameB) return a.title.localeCompare(b.title);
          if (!nameA) return 1;
          if (!nameB) return -1;
          return dir * nameA.localeCompare(nameB);
        }
        case 'updated': {
          const cmp = Date.parse(a.updated_at) - Date.parse(b.updated_at);
          return cmp !== 0 ? dir * cmp : a.title.localeCompare(b.title);
        }
      }
    });
  }, [
    boardState.items,
    sortField,
    sortDir,
    columnById,
    memberNameById,
    teamNameById,
  ]);

  async function handleStatusChange(item: Item, nextColumnId: string) {
    if (!nextColumnId || nextColumnId === item.column_id) return;
    const targetCol = columnById.get(nextColumnId);
    if (
      targetCol?.is_done_column &&
      item.open_blocker_count > 0 &&
      !window.confirm(
        `This card still has ${item.open_blocker_count} open blocker${
          item.open_blocker_count === 1 ? '' : 's'
        }. Move to "${targetCol.name}" anyway?`
      )
    ) {
      return;
    }
    const targetCount = allBoardItems.filter(
      (i) => i.column_id === nextColumnId && i.id !== item.id
    ).length;
    setMovingItemIds((prev) => {
      const next = new Set(prev);
      next.add(item.id);
      return next;
    });
    try {
      await onMoveItem(item.id, nextColumnId, targetCount);
    } finally {
      setMovingItemIds((prev) => {
        const next = new Set(prev);
        next.delete(item.id);
        return next;
      });
    }
  }

  function renderSortIcon(field: SortField) {
    if (sortField !== field) {
      return <ArrowUpDown className="h-3 w-3 opacity-40" />;
    }
    return sortDir === 'asc' ? (
      <ArrowUp className="h-3 w-3 text-[#C59B27] dark:text-[#D4AF37]" />
    ) : (
      <ArrowDown className="h-3 w-3 text-[#C59B27] dark:text-[#D4AF37]" />
    );
  }

  function ariaSortFor(
    field: SortField
  ): 'ascending' | 'descending' | 'none' {
    if (sortField !== field) return 'none';
    return sortDir === 'asc' ? 'ascending' : 'descending';
  }

  const allFilteredOut =
    allBoardItems.length > 0 && boardState.items.length === 0;
  const firstColumnId = boardState.columns[0]?.id;

  return (
    <div className="mx-auto max-w-[1600px] px-4 sm:px-6 pt-4 pb-8">
      {allFilteredOut && (
        <div className="mb-4 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[#C59B27]/40 dark:border-[#D4AF37]/40 bg-[#C59B27]/10 dark:bg-[#D4AF37]/10 px-4 py-2.5 text-xs text-slate-800 dark:text-slate-100">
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

      <div className="rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] shadow-sm overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200/80 dark:border-slate-700/70 px-4 py-2.5 bg-[#F8F9FA]/80 dark:bg-[#232A33]/80">
          <span className="text-xs font-medium text-slate-600 dark:text-slate-300">
            Showing{' '}
            <strong className="font-semibold text-slate-900 dark:text-slate-100">
              {sortedItems.length}
            </strong>{' '}
            {sortedItems.length === 1 ? 'card' : 'cards'}
          </span>
          {firstColumnId && (
            <button
              type="button"
              onClick={() => onAddCard(firstColumnId)}
              className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-600 bg-white dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
            >
              <Plus className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
              Add Card
            </button>
          )}
        </div>

        {sortedItems.length === 0 ? (
          <div className="px-6 py-12 text-center text-xs text-slate-500 dark:text-slate-400">
            {allFilteredOut
              ? 'Adjust or reset filters above to see cards.'
              : 'No cards on this board yet. Add your first card to begin planning.'}
          </div>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full min-w-[780px] border-collapse text-left text-xs">
              <thead>
                <tr className="border-b border-slate-200 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B]/80 text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  <th
                    scope="col"
                    aria-sort={ariaSortFor('title')}
                    className="py-2.5 pl-4 pr-3"
                  >
                    <button
                      type="button"
                      onClick={() => toggleSort('title')}
                      className="inline-flex items-center gap-1 hover:text-slate-900 dark:hover:text-slate-100 transition-colors"
                    >
                      <span>Title</span>
                      {renderSortIcon('title')}
                    </button>
                  </th>
                  <th
                    scope="col"
                    aria-sort={ariaSortFor('status')}
                    className="py-2.5 px-3 w-[160px]"
                  >
                    <button
                      type="button"
                      onClick={() => toggleSort('status')}
                      className="inline-flex items-center gap-1 hover:text-slate-900 dark:hover:text-slate-100 transition-colors"
                    >
                      <span>Status</span>
                      {renderSortIcon('status')}
                    </button>
                  </th>
                  <th
                    scope="col"
                    aria-sort={ariaSortFor('priority')}
                    className="py-2.5 px-3 w-[100px]"
                  >
                    <button
                      type="button"
                      onClick={() => toggleSort('priority')}
                      className="inline-flex items-center gap-1 hover:text-slate-900 dark:hover:text-slate-100 transition-colors"
                    >
                      <span>Priority</span>
                      {renderSortIcon('priority')}
                    </button>
                  </th>
                  <th
                    scope="col"
                    aria-sort={ariaSortFor('assignee')}
                    className="py-2.5 px-3 w-[180px]"
                  >
                    <button
                      type="button"
                      onClick={() => toggleSort('assignee')}
                      className="inline-flex items-center gap-1 hover:text-slate-900 dark:hover:text-slate-100 transition-colors"
                    >
                      <span>Assignee</span>
                      {renderSortIcon('assignee')}
                    </button>
                  </th>
                  <th scope="col" className="py-2.5 px-3 w-[135px]">
                    Sprint
                  </th>
                  <th
                    scope="col"
                    aria-sort={ariaSortFor('due_date')}
                    className="py-2.5 px-3 w-[125px]"
                  >
                    <button
                      type="button"
                      onClick={() => toggleSort('due_date')}
                      className="inline-flex items-center gap-1 hover:text-slate-900 dark:hover:text-slate-100 transition-colors"
                    >
                      <span>Due Date</span>
                      {renderSortIcon('due_date')}
                    </button>
                  </th>
                  {visibleCustomFields.map((cf) => (
                    <th
                      key={cf.id}
                      scope="col"
                      className="py-2.5 px-3 max-w-[140px] truncate"
                    >
                      {cf.label}
                    </th>
                  ))}
                  <th
                    scope="col"
                    aria-sort={ariaSortFor('updated')}
                    className="py-2.5 pl-3 pr-4 w-[95px] text-right"
                  >
                    <button
                      type="button"
                      onClick={() => toggleSort('updated')}
                      className="inline-flex items-center gap-1 hover:text-slate-900 dark:hover:text-slate-100 transition-colors"
                    >
                      <span>Updated</span>
                      {renderSortIcon('updated')}
                    </button>
                  </th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-700/60">
                {sortedItems.map((item) => {
                  const col = columnById.get(item.column_id);
                  const typeInfo = resolveItemTypeMeta(
                    item.item_type,
                    boardState.item_types
                  );
                  const TypeIcon = typeInfo.icon;
                  const assigneeName = item.assignee_user_id
                    ? memberNameById.get(item.assignee_user_id)
                    : undefined;
                  const teamName = item.assignee_team_id
                    ? teamNameById.get(item.assignee_team_id)
                    : undefined;
                  const sprintName = item.sprint_id
                    ? sprintNameById.get(item.sprint_id)
                    : undefined;
                  const overdue = isLocalOverdue(
                    item.due_date,
                    col?.is_done_column,
                    item.completed_at
                  );
                  const allSubtasksDone =
                    item.subtask_total > 0 &&
                    item.subtask_done >= item.subtask_total;
                  const parentTitle = item.parent_item_id
                    ? itemTitleById.get(item.parent_item_id)
                    : undefined;

                  return (
                    <tr
                      key={item.id}
                      className={`hover:bg-slate-50/90 dark:hover:bg-[#232A33]/70 transition-colors ${
                        item.archived_at ? 'opacity-70' : ''
                      }`}
                    >
                      {/* Title + Badges */}
                      <td className="py-2.5 pl-4 pr-3 max-w-[380px]">
                        <div className="flex flex-col gap-1">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span
                              className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide shrink-0 ${typeInfo.badgeClass}`}
                            >
                              <TypeIcon className="h-2.5 w-2.5 shrink-0" />
                              <span>{typeInfo.label}</span>
                            </span>
                            {item.open_blocker_count > 0 && (
                              <span
                                title={`${item.open_blocker_count} open blocker${item.open_blocker_count === 1 ? '' : 's'}`}
                                className="inline-flex items-center gap-0.5 rounded-full border border-rose-200 bg-rose-50 px-1.5 py-0.5 text-[10px] font-semibold text-rose-700 shrink-0 dark:border-rose-800/70 dark:bg-rose-950/60 dark:text-rose-300"
                              >
                                <Ban className="h-2.5 w-2.5" />
                                Blocked ({item.open_blocker_count})
                              </span>
                            )}
                            {item.subtask_total > 0 && (
                              <span
                                title={`${item.subtask_done} of ${item.subtask_total} linked subtasks done`}
                                className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-semibold shrink-0 ${
                                  allSubtasksDone
                                    ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
                                    : 'bg-slate-100 text-slate-700 dark:bg-[#1E242B] dark:text-slate-200'
                                }`}
                              >
                                <ListChecks className="h-2.5 w-2.5" />
                                {item.subtask_done}/{item.subtask_total}
                              </span>
                            )}
                            {item.archived_at && (
                              <span className="inline-flex items-center gap-0.5 rounded bg-slate-200 dark:bg-slate-700 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300 shrink-0">
                                <Archive className="h-2.5 w-2.5" />
                                Archived
                              </span>
                            )}
                          </div>
                          {item.parent_item_id && (
                            <div className="flex items-center gap-1 text-[10px] text-slate-500 dark:text-slate-400 truncate">
                              <CornerDownRight className="h-2.5 w-2.5 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
                              <span className="truncate">
                                Subtask of {parentTitle ?? 'Parent card'}
                              </span>
                            </div>
                          )}
                          <button
                            type="button"
                            onClick={() => onEditCard(item)}
                            className="flex items-start gap-1.5 text-left text-xs sm:text-sm font-medium text-slate-900 dark:text-slate-100 hover:text-[#8c6b12] dark:hover:text-[#D4AF37] transition-colors focus:outline-none focus-visible:underline"
                          >
                            {item.color && (
                              <span
                                className={`mt-1.5 h-2 w-2 shrink-0 rounded-full ${getAccentDotClass(item.color)}`}
                                aria-hidden="true"
                              />
                            )}
                            <span className="line-clamp-2 break-words">
                              {item.title}
                            </span>
                          </button>
                        </div>
                      </td>

                      {/* Inline Status / Column transition */}
                      <td className="py-2.5 px-3 align-middle">
                        <select
                          aria-label={`Status for ${item.title}`}
                          value={item.column_id}
                          disabled={movingItemIds.has(item.id)}
                          onChange={(e) =>
                            void handleStatusChange(item, e.target.value)
                          }
                          className={`w-full rounded-lg border px-2 py-1 text-xs font-medium focus:border-[#C59B27] focus:outline-none disabled:opacity-50 ${
                            col?.is_done_column
                              ? 'border-emerald-300/80 dark:border-emerald-700/70 bg-emerald-50/70 dark:bg-emerald-950/30 text-emerald-800 dark:text-emerald-300'
                              : 'border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] text-slate-800 dark:text-slate-100'
                          }`}
                        >
                          {boardState.columns.map((c) => (
                            <option key={c.id} value={c.id}>
                              {c.name}
                            </option>
                          ))}
                        </select>
                      </td>

                      {/* Priority */}
                      <td className="py-2.5 px-3 align-middle">
                        <span
                          className={`inline-block rounded px-2 py-0.5 text-[11px] font-semibold capitalize ${PRIORITY_BADGE[item.priority]}`}
                        >
                          {item.priority}
                        </span>
                      </td>

                      {/* Assignee (User + Team) */}
                      <td className="py-2.5 px-3 align-middle">
                        {assigneeName || teamName ? (
                          <div className="flex flex-wrap items-center gap-1">
                            {assigneeName && (
                              <span className="inline-flex max-w-[160px] items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] pl-0.5 pr-2 py-0.5 text-[11px] font-medium text-slate-700 dark:text-slate-200">
                                <span
                                  className={`inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-[8px] font-bold ${getAccentAvatarClass(
                                    item.assignee_user_id
                                      ? memberColorById?.get(
                                          item.assignee_user_id
                                        )
                                      : undefined
                                  )}`}
                                >
                                  {getUserInitials(assigneeName)}
                                </span>
                                <span className="truncate">{assigneeName}</span>
                              </span>
                            )}
                            {teamName && (
                              <span className="inline-flex max-w-[160px] items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-2 py-0.5 text-[11px] font-medium text-slate-600 dark:text-slate-300">
                                <span
                                  className={`h-2 w-2 shrink-0 rounded-full ${getAccentDotClass(
                                    item.assignee_team_id
                                      ? teamColorById?.get(item.assignee_team_id)
                                      : undefined
                                  )}`}
                                />
                                <Users className="h-2.5 w-2.5 shrink-0 text-slate-400" />
                                <span className="truncate">{teamName}</span>
                              </span>
                            )}
                          </div>
                        ) : (
                          <span className="text-slate-400 dark:text-slate-500">
                            —
                          </span>
                        )}
                      </td>

                      {/* Sprint */}
                      <td className="py-2.5 px-3 align-middle text-slate-600 dark:text-slate-300">
                        {sprintName ? (
                          <span className="inline-block max-w-[125px] truncate rounded bg-slate-100 dark:bg-[#1E242B] px-2 py-0.5 text-[11px]">
                            {sprintName}
                          </span>
                        ) : (
                          <span className="text-slate-400 dark:text-slate-500">
                            —
                          </span>
                        )}
                      </td>

                      {/* Due Date */}
                      <td className="py-2.5 px-3 align-middle">
                        {item.due_date ? (
                          <span
                            className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-mono font-medium ${
                              overdue
                                ? 'bg-rose-100 text-rose-800 dark:bg-rose-950/60 dark:text-rose-300'
                                : 'bg-slate-100 text-slate-700 dark:bg-[#1E242B] dark:text-slate-300'
                            }`}
                          >
                            <Calendar className="h-3 w-3 shrink-0" />
                            {item.due_date}
                          </span>
                        ) : (
                          <span className="text-slate-400 dark:text-slate-500">
                            —
                          </span>
                        )}
                      </td>

                      {/* Up to 3 show_on_card Custom Fields */}
                      {visibleCustomFields.map((cf) => {
                        const formatted = formatCustomFieldValue(
                          cf,
                          item.custom_fields
                            ? item.custom_fields[cf.field_key]
                            : undefined
                        );
                        return (
                          <td
                            key={cf.id}
                            className="py-2.5 px-3 align-middle text-slate-700 dark:text-slate-300 max-w-[140px] truncate"
                            title={formatted ?? undefined}
                          >
                            {formatted ?? (
                              <span className="text-slate-400 dark:text-slate-500">
                                —
                              </span>
                            )}
                          </td>
                        );
                      })}

                      {/* Updated */}
                      <td className="py-2.5 pl-3 pr-4 align-middle text-right font-mono text-[11px] text-slate-500 dark:text-slate-400 whitespace-nowrap">
                        {formatShortUpdated(item.updated_at)}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}
