import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, ApiError } from './api';
import { AshlarIcon } from './components/AshlarIcon';
import { AuthScreen } from './components/AuthScreen';
import {
  BoardFilterBar,
  EMPTY_FILTERS,
  type BoardFilters,
} from './components/BoardFilterBar';
import { BoardDiscussionDrawer } from './components/BoardDiscussionDrawer';
import { BoardHeader } from './components/BoardHeader';
import { BoardSettingsModal } from './components/BoardSettingsModal';
import { BoardView } from './components/BoardView';
import { DemoBanner } from './components/DemoBanner';
import { ItemModal, type ItemFormValues } from './components/ItemModal';
import { ReleaseNotesModal } from './components/ReleaseNotesModal';
import { SprintManagerModal } from './components/SprintManagerModal';
import { TeamTriageDrawer } from './components/TeamTriageDrawer';
import { TopBar, type CreateBoardInput } from './components/TopBar';
import { TriageDrawer } from './components/TriageDrawer';
import {
  WorkspaceSettingsModal,
  type WorkspaceTab,
} from './components/WorkspaceSettingsModal';
import { WorkspaceGuideModal } from './components/WorkspaceGuideModal';
import { useTheme } from './hooks/useTheme';
import type {
  AuthResponse,
  Board,
  BoardCategory,
  BoardStateResponse,
  BurndownResponse,
  Item,
  NotificationRecord,
  OrganizationItemType,
  OrganizationMembership,
  OrgMember,
  Sprint,
  TeamWithMembers,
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

function readInviteTokenFromUrl(): string | null {
  const params = new URLSearchParams(window.location.search);
  const tok = params.get('invite');
  return tok && tok.trim() ? tok.trim() : null;
}

function clearInviteQueryParam() {
  const url = new URL(window.location.href);
  if (url.searchParams.has('invite')) {
    url.searchParams.delete('invite');
    window.history.replaceState({}, '', url.pathname + url.search);
  }
}

export default function App() {
  const { preference: theme, setPreference: setTheme } = useTheme();
  const searchInputRef = useRef<HTMLInputElement>(null);

  const [inviteToken, setInviteToken] = useState<string | null>(() =>
    readInviteTokenFromUrl()
  );
  const [auth, setAuth] = useState<AuthResponse | null>(null);
  const [loadingAuth, setLoadingAuth] = useState(true);

  const [orgs, setOrgs] = useState<OrganizationMembership[]>([]);
  const [orgMembers, setOrgMembers] = useState<OrgMember[]>([]);
  const [teams, setTeams] = useState<TeamWithMembers[]>([]);
  const [boardCategories, setBoardCategories] = useState<BoardCategory[]>([]);
  const [orgItemTypes, setOrgItemTypes] = useState<OrganizationItemType[]>([]);
  const [notifications, setNotifications] = useState<NotificationRecord[]>([]);
  const [unreadNotifications, setUnreadNotifications] = useState(0);

  const [boards, setBoards] = useState<Board[]>([]);
  const [activeBoardId, setActiveBoardId] = useState<string | null>(null);
  const [boardState, setBoardState] = useState<BoardStateResponse | null>(null);
  const [sprints, setSprints] = useState<Sprint[]>([]);
  const [selectedSprintId, setSelectedSprintId] = useState<string>('');
  const [burndown, setBurndown] = useState<BurndownResponse | null>(null);
  const [showBurndown, setShowBurndown] = useState(false);
  const [filters, setFilters] = useState<BoardFilters>(EMPTY_FILTERS);
  const [error, setError] = useState<string | null>(null);

  const [itemModalOpen, setItemModalOpen] = useState(false);
  const [modalColumnId, setModalColumnId] = useState<string | undefined>(
    undefined
  );
  const [editingItem, setEditingItem] = useState<Item | null>(null);
  const [triageOpen, setTriageOpen] = useState(false);
  const [teamTriageOpen, setTeamTriageOpen] = useState(false);
  const [sprintManagerOpen, setSprintManagerOpen] = useState(false);
  const [discussionOpen, setDiscussionOpen] = useState(false);
  const [boardSettingsOpen, setBoardSettingsOpen] = useState(false);
  const [releaseNotesOpen, setReleaseNotesOpen] = useState(false);
  const [workspaceSettingsOpen, setWorkspaceSettingsOpen] = useState(false);
  const [workspaceSettingsTab, setWorkspaceSettingsTab] =
    useState<WorkspaceTab>('members');
  const [guideOpen, setGuideOpen] = useState(false);
  const [togglingGamification, setTogglingGamification] = useState(false);
  const [resettingDemo, setResettingDemo] = useState(false);
  const [switchingDemoUser, setSwitchingDemoUser] = useState(false);

  const isDemoMode = Boolean(auth?.demo_mode) || auth?.user.email === DEMO_USER_EMAIL;

  const loadOrgContext = useCallback(async () => {
    const [orgList, memberList, teamList, catList, typeList, notifRes] =
      await Promise.all([
        api.listOrgs(),
        api.listOrgMembers(),
        api.listTeams(),
        api.listBoardCategories(),
        api.listItemTypes(),
        api.listNotifications(false),
      ]);
    setOrgs(orgList);
    setOrgMembers(memberList);
    setTeams(teamList);
    setBoardCategories(catList);
    setOrgItemTypes(typeList);
    setNotifications(notifRes.notifications);
    setUnreadNotifications(notifRes.unread_count);
  }, []);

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
    async (
      boardId: string,
      preferredSprintId?: string,
      includeArchived = false
    ) => {
      const [state, sprintList] = await Promise.all([
        api.getBoardState(boardId, includeArchived),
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
    const [boardList, state, sprintList] = await Promise.all([
      api.listBoards(),
      api.getBoardState(activeBoardId, filters.includeArchived),
      api.listSprints(activeBoardId),
    ]);
    setBoards(boardList);
    setBoardState(state);
    setSprints(sprintList);
    const chartSprintId =
      selectedSprintId ||
      sprintList.find((s) => s.status === 'active')?.id ||
      sprintList[0]?.id ||
      null;
    await Promise.all([
      loadBurndownForSprint(chartSprintId),
      loadOrgContext(),
    ]);
  }, [
    activeBoardId,
    filters.includeArchived,
    selectedSprintId,
    loadBurndownForSprint,
    loadOrgContext,
  ]);

  const loadWorkspace = useCallback(
    async (
      preferredBoardId?: string,
      sessionOverride?: { userId: string; role: string }
    ) => {
      const [
        list,
        orgList,
        memberList,
        teamList,
        catList,
        typeList,
        notifRes,
      ] = await Promise.all([
        api.listBoards(),
        api.listOrgs(),
        api.listOrgMembers(),
        api.listTeams(),
        api.listBoardCategories(),
        api.listItemTypes(),
        api.listNotifications(false),
      ]);
      setBoards(list);
      setOrgs(orgList);
      setOrgMembers(memberList);
      setTeams(teamList);
      setBoardCategories(catList);
      setOrgItemTypes(typeList);
      setNotifications(notifRes.notifications);
      setUnreadNotifications(notifRes.unread_count);

      const selected =
        (preferredBoardId && list.find((b) => b.id === preferredBoardId)?.id) ||
        list[0]?.id ||
        null;
      setActiveBoardId(selected);

      // Automatically enable calm "My Focus" filtering for non-admin team members
      // so artists/engineers land straight on their own & team's cards (toggleable in 1 click).
      const activeUserId = sessionOverride?.userId ?? auth?.user.id;
      const activeRole = sessionOverride?.role ?? auth?.role;
      const belongsToTeam =
        Boolean(activeUserId) &&
        teamList.some((t) =>
          t.members.some((m) => m.user_id === activeUserId)
        );
      const autoFocus = activeRole === 'member' && belongsToTeam;
      setFilters({ ...EMPTY_FILTERS, myFocus: autoFocus });

      if (selected) {
        await loadBoardData(selected, '', false);
      } else {
        setBoardState(null);
        setSprints([]);
        setBurndown(null);
      }
    },
    [loadBoardData, auth?.user.id, auth?.role]
  );

  useEffect(() => {
    api
      .me()
      .then(async (session) => {
        let activeSession = session;
        const pendingInvite = readInviteTokenFromUrl();
        if (pendingInvite) {
          try {
            activeSession = await api.acceptInvite({ token: pendingInvite });
            clearInviteQueryParam();
            setInviteToken(null);
          } catch (err) {
            setError(
              err instanceof ApiError
                ? err.message
                : 'Could not accept organization invite'
            );
          }
        }
        setAuth(activeSession);
        await loadWorkspace(undefined, {
          userId: activeSession.user.id,
          role: activeSession.role,
        });
      })
      .catch(() => {
        setAuth(null);
      })
      .finally(() => setLoadingAuth(false));
  }, [loadWorkspace]);

  // Keyboard shortcuts: 'N' for New Card, '/' to focus Board Filter search
  useEffect(() => {
    if (!auth || !boardState) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.metaKey ||
        e.ctrlKey ||
        e.altKey ||
        itemModalOpen ||
        triageOpen ||
        teamTriageOpen ||
        sprintManagerOpen ||
        discussionOpen ||
        boardSettingsOpen ||
        releaseNotesOpen ||
        workspaceSettingsOpen ||
        guideOpen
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
      if (e.key === '/') {
        e.preventDefault();
        searchInputRef.current?.focus();
        return;
      }
      if (e.key.toLowerCase() === 'n') {
        e.preventDefault();
        setEditingItem(null);
        setModalColumnId(boardState.columns[0]?.id);
        setItemModalOpen(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    auth,
    boardState,
    itemModalOpen,
    triageOpen,
    teamTriageOpen,
    sprintManagerOpen,
    discussionOpen,
    boardSettingsOpen,
    releaseNotesOpen,
    workspaceSettingsOpen,
    guideOpen,
  ]);

  const memberNameById = useMemo(
    () => new Map(orgMembers.map((m) => [m.user_id, m.display_name])),
    [orgMembers]
  );

  const teamNameById = useMemo(
    () => new Map(teams.map((t) => [t.id, t.name])),
    [teams]
  );

  const totalTeamTriageCount = useMemo(
    () => teams.reduce((sum, t) => sum + t.unassigned_triage_count, 0),
    [teams]
  );

  const buildVersions = useMemo(() => {
    if (!boardState) return [];
    const set = new Set<string>();
    for (const item of boardState.items) {
      if (item.build_version) set.add(item.build_version);
    }
    return Array.from(set).sort();
  }, [boardState]);

  const userTeamIds = useMemo(() => {
    if (!auth) return new Set<string>();
    return new Set(
      teams
        .filter((t) => t.members.some((m) => m.user_id === auth.user.id))
        .map((t) => t.id)
    );
  }, [teams, auth]);

  const userTeamNames = useMemo(() => {
    if (!auth) return [];
    return teams
      .filter((t) => t.members.some((m) => m.user_id === auth.user.id))
      .map((t) => t.name);
  }, [teams, auth]);

  const filteredBoardState = useMemo<BoardStateResponse | null>(() => {
    if (!boardState) return null;
    const searchLower = filters.search.trim().toLowerCase();

    const filteredItems = boardState.items.filter((item) => {
      if (selectedSprintId && item.sprint_id !== selectedSprintId) return false;
      if (filters.myFocus && auth) {
        const assignedToMe = item.assignee_user_id === auth.user.id;
        const assignedToMyTeam =
          item.assignee_team_id !== null &&
          userTeamIds.has(item.assignee_team_id);
        if (!assignedToMe && !assignedToMyTeam) return false;
      }
      if (filters.itemType && item.item_type !== filters.itemType) return false;
      if (filters.subtaskMode === 'top_level' && item.parent_item_id !== null)
        return false;
      if (filters.subtaskMode === 'subtasks' && item.parent_item_id === null)
        return false;
      if (filters.priority && item.priority !== filters.priority) return false;
      if (filters.severity && item.severity !== filters.severity) return false;
      if (filters.teamId && item.assignee_team_id !== filters.teamId)
        return false;
      if (filters.assigneeUserId === 'unassigned') {
        if (item.assignee_user_id !== null) return false;
      } else if (
        filters.assigneeUserId &&
        item.assignee_user_id !== filters.assigneeUserId
      ) {
        return false;
      }
      if (
        filters.buildVersion &&
        item.build_version !== filters.buildVersion
      ) {
        return false;
      }
      if (searchLower) {
        const cfText = Object.values(item.custom_fields ?? {})
          .map((v) => String(v ?? ''))
          .join(' ');
        const hay =
          `${item.title} ${item.description ?? ''} ${item.deal_contact ?? ''} ${item.build_version ?? ''} ${cfText}`.toLowerCase();
        if (!hay.includes(searchLower)) return false;
      }
      return true;
    });

    return { ...boardState, items: filteredItems };
  }, [boardState, selectedSprintId, filters, auth, userTeamIds]);

  const defaultSprintIdForNewCard = useMemo(() => {
    if (selectedSprintId) return selectedSprintId;
    return sprints.find((s) => s.status === 'active')?.id ?? null;
  }, [selectedSprintId, sprints]);

  async function handleAuthenticated(session: AuthResponse) {
    setAuth(session);
    setError(null);
    await loadWorkspace(session.default_board_id, {
      userId: session.user.id,
      role: session.role,
    });
  }

  async function handleLogout() {
    await api.logout();
    setAuth(null);
    setOrgs([]);
    setOrgMembers([]);
    setTeams([]);
    setBoardCategories([]);
    setOrgItemTypes([]);
    setNotifications([]);
    setUnreadNotifications(0);
    setBoards([]);
    setActiveBoardId(null);
    setBoardState(null);
    setSprints([]);
    setBurndown(null);
    setShowBurndown(false);
    setTriageOpen(false);
    setTeamTriageOpen(false);
    setSprintManagerOpen(false);
    setDiscussionOpen(false);
    setBoardSettingsOpen(false);
    setReleaseNotesOpen(false);
    setWorkspaceSettingsOpen(false);
    setGuideOpen(false);
  }

  async function handleSwitchOrg(orgId: string) {
    setError(null);
    try {
      const switched = await api.switchOrg(orgId);
      setAuth(switched);
      await loadWorkspace(undefined, {
        userId: switched.user.id,
        role: switched.role,
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to switch organization'
      );
    }
  }

  async function handleSwitchDemoUser(userId: string) {
    setSwitchingDemoUser(true);
    setError(null);
    setItemModalOpen(false);
    setBoardSettingsOpen(false);
    setWorkspaceSettingsOpen(false);
    setTeamTriageOpen(false);
    setDiscussionOpen(false);
    setTriageOpen(false);
    try {
      const switched = await api.switchDemoUser(userId);
      setAuth(switched);
      await loadWorkspace(activeBoardId ?? undefined, {
        userId: switched.user.id,
        role: switched.role,
      });
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to switch demo perspective'
      );
    } finally {
      setSwitchingDemoUser(false);
    }
  }

  async function handleResetDemo() {
    setResettingDemo(true);
    setError(null);
    try {
      await api.resetDemoData();
      await loadWorkspace(
        undefined,
        auth ? { userId: auth.user.id, role: auth.role } : undefined
      );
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
    const keepFocus = auth?.role === 'member' && userTeamIds.size > 0;
    setFilters({ ...EMPTY_FILTERS, myFocus: keepFocus });
    try {
      await loadBoardData(boardId, '', false);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to load board');
    }
  }

  async function handleFiltersChange(next: BoardFilters) {
    const archivedChanged = next.includeArchived !== filters.includeArchived;
    setFilters(next);
    if (archivedChanged && activeBoardId) {
      try {
        const state = await api.getBoardState(
          activeBoardId,
          next.includeArchived
        );
        setBoardState(state);
      } catch (err) {
        setError(
          err instanceof ApiError ? err.message : 'Failed to reload board'
        );
      }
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

  async function handleCreateBoard(payload: CreateBoardInput) {
    const created = await api.createBoard(payload);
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
        parent_item_id: values.parent_item_id,
        assignee_user_id: values.assignee_user_id,
        assignee_team_id: values.assignee_team_id,
        item_type: values.item_type,
        title: values.title,
        description: values.description || null,
        priority: values.priority,
        severity: values.severity || null,
        build_version: values.build_version || null,
        story_points: values.story_points,
        deal_value_cents: values.deal_value_cents,
        deal_contact: values.deal_contact || null,
        due_date: values.due_date,
        custom_fields: values.custom_fields,
      });
    } else {
      await api.createItem(activeBoardId, {
        column_id: values.column_id || undefined,
        sprint_id: values.sprint_id,
        parent_item_id: values.parent_item_id,
        assignee_user_id: values.assignee_user_id,
        assignee_team_id: values.assignee_team_id,
        item_type: values.item_type,
        title: values.title,
        description: values.description || undefined,
        priority: values.priority,
        severity: values.severity || null,
        build_version: values.build_version || undefined,
        story_points: values.story_points,
        deal_value_cents: values.deal_value_cents,
        deal_contact: values.deal_contact || undefined,
        due_date: values.due_date,
        custom_fields: values.custom_fields,
      });
    }
    await refreshActiveBoard();
  }

  async function handleArchiveToggle(item: Item) {
    if (item.archived_at) {
      await api.restoreItem(item.id);
    } else {
      await api.archiveItem(item.id);
    }
    await refreshActiveBoard();
  }

  async function handleDeleteItem(item: Item) {
    await api.deleteItem(item.id);
    await refreshActiveBoard();
  }

  async function handleMarkNotificationRead(id: string) {
    await api.markNotificationRead(id);
    await loadOrgContext();
  }

  async function handleMarkAllNotificationsRead() {
    await api.markAllNotificationsRead();
    await loadOrgContext();
  }

  function handleNavigateNotification(notification: NotificationRecord) {
    if (notification.event_type === 'team.task_unassigned') {
      setTeamTriageOpen(true);
      return;
    }
    const targetBoardId =
      typeof notification.payload.board_id === 'string'
        ? notification.payload.board_id
        : null;
    if (targetBoardId && targetBoardId !== activeBoardId) {
      void handleSelectBoard(targetBoardId);
    }
    if (
      notification.event_type === 'board.message_posted' ||
      (notification.event_type === 'item.mentioned' &&
        !notification.item_id &&
        typeof notification.payload.board_message_id === 'string')
    ) {
      setDiscussionOpen(true);
      return;
    }
    if (notification.item_id && boardState) {
      const found = boardState.items.find((i) => i.id === notification.item_id);
      if (found) {
        setEditingItem(found);
        setModalColumnId(found.column_id);
        setItemModalOpen(true);
      }
    }
  }

  if (loadingAuth) {
    return (
      <div className="min-h-screen flex flex-col items-center justify-center gap-3 bg-[#F8F9FA] dark:bg-[#1E242B] text-sm text-slate-500 dark:text-slate-400">
        <AshlarIcon className="h-9 w-9 text-slate-700 dark:text-slate-200 animate-pulse" />
        <span>Loading workspace…</span>
      </div>
    );
  }

  if (!auth) {
    return (
      <AuthScreen
        inviteToken={inviteToken}
        onAuthenticated={handleAuthenticated}
        onClearInvite={() => {
          clearInviteQueryParam();
          setInviteToken(null);
        }}
      />
    );
  }

  return (
    <div className="min-h-screen bg-[#F8F9FA] dark:bg-[#1E242B] text-slate-900 dark:text-slate-100">
      {isDemoMode && (
        <DemoBanner
          currentUserId={auth.user.id}
          currentUserEmail={auth.user.email}
          members={orgMembers}
          switchingUser={switchingDemoUser}
          resetting={resettingDemo}
          onSwitchUser={handleSwitchDemoUser}
          onReset={handleResetDemo}
          onOpenGuide={() => setGuideOpen(true)}
        />
      )}

      <TopBar
        auth={auth}
        orgs={orgs}
        boards={boards}
        categories={boardCategories}
        teams={teams}
        orgItemTypes={orgItemTypes}
        activeBoard={boardState?.board ?? null}
        untriagedCount={boardState?.untriaged_feedback_count ?? 0}
        teamTriageCount={totalTeamTriageCount}
        notifications={notifications}
        unreadNotifications={unreadNotifications}
        onSelectBoard={handleSelectBoard}
        onCreateBoard={handleCreateBoard}
        onSwitchOrg={handleSwitchOrg}
        onOpenNewItem={() => {
          setEditingItem(null);
          setModalColumnId(boardState?.columns[0]?.id);
          setItemModalOpen(true);
        }}
        onOpenTriage={() => setTriageOpen(true)}
        onOpenTeamTriage={() => setTeamTriageOpen(true)}
        onOpenGuide={() => setGuideOpen(true)}
        onOpenWorkspaceSettings={(tab = 'members') => {
          setWorkspaceSettingsTab(tab);
          setWorkspaceSettingsOpen(true);
        }}
        onMarkNotificationRead={handleMarkNotificationRead}
        onMarkAllNotificationsRead={handleMarkAllNotificationsRead}
        onNavigateNotification={handleNavigateNotification}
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
            categories={boardCategories}
            sprints={sprints}
            teams={teams}
            selectedSprintId={selectedSprintId}
            burndown={burndown}
            showBurndown={showBurndown}
            toggling={togglingGamification}
            onSelectSprint={(id) => void handleSelectSprint(id)}
            onToggleBurndown={() => setShowBurndown((prev) => !prev)}
            onOpenSprintManager={() => setSprintManagerOpen(true)}
            onOpenDiscussion={() => setDiscussionOpen(true)}
            onOpenReleaseNotes={() => setReleaseNotesOpen(true)}
            onOpenSettings={() => setBoardSettingsOpen(true)}
            onToggleGamification={handleToggleGamification}
          />
          <BoardFilterBar
            filters={filters}
            itemTypes={boardState.item_types ?? orgItemTypes}
            teams={teams}
            userTeamNames={userTeamNames}
            members={orgMembers}
            buildVersions={buildVersions}
            searchInputRef={searchInputRef}
            onChange={(next) => void handleFiltersChange(next)}
          />
          <BoardView
            boardState={filteredBoardState}
            allBoardItems={boardState.items}
            memberNameById={memberNameById}
            teamNameById={teamNameById}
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
        boardId={activeBoardId ?? ''}
        board={boardState?.board ?? null}
        columns={boardState?.columns ?? []}
        boardItems={boardState?.items ?? []}
        itemTypes={boardState?.item_types ?? orgItemTypes}
        customFields={boardState?.custom_fields ?? []}
        defaultItemType={boardState?.board.default_item_type}
        sprints={sprints}
        members={orgMembers}
        teams={teams}
        currentUserId={auth.user.id}
        currentUserRole={auth.role}
        defaultSprintId={defaultSprintIdForNewCard}
        initialColumnId={modalColumnId}
        editingItem={editingItem}
        onClose={() => setItemModalOpen(false)}
        onSelectItem={(item) => {
          setEditingItem(item);
          setModalColumnId(item.column_id);
          setItemModalOpen(true);
        }}
        onSubmit={handleSubmitItem}
        onArchiveToggle={handleArchiveToggle}
        onDeleteItem={handleDeleteItem}
        onMutated={refreshActiveBoard}
      />

      <TeamTriageDrawer
        open={teamTriageOpen}
        currentUserId={auth.user.id}
        teams={teams}
        orgMembers={orgMembers}
        onClose={() => setTeamTriageOpen(false)}
        onAssigned={refreshActiveBoard}
      />

      <WorkspaceSettingsModal
        open={workspaceSettingsOpen}
        initialTab={workspaceSettingsTab}
        auth={auth}
        orgs={orgs}
        members={orgMembers}
        teams={teams}
        categories={boardCategories}
        itemTypes={orgItemTypes}
        onClose={() => setWorkspaceSettingsOpen(false)}
        onSwitchOrg={handleSwitchOrg}
        onRefreshOrgData={refreshActiveBoard}
      />

      <WorkspaceGuideModal
        open={guideOpen}
        auth={auth}
        members={orgMembers}
        teams={teams}
        untriagedFeedbackCount={boardState?.untriaged_feedback_count ?? 0}
        teamTriageCount={totalTeamTriageCount}
        onClose={() => setGuideOpen(false)}
        onOpenWorkspaceSettings={(tab) => {
          setWorkspaceSettingsTab(tab);
          setWorkspaceSettingsOpen(true);
        }}
        onOpenTeamTriage={() => setTeamTriageOpen(true)}
        onOpenFeedbackTriage={() => setTriageOpen(true)}
        onOpenReleaseNotes={() => setReleaseNotesOpen(true)}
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

          <BoardDiscussionDrawer
            open={discussionOpen}
            board={boardState.board}
            boardItems={boardState.items}
            members={orgMembers}
            teams={teams}
            currentUserId={auth.user.id}
            currentUserRole={auth.role}
            onClose={() => setDiscussionOpen(false)}
            onOpenItem={(item) => {
              setDiscussionOpen(false);
              setEditingItem(item);
              setModalColumnId(item.column_id);
              setItemModalOpen(true);
            }}
            onMutated={refreshActiveBoard}
          />

          <SprintManagerModal
            open={sprintManagerOpen}
            boardId={activeBoardId}
            sprints={sprints}
            onClose={() => setSprintManagerOpen(false)}
            onChanged={async (sprintId) => {
              await loadBoardData(
                activeBoardId,
                selectedSprintId || sprintId,
                filters.includeArchived
              );
            }}
          />

          <BoardSettingsModal
            open={boardSettingsOpen}
            board={boardState.board}
            columns={boardState.columns}
            customFields={boardState.custom_fields ?? []}
            categories={boardCategories}
            orgItemTypes={orgItemTypes}
            teams={teams}
            members={orgMembers}
            currentUserId={auth.user.id}
            userRole={auth.role}
            togglingGamification={togglingGamification}
            onToggleGamification={handleToggleGamification}
            onBoardUpdated={refreshActiveBoard}
            onClose={() => setBoardSettingsOpen(false)}
          />

          <ReleaseNotesModal
            open={releaseNotesOpen}
            boardId={activeBoardId}
            boardName={boardState.board.name}
            sprints={sprints}
            buildVersions={buildVersions}
            onClose={() => setReleaseNotesOpen(false)}
          />
        </>
      )}
    </div>
  );
}
