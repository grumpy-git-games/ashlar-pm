import { useSortable } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import { Briefcase, Bug, CheckSquare, MessageSquare } from 'lucide-react';
import type { Item, ItemType, Priority } from '../types';

interface KanbanCardProps {
  item: Item;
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

export function KanbanCard({ item, onClick, isOverlay }: KanbanCardProps) {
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

  return (
    <div
      ref={setNodeRef}
      style={style}
      {...attributes}
      {...listeners}
      onClick={() => onClick?.(item)}
      className={`group cursor-grab active:cursor-grabbing rounded-lg border border-slate-200 dark:border-slate-700/90 bg-white dark:bg-[#2A323D] p-3 shadow-sm hover:border-[#C59B27]/70 dark:hover:border-[#D4AF37]/70 transition-colors ${
        isDragging ? 'opacity-40' : 'opacity-100'
      } ${isOverlay ? 'shadow-xl ring-2 ring-[#C59B27]/60' : ''}`}
    >
      <div className="flex items-center justify-between gap-2 mb-2">
        <span
          className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide ${typeInfo.badgeClass}`}
        >
          <TypeIcon className="h-3 w-3" />
          {typeInfo.label}
        </span>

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

      {(item.severity || item.build_version || item.feedback_count > 0) && (
        <div className="mt-2 flex flex-wrap items-center gap-1.5 pt-2 border-t border-slate-100 dark:border-slate-700/60">
          {item.severity && (
            <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300 capitalize">
              {item.severity}
            </span>
          )}
          {item.build_version && (
            <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-mono text-slate-600 dark:text-slate-300">
              v{item.build_version}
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
