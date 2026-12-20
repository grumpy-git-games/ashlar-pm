import { useDroppable } from '@dnd-kit/core';
import {
  SortableContext,
  verticalListSortingStrategy,
} from '@dnd-kit/sortable';
import { Plus } from 'lucide-react';
import type {
  AccentColor,
  BoardCustomField,
  Column,
  Item,
  OrganizationItemType,
} from '../types';
import { KanbanCard } from './KanbanCard';

interface KanbanColumnProps {
  column: Column;
  items: Item[];
  itemTypes: OrganizationItemType[];
  customFields: BoardCustomField[];
  itemTitleById: Map<string, string>;
  memberNameById: Map<string, string>;
  memberColorById?: Map<string, AccentColor | null>;
  teamNameById: Map<string, string>;
  teamColorById?: Map<string, AccentColor>;
  onAddCard: (columnId: string) => void;
  onEditCard: (item: Item) => void;
}

export function KanbanColumn({
  column,
  items,
  itemTypes,
  customFields,
  itemTitleById,
  memberNameById,
  memberColorById,
  teamNameById,
  teamColorById,
  onAddCard,
  onEditCard,
}: KanbanColumnProps) {
  const { setNodeRef, isOver } = useDroppable({
    id: `column:${column.id}`,
    data: { type: 'column', columnId: column.id },
  });

  return (
    <section className="flex w-72 sm:w-80 shrink-0 flex-col rounded-xl border border-slate-200/90 dark:border-slate-700/80 bg-slate-100/70 dark:bg-[#232A33]">
      <div className="flex items-center justify-between px-3.5 py-3 border-b border-slate-200/80 dark:border-slate-700/70">
        <div className="flex items-center gap-2 min-w-0">
          <span
            className={`h-2 w-2 rounded-full ${
              column.is_done_column
                ? 'bg-emerald-500'
                : 'bg-[#C59B27] dark:bg-[#D4AF37]'
            }`}
          />
          <h2 className="text-xs font-semibold uppercase tracking-wider text-slate-700 dark:text-slate-200 truncate">
            {column.name}
          </h2>
          <span className="rounded-full bg-slate-200/80 dark:bg-[#1E242B] px-2 py-0.5 text-[11px] font-medium text-slate-600 dark:text-slate-300">
            {items.length}
          </span>
        </div>

        <button
          type="button"
          onClick={() => onAddCard(column.id)}
          title={`Add card to ${column.name}`}
          className="rounded-md p-1 text-slate-500 hover:bg-slate-200/80 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-slate-100 transition-colors"
        >
          <Plus className="h-4 w-4" />
        </button>
      </div>

      <div
        ref={setNodeRef}
        className={`flex-1 space-y-2.5 p-2.5 min-h-[220px] rounded-b-xl transition-colors ${
          isOver ? 'bg-[#C59B27]/10 dark:bg-[#D4AF37]/10' : ''
        }`}
      >
        <SortableContext
          items={items.map((item) => item.id)}
          strategy={verticalListSortingStrategy}
        >
          {items.map((item) => (
            <KanbanCard
              key={item.id}
              item={item}
              itemTypes={itemTypes}
              customFields={customFields}
              parentTitle={
                item.parent_item_id
                  ? itemTitleById.get(item.parent_item_id)
                  : undefined
              }
              assigneeName={
                item.assignee_user_id
                  ? memberNameById.get(item.assignee_user_id)
                  : undefined
              }
              assigneeColor={
                item.assignee_user_id
                  ? memberColorById?.get(item.assignee_user_id)
                  : undefined
              }
              teamName={
                item.assignee_team_id
                  ? teamNameById.get(item.assignee_team_id)
                  : undefined
              }
              teamColor={
                item.assignee_team_id
                  ? teamColorById?.get(item.assignee_team_id)
                  : undefined
              }
              isDoneColumn={column.is_done_column}
              onClick={onEditCard}
            />
          ))}
        </SortableContext>

        {items.length === 0 && (
          <div className="flex h-24 items-center justify-center rounded-lg border border-dashed border-slate-300/80 dark:border-slate-700 text-xs text-slate-400 dark:text-slate-500">
            Drop cards here
          </div>
        )}
      </div>
    </section>
  );
}
