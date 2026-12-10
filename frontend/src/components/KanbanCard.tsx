import { useSortable } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import {
  Archive,
  Briefcase,
  Bug,
  CheckSquare,
  DollarSign,
  Mail,
  MessageSquare,
  User,
  Users,
} from 'lucide-react';
import type { Item, ItemType, Priority } from '../types';

interface KanbanCardProps {
  item: Item;
  assigneeName?: string;
  teamName?: string;
  onClick?: (item: Item) => void;
  isOverlay?: boolean;
}

const TYPE_META: Record<
  ItemType,
  { label: string; icon: typeof Bug; badgeClass: string }
> = {
  bug: {
    label: 'Bug',
    icon: Bug,
    badgeClass:
      'bg-rose-100 text-rose-800 dark:bg-rose-950/60 dark:text-rose-300 border-rose-200 dark:border-rose-800/70',
  },
  task: {
    label: 'Task',
    icon: CheckSquare,
    badgeClass:
      'bg-sky-100 text-sky-800 dark:bg-sky-950/60 dark:text-sky-300 border-sky-200 dark:border-sky-800/70',
  },
  deal: {
    label: 'Deal',
    icon: Briefcase,
    badgeClass:
      'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300 border-emerald-200 dark:border-emerald-800/70',
  },
};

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

export function KanbanCard({
  item,
  assigneeName,
  teamName,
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

  const typeInfo = TYPE_META[item.item_type];
  const TypeIcon = typeInfo.icon;

  const hasDealInfo =
    item.item_type === 'deal' &&
    (item.deal_value_cents !== null || Boolean(item.deal_contact));
  const hasAssignments = Boolean(teamName) || Boolean(assigneeName);
  const hasFooterMeta =
    Boolean(item.severity) ||
    Boolean(item.build_version) ||
    (item.item_type !== 'deal' && item.story_points !== null) ||
    item.feedback_count > 0;

  return (
    <div
      ref={setNodeRef}
      style={style}
      {...attributes}
      {...listeners}
      onClick={() => onClick?.(item)}
      className={`group cursor-grab active:cursor-grabbing rounded-lg border border-slate-200 dark:border-slate-700/90 bg-white dark:bg-[#2A323D] p-3 shadow-sm hover:border-[#C59B27]/70 dark:hover:border-[#D4AF37]/70 transition-colors ${
        isDragging ? 'opacity-40' : item.archived_at ? 'opacity-70' : 'opacity-100'
      } ${isOverlay ? 'shadow-xl ring-2 ring-[#C59B27]/60' : ''}`}
    >
      <div className="flex items-center justify-between gap-2 mb-2">
        <div className="flex items-center gap-1.5">
          <span
            className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide ${typeInfo.badgeClass}`}
          >
            <TypeIcon className="h-3 w-3" />
            {typeInfo.label}
          </span>
          {item.archived_at && (
            <span className="inline-flex items-center gap-0.5 rounded bg-slate-200 dark:bg-slate-700 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300">
              <Archive className="h-2.5 w-2.5" />
              Archived
            </span>
          )}
        </div>

        <span
          className={`rounded px-1.5 py-0.5 text-[10px] font-semibold capitalize ${PRIORITY_BADGE[item.priority]}`}
        >
          {item.priority}
        </span>
      </div>

      <h3 className="text-sm font-medium text-slate-900 dark:text-slate-100 leading-snug mb-1.5">
        {item.title}
      </h3>

      {item.description && (
        <p className="text-xs text-slate-500 dark:text-slate-400 line-clamp-2 mb-2">
          {item.description}
        </p>
      )}

      {hasAssignments && (
        <div className="mt-2 flex flex-wrap items-center gap-1.5">
          {teamName && (
            <span className="inline-flex items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-2 py-0.5 text-[10px] font-medium text-slate-700 dark:text-slate-300">
              <Users className="h-2.5 w-2.5 text-[#C59B27] dark:text-[#D4AF37]" />
              {teamName}
            </span>
          )}
          {assigneeName ? (
            <span className="inline-flex items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-2 py-0.5 text-[10px] font-medium text-slate-700 dark:text-slate-200">
              <User className="h-2.5 w-2.5 text-slate-400" />
              {assigneeName}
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
          {item.deal_value_cents !== null && (
            <div className="flex items-center gap-1 text-xs font-semibold font-mono text-emerald-800 dark:text-emerald-300">
              <DollarSign className="h-3.5 w-3.5 shrink-0" />
              <span>{formatDealValue(item.deal_value_cents).replace(/^\$/, '')}</span>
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
          {item.item_type !== 'deal' && item.story_points !== null && (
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
  );
}
