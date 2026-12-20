import { useMemo, useState } from 'react';
import {
  DndContext,
  DragOverlay,
  KeyboardSensor,
  PointerSensor,
  TouchSensor,
  closestCorners,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragStartEvent,
} from '@dnd-kit/core';
import { sortableKeyboardCoordinates } from '@dnd-kit/sortable';
import { FilterX } from 'lucide-react';
import type { AccentColor, BoardStateResponse, Item } from '../types';
import { KanbanCard } from './KanbanCard';
import { KanbanColumn } from './KanbanColumn';

interface BoardViewProps {
  boardState: BoardStateResponse;
  allBoardItems: Item[];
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

export function BoardView({
  boardState,
  allBoardItems,
  memberNameById,
  memberColorById,
  teamNameById,
  teamColorById,
  onMoveItem,
  onAddCard,
  onEditCard,
  onResetFilters,
}: BoardViewProps) {
  const [activeItemId, setActiveItemId] = useState<string | null>(null);

  const sensors = useSensors(
    useSensor(PointerSensor, {
      activationConstraint: { distance: 6 },
    }),
    useSensor(TouchSensor, {
      activationConstraint: { delay: 200, tolerance: 8 },
    }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    })
  );

  const itemTitleById = useMemo(
    () => new Map(allBoardItems.map((i) => [i.id, i.title])),
    [allBoardItems]
  );

  // Filtered items per column for rendering
  const itemsByColumn = useMemo(() => {
    const map = new Map<string, Item[]>();
    for (const col of boardState.columns) {
      map.set(col.id, []);
    }
    for (const item of boardState.items) {
      const list = map.get(item.column_id);
      if (list) {
        list.push(item);
      }
    }
    for (const list of map.values()) {
      list.sort((a, b) => a.position - b.position);
    }
    return map;
  }, [boardState.columns, boardState.items]);

  // Unfiltered items per column for accurate server-index computation under active filters
  const unfilteredItemsByColumn = useMemo(() => {
    const map = new Map<string, Item[]>();
    for (const col of boardState.columns) {
      map.set(col.id, []);
    }
    for (const item of allBoardItems) {
      const list = map.get(item.column_id);
      if (list) {
        list.push(item);
      }
    }
    for (const list of map.values()) {
      list.sort((a, b) => a.position - b.position);
    }
    return map;
  }, [boardState.columns, allBoardItems]);

  const activeItem = useMemo(
    () => allBoardItems.find((i) => i.id === activeItemId) ?? null,
    [allBoardItems, activeItemId]
  );

  function handleDragStart(event: DragStartEvent) {
    setActiveItemId(String(event.active.id));
  }

  function handleDragEnd(event: DragEndEvent) {
    setActiveItemId(null);
    const { active, over } = event;
    if (!over) return;

    const draggedId = String(active.id);
    const overId = String(over.id);

    const draggedItem = allBoardItems.find((i) => i.id === draggedId);
    if (!draggedItem) return;

    const sourceUnfiltered =
      unfilteredItemsByColumn.get(draggedItem.column_id) ?? [];
    const currentUnfilteredIndex = sourceUnfiltered.findIndex(
      (i) => i.id === draggedId
    );

    let targetColumnId: string;
    let targetPosition: number;

    if (overId.startsWith('column:')) {
      targetColumnId = overId.slice('column:'.length);
      const targetUnfiltered = unfilteredItemsByColumn.get(targetColumnId) ?? [];
      targetPosition =
        draggedItem.column_id === targetColumnId
          ? Math.max(0, targetUnfiltered.length - 1)
          : targetUnfiltered.length;
    } else {
      const overItem = allBoardItems.find((i) => i.id === overId);
      if (!overItem) return;
      if (overItem.id === draggedItem.id) return;

      targetColumnId = overItem.column_id;
      const targetUnfiltered = unfilteredItemsByColumn.get(targetColumnId) ?? [];
      const overUnfilteredIndex = targetUnfiltered.findIndex(
        (i) => i.id === overItem.id
      );
      targetPosition =
        overUnfilteredIndex >= 0 ? overUnfilteredIndex : targetUnfiltered.length;
    }

    if (
      draggedItem.column_id === targetColumnId &&
      currentUnfilteredIndex === targetPosition
    ) {
      return;
    }

    void onMoveItem(draggedId, targetColumnId, targetPosition);
  }

  const allFilteredOut =
    allBoardItems.length > 0 && boardState.items.length === 0;

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={closestCorners}
      onDragStart={handleDragStart}
      onDragEnd={handleDragEnd}
      onDragCancel={() => setActiveItemId(null)}
    >
      <div className="mx-auto max-w-[1600px] px-4 sm:px-6 pt-4 pb-6">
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

        <div className="overflow-x-auto">
          <div className="flex items-start gap-4 pb-4">
            {boardState.columns.map((column) => (
              <KanbanColumn
                key={column.id}
                column={column}
                items={itemsByColumn.get(column.id) ?? []}
                itemTypes={boardState.item_types ?? []}
                customFields={boardState.custom_fields ?? []}
                itemTitleById={itemTitleById}
                memberNameById={memberNameById}
                memberColorById={memberColorById}
                teamNameById={teamNameById}
                teamColorById={teamColorById}
                onAddCard={onAddCard}
                onEditCard={onEditCard}
              />
            ))}
          </div>
        </div>
      </div>

      <DragOverlay>
        {activeItem ? (
          <KanbanCard
            item={activeItem}
            itemTypes={boardState.item_types ?? []}
            customFields={boardState.custom_fields ?? []}
            parentTitle={
              activeItem.parent_item_id
                ? itemTitleById.get(activeItem.parent_item_id)
                : undefined
            }
            assigneeName={
              activeItem.assignee_user_id
                ? memberNameById.get(activeItem.assignee_user_id)
                : undefined
            }
            assigneeColor={
              activeItem.assignee_user_id
                ? memberColorById?.get(activeItem.assignee_user_id)
                : undefined
            }
            teamName={
              activeItem.assignee_team_id
                ? teamNameById.get(activeItem.assignee_team_id)
                : undefined
            }
            teamColor={
              activeItem.assignee_team_id
                ? teamColorById?.get(activeItem.assignee_team_id)
                : undefined
            }
            isOverlay
          />
        ) : null}
      </DragOverlay>
    </DndContext>
  );
}
