import { useCallback, useEffect, useMemo, useState } from 'react';
import { api, ApiError } from './api';
import { AuthScreen } from './components/AuthScreen';
import { BoardHeader } from './components/BoardHeader';
import { BoardSettingsModal } from './components/BoardSettingsModal';
import { BoardView } from './components/BoardView';
import { DemoBanner } from './components/DemoBanner';
import { ItemModal, type ItemFormValues } from './components/ItemModal';
import { SprintManagerModal } from './components/SprintManagerModal';
import { TopBar } from './components/TopBar';
import { TriageDrawer } from './components/TriageDrawer';
import { useTheme } from './hooks/useTheme';
import type {
  AuthResponse,
  Board,
  BoardStateResponse,
  BurndownResponse,
  Item,
  Sprint,
} from './types';

const DEMO_USER_EMAIL = 'ashlar@example.com';

function applyOptimisticMove(
  state: BoardStateResponse,
  itemId: string,
  targetColumnId: string,
  targetPosition: number
): BoardStateResponse {
  const moving = state.items.find((i) => i.id === itemId);
  if (!moving) return state;

  const byCol = new Map<string, Item[]>();
  for (const col of state.columns) {
    byCol.set(col.id, []);
  }
  for (const item of state.items) {
    if (item.id === itemId) continue;
    byCol.get(item.column_id)?.push(item);
  }
  for (const list of byCol.values()) {
    list.sort((a, b) => a.position - b.position);
  }

  const targetList = byCol.get(targetColumnId);
  if (!targetList) return state;
  const clamped = Math.max(0, Math.min(targetPosition, targetList.length));
  targetList.splice(clamped, 0, { ...moving, column_id: targetColumnId });

  const nextItems: Item[] = [];
  for (const list of byCol.values()) {
    list.forEach((item, idx) => {
      nextItems.push({ ...item, position: idx });
    });
  }

  return { ...state, items: nextItems };
}

export default function App() {
  const { preference: theme, setPreference: setTheme } = useTheme();
  const [auth, setAuth] = useState<AuthResponse | null>(null);
  const [loadingAuth, setLoadingAuth] = useState(true);
  const [boards, setBoards] = useState<Board[]>([]);
  const [activeBoardId, setActiveBoardId] = useState<string | null>(null);
  const [boardState, setBoardState] = useState<BoardStateResponse | null>(null);
  const [sprints, setSprints] = useState<Sprint[]>([]);
  const [selectedSprintId, setSelectedSprintId] = useState<string>('');
  const [burndown, setBurndown] = useState<BurndownResponse | null>(null);
  const [showBurndown, setShowBurndown] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [itemModalOpen, setItemModalOpen] = useState(false);
  const [modalColumnId, setModalColumnId] = useState<string | undefined>(
    undefined
  );
  const [editingItem, setEditingItem] = useState<Item | null>(null);
  const [triageOpen, setTriageOpen] = useState(false);
  const [sprintManagerOpen, setSprintManagerOpen] = useState(false);
  const [boardSettingsOpen, setBoardSettingsOpen] = useState(false);
  const [togglingGamification, setTogglingGamification] = useState(false);
  const [resettingDemo, setResettingDemo] = useState(false);

  const isDemoUser = auth?.user.email === DEMO_USER_EMAIL;

  const loadBurndownForSprint = useCallback(async (sprintId: string | null) => {
    if (!sprintId) {
      setBurndown(null);
      return;
    }
    try {
      const data = await api.getSprintBurndown(sprintId);
      setBurndown(data);
    } catch {
      setBurndown(null);
    }
  }, []);

  const loadBoardData = useCallback(
    async (boardId: string, preferredSprintId?: string) => {
      const [state, sprintList] = await Promise.all([
        api.getBoardState(boardId),
        api.listSprints(boardId),
      ]);
      setBoardState(state);
      setSprints(sprintList);

      const resolvedSprintFilter =
        preferredSprintId !== undefined
          ? sprintList.some((s) => s.id === preferredSprintId)
            ? preferredSprintId
            : ''
          : '';
      setSelectedSprintId(resolvedSprintFilter);

      const chartSprint =
        (resolvedSprintFilter &&
          sprintList.find((s) => s.id === resolvedSprintFilter)) ||
        sprintList.find((s) => s.status === 'active') ||
        sprintList[0] ||
        null;

      if (chartSprint) {
        await loadBurndownForSprint(chartSprint.id);
      } else {
        setBurndown(null);
        setShowBurndown(false);
      }
    },
    [loadBurndownForSprint]
  );

  const refreshActiveBoard = useCallback(async () => {
    if (!activeBoardId) return;
    const [state, sprintList] = await Promise.all([
      api.getBoardState(activeBoardId),
      api.listSprints(activeBoardId),
    ]);
    setBoardState(state);
    setSprints(sprintList);
    const chartSprintId =
      selectedSprintId ||
      sprintList.find((s) => s.status === 'active')?.id ||
      sprintList[0]?.id ||
      null;
    await loadBurndownForSprint(chartSprintId);
  }, [activeBoardId, selectedSprintId, loadBurndownForSprint]);

  const loadWorkspace = useCallback(
    async (preferredBoardId?: string) => {
      const list = await api.listBoards();
      setBoards(list);
      const selected =
        (preferredBoardId && list.find((b) => b.id === preferredBoardId)?.id) ||
        list[0]?.id ||
        null;
      setActiveBoardId(selected);
      if (selected) {
        await loadBoardData(selected);
      } else {
        setBoardState(null);
        setSprints([]);
        setBurndown(null);
      }
    },
    [loadBoardData]
  );

  useEffect(() => {
    api
      .me()
      .then(async (session) => {
        setAuth(session);
        await loadWorkspace();
      })
      .catch(() => {
        setAuth(null);
      })
      .finally(() => setLoadingAuth(false));
  }, [loadWorkspace]);

  // Quick-create shortcut: press 'N' when no form field is focused
  useEffect(() => {
    if (!auth || !boardState) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.metaKey ||
        e.ctrlKey ||
        e.altKey ||
        itemModalOpen ||
        triageOpen ||
        sprintManagerOpen ||
        boardSettingsOpen ||
        e.key.toLowerCase() !== 'n'
      ) {
        return;
      }
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return;
      }
      e.preventDefault();
      setEditingItem(null);
      setModalColumnId(boardState.columns[0]?.id);
      setItemModalOpen(true);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    auth,
    boardState,
    itemModalOpen,
    triageOpen,
    sprintManagerOpen,
    boardSettingsOpen,
  ]);

  const filteredBoardState = useMemo<BoardStateResponse | null>(() => {
    if (!boardState) return null;
    if (!selectedSprintId) return boardState;
    return {
      ...boardState,
      items: boardState.items.filter((i) => i.sprint_id === selectedSprintId),
    };
  }, [boardState, selectedSprintId]);

  const defaultSprintIdForNewCard = useMemo(() => {
    if (selectedSprintId) return selectedSprintId;
    return sprints.find((s) => s.status === 'active')?.id ?? null;
  }, [selectedSprintId, sprints]);

  async function handleAuthenticated(session: AuthResponse) {
    setAuth(session);
    setError(null);
    await loadWorkspace(session.default_board_id);
  }

  async function handleLogout() {
    await api.logout();
    setAuth(null);
    setBoards([]);
    setActiveBoardId(null);
    setBoardState(null);
    setSprints([]);
    setBurndown(null);
    setShowBurndown(false);
    setTriageOpen(false);
    setSprintManagerOpen(false);
    setBoardSettingsOpen(false);
  }

  async function handleResetDemo() {
    setResettingDemo(true);
    setError(null);
    try {
      await api.resetDemoData();
      await loadWorkspace();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to reset demo workspace'
      );
    } finally {
      setResettingDemo(false);
    }
  }

  async function handleSelectBoard(boardId: string) {
    setActiveBoardId(boardId);
    setError(null);
    setShowBurndown(false);
    try {
      await loadBoardData(boardId);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to load board');
    }
  }

  async function handleSelectSprint(sprintId: string) {
    setSelectedSprintId(sprintId);
    const chartTarget =
      sprintId ||
      sprints.find((s) => s.status === 'active')?.id ||
      sprints[0]?.id ||
      null;
    await loadBurndownForSprint(chartTarget);
  }

  async function handleCreateBoard(name: string) {
    const created = await api.createBoard({ name });
    await loadWorkspace(created.id);
  }

  async function handleToggleGamification(enabled: boolean) {
    if (!activeBoardId || !boardState) return;
    setTogglingGamification(true);
    setError(null);
    try {
      const updated = await api.updateBoard(activeBoardId, {
        gamification_enabled: enabled,
      });
      setBoardState((prev) => (prev ? { ...prev, board: updated } : prev));
      setBoards((prev) =>
        prev.map((b) => (b.id === updated.id ? updated : b))
      );
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to update board setting'
      );
    } finally {
      setTogglingGamification(false);
    }
  }

  async function handleMoveItem(
    itemId: string,
    targetColumnId: string,
    targetPosition: number
  ) {
    if (!boardState || !activeBoardId) return;
    const previous = boardState;
    setBoardState(
      applyOptimisticMove(boardState, itemId, targetColumnId, targetPosition)
    );
    try {
      await api.moveItem(itemId, {
        target_column_id: targetColumnId,
        target_position: targetPosition,
      });
      await refreshActiveBoard();
    } catch (err) {
      setBoardState(previous);
      setError(err instanceof ApiError ? err.message : 'Failed to move card');
    }
  }

  async function handleSubmitItem(values: ItemFormValues) {
    if (!activeBoardId) return;
    if (editingItem) {
      await api.updateItem(editingItem.id, {
        sprint_id: values.sprint_id,
        item_type: values.item_type,
        title: values.title,
        description: values.description || null,
        priority: values.priority,
        severity: values.severity || null,
        build_version: values.build_version || null,
        story_points: values.story_points,
        deal_value_cents: values.deal_value_cents,
        deal_contact: values.deal_contact || null,
      });
    } else {
      await api.createItem(activeBoardId, {
        column_id: values.column_id || undefined,
        sprint_id: values.sprint_id,
        item_type: values.item_type,
        title: values.title,
        description: values.description || undefined,
        priority: values.priority,
        severity: values.severity || null,
        build_version: values.build_version || undefined,
        story_points: values.story_points,
        deal_value_cents: values.deal_value_cents,
        deal_contact: values.deal_contact || undefined,
      });
    }
    await refreshActiveBoard();
  }

  if (loadingAuth) {
    return (
      <div className="min-h-screen flex items-center justify-center bg-[#F8F9FA] dark:bg-[#1E242B] text-sm text-slate-500 dark:text-slate-400">
        Loading workspace…
      </div>
    );
  }

  if (!auth) {
    return <AuthScreen onAuthenticated={handleAuthenticated} />;
  }

  return (
    <div className="min-h-screen bg-[#F8F9FA] dark:bg-[#1E242B] text-slate-900 dark:text-slate-100">
      {isDemoUser && (
        <DemoBanner resetting={resettingDemo} onReset={handleResetDemo} />
      )}

      <TopBar
        auth={auth}
        boards={boards}
        activeBoard={boardState?.board ?? null}
        untriagedCount={boardState?.untriaged_feedback_count ?? 0}
        onSelectBoard={handleSelectBoard}
        onCreateBoard={handleCreateBoard}
        onOpenNewItem={() => {
          setEditingItem(null);
          setModalColumnId(boardState?.columns[0]?.id);
          setItemModalOpen(true);
        }}
        onOpenTriage={() => setTriageOpen(true)}
        theme={theme}
        onChangeTheme={setTheme}
        onLogout={handleLogout}
      />

      {error && (
        <div className="mx-auto max-w-[1600px] px-4 sm:px-6 pt-4">
          <div className="rounded-lg border border-red-300 dark:border-red-700/70 bg-red-50 dark:bg-red-950/40 px-3.5 py-2 text-xs text-red-700 dark:text-red-300">
            {error}
          </div>
        </div>
      )}

      {boardState && filteredBoardState ? (
        <>
          <BoardHeader
            boardState={boardState}
            sprints={sprints}
            selectedSprintId={selectedSprintId}
            burndown={burndown}
            showBurndown={showBurndown}
            toggling={togglingGamification}
            onSelectSprint={(id) => void handleSelectSprint(id)}
            onToggleBurndown={() => setShowBurndown((prev) => !prev)}
            onOpenSprintManager={() => setSprintManagerOpen(true)}
            onOpenSettings={() => setBoardSettingsOpen(true)}
            onToggleGamification={handleToggleGamification}
          />
          <BoardView
            boardState={filteredBoardState}
            onMoveItem={handleMoveItem}
            onAddCard={(columnId) => {
              setEditingItem(null);
              setModalColumnId(columnId);
              setItemModalOpen(true);
            }}
            onEditCard={(item) => {
              setEditingItem(item);
              setModalColumnId(item.column_id);
              setItemModalOpen(true);
            }}
          />
        </>
      ) : (
        <div className="p-8 text-center text-sm text-slate-500 dark:text-slate-400">
          Select or create a board to get started.
        </div>
      )}

      <ItemModal
        open={itemModalOpen}
        columns={boardState?.columns ?? []}
        sprints={sprints}
        defaultSprintId={defaultSprintIdForNewCard}
        initialColumnId={modalColumnId}
        editingItem={editingItem}
        onClose={() => setItemModalOpen(false)}
        onSubmit={handleSubmitItem}
      />

      {activeBoardId && boardState && (
        <>
          <TriageDrawer
            open={triageOpen}
            boardId={activeBoardId}
            items={boardState.items}
            onClose={() => setTriageOpen(false)}
            onMutated={refreshActiveBoard}
          />

          <SprintManagerModal
            open={sprintManagerOpen}
            boardId={activeBoardId}
            sprints={sprints}
            onClose={() => setSprintManagerOpen(false)}
            onChanged={async (sprintId) => {
              await loadBoardData(activeBoardId, selectedSprintId || sprintId);
            }}
          />

          <BoardSettingsModal
            open={boardSettingsOpen}
            board={boardState.board}
            togglingGamification={togglingGamification}
            onToggleGamification={handleToggleGamification}
            onClose={() => setBoardSettingsOpen(false)}
          />
        </>
      )}
    </div>
  );
}
