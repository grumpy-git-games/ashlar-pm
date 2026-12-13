import { useState } from 'react';
import { Search, SlidersHorizontal, Sparkles, X } from 'lucide-react';
import type {
  ItemType,
  OrganizationItemType,
  OrgMember,
  Priority,
  Severity,
  TeamWithMembers,
} from '../types';

export type SubtaskFilterMode = 'all' | 'top_level' | 'subtasks';

export interface BoardFilters {
  search: string;
  itemType: ItemType | '';
  priority: Priority | '';
  severity: Severity | '';
  teamId: string;
  assigneeUserId: string; // '' | 'unassigned' | user_id
  buildVersion: string;
  subtaskMode: SubtaskFilterMode;
  includeArchived: boolean;
  myFocus: boolean;
}

export const EMPTY_FILTERS: BoardFilters = {
  search: '',
  itemType: '',
  priority: '',
  severity: '',
  teamId: '',
  assigneeUserId: '',
  buildVersion: '',
  subtaskMode: 'all',
  includeArchived: false,
  myFocus: false,
};

interface BoardFilterBarProps {
  filters: BoardFilters;
  selectedSprintId?: string;
  itemTypes: OrganizationItemType[];
  teams: TeamWithMembers[];
  userTeamNames: string[];
  members: OrgMember[];
  buildVersions: string[];
  searchInputRef: React.RefObject<HTMLInputElement>;
  onChange: (next: BoardFilters) => void;
  onClearAll?: () => void;
}

export function BoardFilterBar({
  filters,
  selectedSprintId,
  itemTypes,
  teams,
  userTeamNames,
  members,
  buildVersions,
  searchInputRef,
  onChange,
  onClearAll,
}: BoardFilterBarProps) {
  const [mobileFiltersOpen, setMobileFiltersOpen] = useState(false);

  const secondaryFilterCount =
    (filters.itemType ? 1 : 0) +
    (filters.subtaskMode !== 'all' ? 1 : 0) +
    (filters.priority ? 1 : 0) +
    (filters.severity ? 1 : 0) +
    (filters.teamId ? 1 : 0) +
    (filters.assigneeUserId ? 1 : 0) +
    (filters.buildVersion ? 1 : 0) +
    (filters.includeArchived ? 1 : 0);

  const hasActiveFilter =
    Boolean(filters.search.trim()) ||
    secondaryFilterCount > 0 ||
    filters.myFocus ||
    Boolean(selectedSprintId);

  const hasBugType =
    itemTypes.length === 0 || itemTypes.some((t) => t.show_bug_fields);

  const myFocusLabel =
    filters.myFocus && userTeamNames.length > 0
      ? `My Focus (${userTeamNames.join(', ')})`
      : 'My Focus';

  function handleClear() {
    if (onClearAll) {
      onClearAll();
    } else {
      onChange(EMPTY_FILTERS);
    }
  }

  return (
    <div className="border-b border-slate-200/70 dark:border-slate-700/60 bg-[#F8F9FA]/90 dark:bg-[#1E242B]/90">
      <div className="mx-auto flex flex-wrap items-center gap-2 max-w-[1600px] px-4 sm:px-6 py-2">
        <button
          type="button"
          onClick={() => onChange({ ...filters, myFocus: !filters.myFocus })}
          title={
            userTeamNames.length > 0
              ? `Show cards assigned to you or your teams (${userTeamNames.join(', ')})`
              : 'Show cards assigned to you'
          }
          className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors shrink-0 ${
            filters.myFocus
              ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37]'
              : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] text-slate-700 dark:text-slate-200 hover:border-[#C59B27]/70'
          }`}
        >
          <Sparkles className="h-3.5 w-3.5 shrink-0" />
          <span className="max-w-[180px] truncate">{myFocusLabel}</span>
        </button>

        <div className="relative flex-1 min-w-[150px] max-w-xs">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
          <input
            ref={searchInputRef}
            type="text"
            value={filters.search}
            onChange={(e) => onChange({ ...filters, search: e.target.value })}
            placeholder="Search cards… (press /)"
            aria-label="Search cards"
            className="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] pl-8 pr-3 py-1 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
          />
        </div>

        <button
          type="button"
          onClick={() => setMobileFiltersOpen((prev) => !prev)}
          aria-expanded={mobileFiltersOpen}
          className={`md:hidden inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors ${
            mobileFiltersOpen || secondaryFilterCount > 0
              ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37]'
              : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] text-slate-700 dark:text-slate-200'
          }`}
        >
          <SlidersHorizontal className="h-3.5 w-3.5" />
          <span>
            Filters{secondaryFilterCount > 0 ? ` (${secondaryFilterCount})` : ''}
          </span>
        </button>

        <div
          className={`${
            mobileFiltersOpen
              ? 'flex flex-wrap items-center gap-2 w-full md:w-auto md:contents'
              : 'hidden md:contents'
          }`}
        >
          <select
            aria-label="Filter by type"
            value={filters.itemType}
            onChange={(e) =>
              onChange({ ...filters, itemType: e.target.value as ItemType | '' })
            }
            className="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
          >
            <option value="">All types</option>
            {itemTypes.length > 0 ? (
              itemTypes.map((t) => (
                <option key={t.slug} value={t.slug}>
                  {t.label}
                </option>
              ))
            ) : (
              <>
                <option value="task">Task</option>
                <option value="bug">Bug</option>
                <option value="deal">Deal</option>
              </>
            )}
          </select>

          <select
            aria-label="Filter by hierarchy"
            value={filters.subtaskMode}
            onChange={(e) =>
              onChange({
                ...filters,
                subtaskMode: e.target.value as SubtaskFilterMode,
              })
            }
            className="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
          >
            <option value="all">All cards</option>
            <option value="top_level">Top-level only</option>
            <option value="subtasks">Subtasks only</option>
          </select>

          <select
            aria-label="Filter by priority"
            value={filters.priority}
            onChange={(e) =>
              onChange({ ...filters, priority: e.target.value as Priority | '' })
            }
            className="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
          >
            <option value="">All priorities</option>
            <option value="critical">Critical</option>
            <option value="high">High</option>
            <option value="medium">Medium</option>
            <option value="low">Low</option>
          </select>

          {hasBugType && (
            <select
              aria-label="Filter by severity"
              value={filters.severity}
              onChange={(e) =>
                onChange({
                  ...filters,
                  severity: e.target.value as Severity | '',
                })
              }
              className="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
            >
              <option value="">All severities</option>
              <option value="blocker">Blocker</option>
              <option value="major">Major</option>
              <option value="minor">Minor</option>
              <option value="cosmetic">Cosmetic</option>
            </select>
          )}

          {teams.length > 0 && (
            <select
              aria-label="Filter by team"
              value={filters.teamId}
              onChange={(e) => onChange({ ...filters, teamId: e.target.value })}
              className="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
            >
              <option value="">All teams</option>
              {teams.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </select>
          )}

          <select
            aria-label="Filter by assignee"
            value={filters.assigneeUserId}
            onChange={(e) =>
              onChange({ ...filters, assigneeUserId: e.target.value })
            }
            className="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
          >
            <option value="">All assignees</option>
            <option value="unassigned">Unassigned</option>
            {members.map((m) => (
              <option key={m.user_id} value={m.user_id}>
                {m.display_name}
              </option>
            ))}
          </select>

          {buildVersions.length > 0 && (
            <select
              aria-label="Filter by build version"
              value={filters.buildVersion}
              onChange={(e) =>
                onChange({ ...filters, buildVersion: e.target.value })
              }
              className="rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs font-mono text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
            >
              <option value="">All builds</option>
              {buildVersions.map((bv) => (
                <option key={bv} value={bv}>
                  {bv}
                </option>
              ))}
            </select>
          )}

          <label className="inline-flex items-center gap-1.5 text-xs text-slate-600 dark:text-slate-300 cursor-pointer select-none px-1">
            <input
              type="checkbox"
              checked={filters.includeArchived}
              onChange={(e) =>
                onChange({ ...filters, includeArchived: e.target.checked })
              }
              className="h-3.5 w-3.5 rounded border-slate-300 dark:border-slate-600 accent-[#C59B27]"
            />
            <span>Archived</span>
          </label>
        </div>

        {hasActiveFilter && (
          <button
            type="button"
            onClick={handleClear}
            className="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-slate-500 hover:bg-slate-200/70 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-[#2A323D] dark:hover:text-slate-100"
          >
            <X className="h-3 w-3" />
            Clear
          </button>
        )}
      </div>
    </div>
  );
}
