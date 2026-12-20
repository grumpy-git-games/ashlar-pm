import { useSortable } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import {
  Archive,
  Ban,
  Calendar,
  CornerDownRight,
  ListChecks,
  Mail,
  MessageSquare,
  Users,
} from 'lucide-react';
import type {
  AccentColor,
  BoardCustomField,
  Item,
  OrganizationItemType,
  Priority,
} from '../types';
import {
  getAccentAvatarClass,
  getAccentBorderLeftClass,
  getAccentDotClass,
  getUserInitials,
  resolveItemTypeMeta,
} from '../utils/itemMeta';

interface KanbanCardProps {
  item: Item;
  itemTypes?: OrganizationItemType[];
  customFields?: BoardCustomField[];
  parentTitle?: string;
  assigneeName?: string;
  assigneeColor?: AccentColor | null;
  teamName?: string;
  teamColor?: AccentColor | null;
  isDoneColumn?: boolean;
  onClick?: (item: Item) => void;
  isOverlay?: boolean;
}

const PRIORITY_BADGE: Record<Priority, string> = {
  low: 'bg-slate-100 text-slate-700 dark:bg-slate-700/70 dark:text-slate-300',
  medium:
    'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300',
  high: 'bg-orange-100 text-orange-800 dark:bg-orange-950/60 dark:text-orange-300',
  critical: 'bg-red-100 text-red-800 dark:bg-red-950/70 dark:text-red-300',
};

function formatDealValue(cents: number): string {
  const dollars = cents / 100;
  return new Intl.NumberFormat('en-US', {
    style: 'currency',
    currency: 'USD',
    maximumFractionDigits: dollars % 1 === 0 ? 0 : 2,
  }).format(dollars);
}

function getLocalTodayIso(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, '0');
  const d = String(now.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

function isOverdueDate(dateStr: string): boolean {
  return dateStr < getLocalTodayIso();
}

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

export function KanbanCard({
  item,
  itemTypes,
  customFields,
  parentTitle,
  assigneeName,
  assigneeColor,
  teamName,
  teamColor,
  isDoneColumn,
  onClick,
  isOverlay,
}: KanbanCardProps) {
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({
    id: item.id,
    data: { type: 'item', item },
    disabled: isOverlay,
  });

  const style = isOverlay
    ? undefined
    : {
        transform: CSS.Transform.toString(transform),
        transition,
      };

  const typeInfo = resolveItemTypeMeta(item.item_type, itemTypes);
  const TypeIcon = typeInfo.icon;

  const hasDealInfo =
    (typeInfo.show_deal_fields || Boolean(typeInfo.contact_field_label)) &&
    (item.deal_value_cents !== null || Boolean(item.deal_contact));
  const hasAssignments = Boolean(teamName) || Boolean(assigneeName);

  const visibleCustomFields = (customFields ?? [])
    .filter((cf) => cf.show_on_card)
    .map((cf) => ({
      field: cf,
      formatted: formatCustomFieldValue(
        cf,
        item.custom_fields ? item.custom_fields[cf.field_key] : undefined
      ),
    }))
    .filter(
      (entry): entry is { field: BoardCustomField; formatted: string } =>
        entry.formatted !== null
    );

  const overdue =
    Boolean(item.due_date) &&
    !isDoneColumn &&
    !item.completed_at &&
    isOverdueDate(item.due_date!);

  const allSubtasksDone =
    item.subtask_total > 0 && item.subtask_done >= item.subtask_total;

  const hasFooterMeta =
    Boolean(item.due_date) ||
    item.subtask_total > 0 ||
    Boolean(item.severity) ||
    Boolean(item.build_version) ||
    (typeInfo.show_story_points && item.story_points !== null) ||
    item.feedback_count > 0;

  const borderBaseClass = item.color
    ? `border-y border-r border-y-slate-200 border-r-slate-200 dark:border-y-slate-700/90 dark:border-r-slate-700/90 border-l-4 ${getAccentBorderLeftClass(item.color)} hover:border-y-[#C59B27]/70 hover:border-r-[#C59B27]/70 dark:hover:border-y-[#D4AF37]/70 dark:hover:border-r-[#D4AF37]/70`
    : 'border border-slate-200 dark:border-slate-700/90 hover:border-[#C59B27]/70 dark:hover:border-[#D4AF37]/70';

  return (
    <div
      ref={setNodeRef}
      style={style}
      {...(!isOverlay ? attributes : {})}
      {...(!isOverlay ? listeners : {})}
      onClick={() => {
        if (isDragging || isOverlay) return;
        onClick?.(item);
      }}
      aria-label={!isOverlay ? `Card: ${item.title}. Click to view or drag to move.` : undefined}
      className={`group rounded-lg ${borderBaseClass} bg-white dark:bg-[#2A323D] p-3 shadow-sm transition-colors select-none focus:outline-none focus-visible:ring-2 focus-visible:ring-[#C59B27] ${
        isOverlay
          ? 'cursor-grabbing shadow-xl ring-2 ring-[#C59B27]/60'
          : 'cursor-grab active:cursor-grabbing'
      } ${isDragging ? 'opacity-40' : item.archived_at ? 'opacity-70' : 'opacity-100'}`}
    >
      <div className="flex items-center justify-between gap-2 mb-2">
        <div className="flex items-center gap-1 min-w-0 flex-wrap">
          <span
            className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide truncate ${typeInfo.badgeClass}`}
          >
            <TypeIcon className="h-3 w-3 shrink-0" />
            <span className="truncate">{typeInfo.label}</span>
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
          {item.archived_at && (
            <span className="inline-flex items-center gap-0.5 rounded bg-slate-200 dark:bg-slate-700 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300 shrink-0">
              <Archive className="h-2.5 w-2.5" />
              Archived
            </span>
          )}
        </div>

        <span
          className={`rounded px-1.5 py-0.5 text-[10px] font-semibold capitalize shrink-0 ${PRIORITY_BADGE[item.priority]}`}
        >
          {item.priority}
        </span>
      </div>

      <div className="block w-full text-left">
        {item.parent_item_id && (
          <div className="flex items-center gap-1 text-[10px] text-slate-500 dark:text-slate-400 mb-1 truncate">
            <CornerDownRight className="h-2.5 w-2.5 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
            <span className="truncate">
              Subtask of {parentTitle ?? 'Parent card'}
            </span>
          </div>
        )}

        <h3 className="text-sm font-medium text-slate-900 dark:text-slate-100 leading-snug mb-1.5 break-words line-clamp-3">
          {!isOverlay ? (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                if (!isDragging) onClick?.(item);
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.stopPropagation();
                }
              }}
              className="w-full text-left rounded focus:outline-none focus-visible:underline"
            >
              {item.title}
            </button>
          ) : (
            item.title
          )}
        </h3>

        {item.description && (
          <p className="text-xs text-slate-500 dark:text-slate-400 line-clamp-2 break-words mb-2">
            {item.description}
          </p>
        )}

        {visibleCustomFields.length > 0 && (
          <div className="mt-1.5 flex flex-wrap items-center gap-1">
            {visibleCustomFields.map(({ field, formatted }) => (
              <span
                key={field.id}
                title={`${field.label}: ${formatted}`}
                className="inline-flex max-w-full items-center gap-1 rounded bg-slate-100 dark:bg-[#1E242B] border border-slate-200/80 dark:border-slate-700/80 px-1.5 py-0.5 text-[10px] text-slate-600 dark:text-slate-300"
              >
                <span className="shrink-0 text-slate-400 dark:text-slate-500">
                  {field.label}:
                </span>
                <span className="truncate font-medium text-slate-800 dark:text-slate-200">
                  {formatted}
                </span>
              </span>
            ))}
          </div>
        )}

        {hasAssignments && (
          <div className="mt-2 flex flex-wrap items-center gap-1.5">
            {teamName && (
              <span className="inline-flex max-w-full items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-2 py-0.5 text-[10px] font-medium text-slate-700 dark:text-slate-300">
                <span
                  className={`h-2 w-2 shrink-0 rounded-full ${getAccentDotClass(teamColor)}`}
                />
                <Users className="h-2.5 w-2.5 shrink-0 text-slate-400" />
                <span className="truncate">{teamName}</span>
              </span>
            )}
            {assigneeName ? (
              <span className="inline-flex max-w-full items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] pl-0.5 pr-2 py-0.5 text-[10px] font-medium text-slate-700 dark:text-slate-200">
                <span
                  className={`inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-[8px] font-bold ${getAccentAvatarClass(assigneeColor)}`}
                >
                  {getUserInitials(assigneeName)}
                </span>
                <span className="truncate">{assigneeName}</span>
              </span>
            ) : (
              teamName && (
                <span className="inline-flex items-center rounded-full bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 px-2 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                  Needs Assignee
                </span>
              )
            )}
          </div>
        )}

        {hasDealInfo && (
          <div className="mt-2 space-y-1 rounded-md border border-emerald-200/70 dark:border-emerald-800/50 bg-emerald-50/60 dark:bg-emerald-950/30 px-2.5 py-1.5">
            {typeInfo.show_deal_fields && item.deal_value_cents !== null && (
              <div className="text-xs font-semibold font-mono text-emerald-800 dark:text-emerald-300">
                {formatDealValue(item.deal_value_cents)}
              </div>
            )}
            {item.deal_contact && (
              <div className="flex items-center gap-1.5 text-[11px] text-slate-600 dark:text-slate-300 truncate">
                <Mail className="h-3 w-3 shrink-0 text-slate-400" />
                <span className="truncate">{item.deal_contact}</span>
              </div>
            )}
          </div>
        )}

        {hasFooterMeta && (
          <div className="mt-2 flex flex-wrap items-center gap-1.5 pt-2 border-t border-slate-100 dark:border-slate-700/60">
            {item.subtask_total > 0 && (
              <span
                title={`${item.subtask_done} of ${item.subtask_total} linked subtasks done`}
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
            {typeInfo.show_story_points && item.story_points !== null && (
              <span className="rounded bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 px-1.5 py-0.5 text-[10px] font-mono font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                {item.story_points} {item.story_points === 1 ? 'pt' : 'pts'}
              </span>
            )}
            {item.severity && (
              <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300 capitalize">
                {item.severity}
              </span>
            )}
            {item.build_version && (
              <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-mono text-slate-600 dark:text-slate-300">
                {item.build_version.startsWith('v')
                  ? item.build_version
                  : `v${item.build_version}`}
              </span>
            )}
            {item.feedback_count > 0 && (
              <span className="ml-auto inline-flex items-center gap-1 rounded-full bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 px-2 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                <MessageSquare className="h-3 w-3" />
                ×{item.feedback_count}{' '}
                {item.feedback_count === 1 ? 'report' : 'reports'}
              </span>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
