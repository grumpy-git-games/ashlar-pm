import { useMemo, useState } from 'react';
import {
  DndContext,
  DragOverlay,
  KeyboardSensor,
  PointerSensor,
  closestCorners,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragStartEvent,
} from '@dnd-kit/core';
import { sortableKeyboardCoordinates } from '@dnd-kit/sortable';
import type { BoardStateResponse, Item } from '../types';
import { KanbanCard } from './KanbanCard';
import { KanbanColumn } from './KanbanColumn';

interface BoardViewProps {
  boardState: BoardStateResponse;
  allBoardItems: Item[];
  memberNameById: Map<string, string>;
  teamNameById: Map<string, string>;
  onMoveItem: (
    itemId: string,
    targetColumnId: string,
    targetPosition: number
  ) => Promise<void>;
  onAddCard: (columnId: string) => void;
  onEditCard: (item: Item) => void;
}

export function BoardView({
  boardState,
  allBoardItems,
  memberNameById,
  teamNameById,
  onMoveItem,
  onAddCard,
  onEditCard,
}: BoardViewProps) {
  const [activeItemId, setActiveItemId] = useState<string | null>(null);

  const sensors = useSensors(
    useSensor(PointerSensor, {
      activationConstraint: { distance: 6 },
    }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    })
  );

  const itemTitleById = useMemo(
    () => new Map(allBoardItems.map((i) => [i.id, i.title])),
    [allBoardItems]
  );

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

  const activeItem = useMemo(
    () => boardState.items.find((i) => i.id === activeItemId) ?? null,
    [boardState.items, activeItemId]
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

    const draggedItem = boardState.items.find((i) => i.id === draggedId);
    if (!draggedItem) return;

    let targetColumnId: string;
    let targetPosition: number;

    if (overId.startsWith('column:')) {
      targetColumnId = overId.slice('column:'.length);
      const colItems = itemsByColumn.get(targetColumnId) ?? [];
      targetPosition =
        draggedItem.column_id === targetColumnId
          ? Math.max(0, colItems.length - 1)
          : colItems.length;
    } else {
      const overItem = boardState.items.find((i) => i.id === overId);
      if (!overItem) return;
      targetColumnId = overItem.column_id;
      const colItems = (itemsByColumn.get(targetColumnId) ?? []).filter(
        (i) => i.id !== draggedId
      );
      const overIndex = colItems.findIndex((i) => i.id === overItem.id);
      targetPosition = overIndex >= 0 ? overIndex : colItems.length;
    }

    if (
      draggedItem.column_id === targetColumnId &&
      draggedItem.position === targetPosition
    ) {
      return;
    }

    void onMoveItem(draggedId, targetColumnId, targetPosition);
  }

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={closestCorners}
      onDragStart={handleDragStart}
      onDragEnd={handleDragEnd}
    >
      <div className="mx-auto max-w-[1600px] overflow-x-auto px-4 sm:px-6 py-6">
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
              teamNameById={teamNameById}
              onAddCard={onAddCard}
              onEditCard={onEditCard}
            />
          ))}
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
            teamName={
              activeItem.assignee_team_id
                ? teamNameById.get(activeItem.assignee_team_id)
                : undefined
            }
            isOverlay
          />
        ) : null}
      </DragOverlay>
    </DndContext>
  );
}
