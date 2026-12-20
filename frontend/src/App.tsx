import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Plus, RefreshCw, X } from 'lucide-react';
import { api, ApiError } from './api';
import { AccountSecurityModal } from './components/AccountSecurityModal';
import { AshlarIcon } from './components/AshlarIcon';
import { AuthScreen } from './components/AuthScreen';
import {
  BoardFilterBar,
  EMPTY_FILTERS,
  type BoardFilters,
} from './components/BoardFilterBar';
import { BoardCalendarView } from './components/BoardCalendarView';
import { BoardDiscussionDrawer } from './components/BoardDiscussionDrawer';
import { BoardHeader } from './components/BoardHeader';
import { BoardSettingsModal } from './components/BoardSettingsModal';
import { BoardTableView } from './components/BoardTableView';
import { BoardView } from './components/BoardView';
import { CardSummaryModal } from './components/CardSummaryModal';
import { DemoBanner } from './components/DemoBanner';
import { GlobalSearchModal } from './components/GlobalSearchModal';
import { InboxDrawer, type InboxTab } from './components/InboxDrawer';
import {
  ItemModal,
  type ItemFormValues,
  type ItemModalTab,
} from './components/ItemModal';
import {
  hasOpenOverlay,
  ModalCloseButton,
  ModalShell,
} from './components/ModalShell';
import { MyWorkView } from './components/MyWorkView';
import { ReleaseNotesModal } from './components/ReleaseNotesModal';
import { SprintManagerModal } from './components/SprintManagerModal';
import { useToast } from './components/ToastProvider';
import { TopBar, type CreateBoardInput } from './components/TopBar';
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
  BoardViewMode,
  BurndownResponse,
  CardTemplate,
  Item,
  MyWorkSummary,
  NotificationRecord,
  OrganizationItemType,
  OrganizationMembership,
  OrgMember,
  SearchCommentHit,
  SearchItemHit,
  SearchMessageHit,
  Sprint,
  TeamWithMembers,
} from './types';

const DEMO_USER_EMAIL = 'ashlar@example.com';
const NOTIF_FOCUS_THROTTLE_MS = 30_000;

interface DeepLinkTarget {
  boardId: string | null;
  itemId: string | null;
  discussion: string | null;
  view: BoardViewMode | 'my-work' | null;
}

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

function readResetTokenFromUrl(): string | null {
  const params = new URLSearchParams(window.location.search);
  const tok = params.get('reset');
  return tok && tok.trim() ? tok.trim() : null;
}

function readDeepLinkFromUrl(): DeepLinkTarget {
  const params = new URLSearchParams(window.location.search);
  const boardId = params.get('board')?.trim() || null;
  const itemId = params.get('item')?.trim() || null;
  const discussion = params.get('discussion')?.trim() || null;
  const rawView = params.get('view')?.trim().toLowerCase() || '';
  const view: BoardViewMode | 'my-work' | null =
    rawView === 'table' ||
    rawView === 'calendar' ||
    rawView === 'kanban' ||
    rawView === 'my-work'
      ? rawView
      : null;
  return { boardId, itemId, discussion, view };
}

function clearInviteQueryParam() {
  const url = new URL(window.location.href);
  if (url.searchParams.has('invite')) {
    url.searchParams.delete('invite');
    window.history.replaceState({}, '', url.pathname + url.search);
  }
}

function clearResetQueryParam() {
  const url = new URL(window.location.href);
  if (url.searchParams.has('reset')) {
    url.searchParams.delete('reset');
    window.history.replaceState({}, '', url.pathname + url.search);
  }
}

function clearWorkspaceQueryParams() {
  const url = new URL(window.location.href);
  let changed = false;
  for (const key of ['board', 'item', 'discussion', 'view']) {
    if (url.searchParams.has(key)) {
      url.searchParams.delete(key);
      changed = true;
    }
  }
  if (changed) {
    window.history.replaceState({}, '', url.pathname + url.search);
  }
}

export default function App() {
  const { preference: theme, setPreference: setTheme } = useTheme();
  const { pushToast } = useToast();
  const searchInputRef = useRef<HTMLInputElement>(null);
  const pendingDeepLinkRef = useRef<DeepLinkTarget | null>(
    readDeepLinkFromUrl()
  );
  const lastNotifRefreshRef = useRef<number>(0);
  const moveSeqRef = useRef<number>(0);
  const myWorkSummarySeqRef = useRef<number>(0);
  const [createBoardOpenSignal, setCreateBoardOpenSignal] = useState(0);

  const [inviteToken, setInviteToken] = useState<string | null>(() =>
    readInviteTokenFromUrl()
  );
  const [resetToken, setResetToken] = useState<string | null>(() => {
    const tok = readResetTokenFromUrl();
    if (tok) clearResetQueryParam();
    return tok;
  });
  const [acceptingInvite, setAcceptingInvite] = useState(false);
  const [auth, setAuth] = useState<AuthResponse | null>(null);
  const authRef = useRef<AuthResponse | null>(null);
  authRef.current = auth;

  const [loadingAuth, setLoadingAuth] = useState(true);
  const [bootError, setBootError] = useState<string | null>(null);
  const [workspaceLoadFailed, setWorkspaceLoadFailed] = useState(false);
  const [urlSyncReady, setUrlSyncReady] = useState(false);

  const [orgs, setOrgs] = useState<OrganizationMembership[]>([]);
  const [orgMembers, setOrgMembers] = useState<OrgMember[]>([]);
  const [teams, setTeams] = useState<TeamWithMembers[]>([]);
  const [boardCategories, setBoardCategories] = useState<BoardCategory[]>([]);
  const [orgItemTypes, setOrgItemTypes] = useState<OrganizationItemType[]>([]);
  const [notifications, setNotifications] = useState<NotificationRecord[]>([]);
  const [unreadNotifications, setUnreadNotifications] = useState(0);

  const [boards, setBoards] = useState<Board[]>([]);
  const [activeBoardId, setActiveBoardId] = useState<string | null>(null);
  const activeBoardIdRef = useRef<string | null>(null);
  activeBoardIdRef.current = activeBoardId;
  const [boardState, setBoardState] = useState<BoardStateResponse | null>(null);
  const [sprints, setSprints] = useState<Sprint[]>([]);
  const [selectedSprintId, setSelectedSprintId] = useState<string>('');
  const [burndown, setBurndown] = useState<BurndownResponse | null>(null);
  const [showBurndown, setShowBurndown] = useState(false);
  const [boardView, setBoardView] = useState<BoardViewMode>(() => {
    const initial = pendingDeepLinkRef.current?.view;
    return initial === 'table' || initial === 'calendar' ? initial : 'kanban';
  });
  const [myWorkOpen, setMyWorkOpen] = useState<boolean>(
    () => pendingDeepLinkRef.current?.view === 'my-work'
  );
  const [myWorkSummary, setMyWorkSummary] = useState<MyWorkSummary | null>(
    null
  );
  const [myWorkRefreshTrigger, setMyWorkRefreshTrigger] = useState(0);
  const [globalSearchOpen, setGlobalSearchOpen] = useState(false);
  const [filters, setFilters] = useState<BoardFilters>(EMPTY_FILTERS);
  const [error, setError] = useState<string | null>(null);

  const [summaryItem, setSummaryItem] = useState<Item | null>(null);
  const [summaryFocusDiscussion, setSummaryFocusDiscussion] = useState(false);
  const [itemModalOpen, setItemModalOpen] = useState(false);
  const [modalColumnId, setModalColumnId] = useState<string | undefined>(
    undefined
  );
  const [modalInitialDueDate, setModalInitialDueDate] = useState<
    string | undefined
  >(undefined);
  const [modalInitialTab, setModalInitialTab] = useState<
    ItemModalTab | undefined
  >(undefined);
  const [editingItem, setEditingItem] = useState<Item | null>(null);
  const [inboxOpen, setInboxOpen] = useState(false);
  const [inboxTab, setInboxTab] = useState<InboxTab>('notifications');
  const [sprintManagerOpen, setSprintManagerOpen] = useState(false);
  const [discussionOpen, setDiscussionOpen] = useState(false);
  const [focusDiscussionMessageId, setFocusDiscussionMessageId] = useState<
    string | null
  >(null);
  const [boardSettingsOpen, setBoardSettingsOpen] = useState(false);
  const [releaseNotesOpen, setReleaseNotesOpen] = useState(false);
  const [workspaceSettingsOpen, setWorkspaceSettingsOpen] = useState(false);
  const [workspaceSettingsTab, setWorkspaceSettingsTab] =
    useState<WorkspaceTab>('members');
  const [accountSecurityOpen, setAccountSecurityOpen] = useState(false);
  const [guideOpen, setGuideOpen] = useState(false);
  const [togglingGamification, setTogglingGamification] = useState(false);
  const [resettingDemo, setResettingDemo] = useState(false);
  const [switchingDemoUser, setSwitchingDemoUser] = useState(false);

  const isDemoMode =
    Boolean(auth?.demo_mode) || auth?.user.email === DEMO_USER_EMAIL;

  const refreshNotifications = useCallback(async () => {
    try {
      const notifRes = await api.listNotifications(false);
      setNotifications(notifRes.notifications);
      setUnreadNotifications(notifRes.unread_count);
      lastNotifRefreshRef.current = Date.now();
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) {
        return;
      }
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to refresh notifications'
      );
    }
  }, []);

  const refreshMyWorkSummary = useCallback(async () => {
    const seq = ++myWorkSummarySeqRef.current;
    try {
      const res = await api.getMyWork({ include_done: false, due_days: 14 });
      if (myWorkSummarySeqRef.current === seq) {
        setMyWorkSummary(res.summary);
      }
    } catch {
      // Non-blocking badge refresh
    }
  }, []);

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
    lastNotifRefreshRef.current = Date.now();
    void refreshMyWorkSummary();
  }, [refreshMyWorkSummary]);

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
    ): Promise<BoardStateResponse> => {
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
      return state;
    },
    [loadBurndownForSprint]
  );

  const refreshActiveBoard = useCallback(async () => {
    if (!activeBoardId) {
      const [boardList] = await Promise.all([
        api.listBoards(),
        loadOrgContext(),
      ]);
      setBoards(boardList);
      return;
    }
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
    setMyWorkRefreshTrigger((n) => n + 1);
  }, [
    activeBoardId,
    filters.includeArchived,
    selectedSprintId,
    loadBurndownForSprint,
    loadOrgContext,
  ]);

  const openCardSummary = useCallback((item: Item, focusDiscussion = false) => {
    setSummaryItem(item);
    setSummaryFocusDiscussion(focusDiscussion);
    setItemModalOpen(false);
    setEditingItem(null);
  }, []);

  const openInbox = useCallback((tab: InboxTab = 'notifications') => {
    setInboxTab(tab);
    setInboxOpen(true);
  }, []);

  const resolvedSummaryItem = useMemo(() => {
    if (!summaryItem) return null;
    return boardState?.items.find((i) => i.id === summaryItem.id) ?? summaryItem;
  }, [summaryItem, boardState?.items]);

  const openItemWithArchivedFallback = useCallback(
    async (
      targetBoardId: string,
      targetItemId: string,
      currentState: BoardStateResponse | null,
      initialTab?: ItemModalTab
    ): Promise<boolean> => {
      let found = currentState?.items.find((i) => i.id === targetItemId);
      if (!found) {
        try {
          const withArchived = await api.getBoardState(targetBoardId, true);
          found = withArchived.items.find((i) => i.id === targetItemId);
          if (found) {
            setBoardState(withArchived);
            if (found.archived_at) {
              setFilters((prev) => ({ ...prev, includeArchived: true }));
            }
          }
        } catch {
          // Handled by false return below
        }
      }
      if (found) {
        openCardSummary(found, initialTab === 'discussion');
        return true;
      }
      return false;
    },
    [openCardSummary]
  );

  const loadWorkspace = useCallback(
    async (
      preferredBoardId?: string,
      sessionOverride?: { userId: string; role: string }
    ): Promise<{
      boards: Board[];
      activeBoardId: string | null;
      boardState: BoardStateResponse | null;
    }> => {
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
      lastNotifRefreshRef.current = Date.now();
      setWorkspaceLoadFailed(false);
      void refreshMyWorkSummary();

      const selected =
        (preferredBoardId && list.find((b) => b.id === preferredBoardId)?.id) ||
        list[0]?.id ||
        null;
      setActiveBoardId(selected);

      // Automatically enable calm "My Focus" filtering for non-admin team members
      // so artists/engineers land straight on their own & team's cards (toggleable in 1 click).
      const activeUserId = sessionOverride?.userId ?? authRef.current?.user.id;
      const activeRole = sessionOverride?.role ?? authRef.current?.role;
      const belongsToTeam =
        Boolean(activeUserId) &&
        teamList.some((t) =>
          t.members.some((m) => m.user_id === activeUserId)
        );
      const autoFocus = activeRole === 'member' && belongsToTeam;
      setFilters({ ...EMPTY_FILTERS, myFocus: autoFocus });

      let loadedState: BoardStateResponse | null = null;
      if (selected) {
        loadedState = await loadBoardData(selected, '', false);
      } else {
        setBoardState(null);
        setSprints([]);
        setBurndown(null);
      }
      return { boards: list, activeBoardId: selected, boardState: loadedState };
    },
    [loadBoardData, refreshMyWorkSummary]
  );

  const consumePendingDeepLink = useCallback(
    async (
      loadedBoardId: string | null,
      loadedState: BoardStateResponse | null
    ) => {
      const deepLink = pendingDeepLinkRef.current;
      pendingDeepLinkRef.current = null;
      if (!deepLink || !loadedBoardId) {
        setUrlSyncReady(true);
        return;
      }

      if (deepLink.boardId && deepLink.boardId !== loadedBoardId) {
        pushToast({
          title: 'Linked board unavailable',
          description:
            'You may not have access to that board in this workspace.',
          tone: 'info',
        });
        setUrlSyncReady(true);
        return;
      }

      if (deepLink.itemId) {
        const opened = await openItemWithArchivedFallback(
          loadedBoardId,
          deepLink.itemId,
          loadedState
        );
        if (!opened) {
          pushToast({
            title: 'Linked card not found',
            description: 'The card may have been deleted or moved.',
            tone: 'info',
          });
        }
      } else if (deepLink.discussion) {
        const msgId =
          deepLink.discussion !== '1' && deepLink.discussion !== 'true'
            ? deepLink.discussion
            : null;
        setFocusDiscussionMessageId(msgId);
        setDiscussionOpen(true);
      }
      setUrlSyncReady(true);
    },
    [openItemWithArchivedFallback, pushToast]
  );

  const bootstrapSession = useCallback(async () => {
    setLoadingAuth(true);
    setBootError(null);
    setWorkspaceLoadFailed(false);
    try {
      const session = await api.me();
      setAuth(session);
      const preferredBoard =
        pendingDeepLinkRef.current?.boardId ?? session.default_board_id;
      try {
        const loaded = await loadWorkspace(preferredBoard, {
          userId: session.user.id,
          role: session.role,
        });
        await consumePendingDeepLink(loaded.activeBoardId, loaded.boardState);
      } catch (loadErr) {
        if (loadErr instanceof ApiError && loadErr.status === 401) {
          setAuth(null);
        } else {
          setWorkspaceLoadFailed(true);
          setError(
            loadErr instanceof ApiError
              ? loadErr.message
              : 'Unable to load workspace data. Please retry.'
          );
        }
      }
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) {
        setAuth(null);
      } else {
        setAuth(null);
        setBootError(
          err instanceof ApiError
            ? err.message
            : 'Unable to reach server. Please check your connection and retry.'
        );
      }
    } finally {
      setLoadingAuth(false);
    }
  }, [loadWorkspace, consumePendingDeepLink]);

  // Mount-only bootstrap: never re-fires when auth state updates.
  const bootedRef = useRef(false);
  useEffect(() => {
    if (bootedRef.current) return;
    bootedRef.current = true;
    void bootstrapSession();
  }, [bootstrapSession]);

  // Keep URL query parameters synchronized with active board, card, and discussion state.
  useEffect(() => {
    if (!auth || !urlSyncReady) return;
    const url = new URL(window.location.href);
    const params = new URLSearchParams();
    if (inviteToken) {
      params.set('invite', inviteToken);
    }
    if (myWorkOpen) {
      params.set('view', 'my-work');
    } else {
      if (activeBoardId) {
        params.set('board', activeBoardId);
      }
      if (boardView !== 'kanban') {
        params.set('view', boardView);
      }
      if (resolvedSummaryItem) {
        params.set('item', resolvedSummaryItem.id);
      } else if (itemModalOpen && editingItem) {
        params.set('item', editingItem.id);
      } else if (discussionOpen) {
        params.set('discussion', focusDiscussionMessageId ?? '1');
      }
    }
    const nextSearch = params.toString() ? `?${params.toString()}` : '';
    const nextUrl = `${url.pathname}${nextSearch}`;
    const currentUrl = `${window.location.pathname}${window.location.search}`;
    if (nextUrl !== currentUrl) {
      window.history.replaceState({}, '', nextUrl);
    }
  }, [
    auth,
    urlSyncReady,
    inviteToken,
    myWorkOpen,
    activeBoardId,
    boardView,
    resolvedSummaryItem,
    itemModalOpen,
    editingItem,
    discussionOpen,
    focusDiscussionMessageId,
  ]);

  // Refresh notifications gently on window focus / tab visibility (throttled >= 30s).
  useEffect(() => {
    if (!auth) return;
    const maybeRefresh = () => {
      if (document.visibilityState === 'hidden') return;
      if (Date.now() - lastNotifRefreshRef.current < NOTIF_FOCUS_THROTTLE_MS) {
        return;
      }
      void refreshNotifications();
    };
    window.addEventListener('focus', maybeRefresh);
    document.addEventListener('visibilitychange', maybeRefresh);
    return () => {
      window.removeEventListener('focus', maybeRefresh);
      document.removeEventListener('visibilitychange', maybeRefresh);
    };
  }, [auth, refreshNotifications]);

  // Global Cmd/Ctrl+K shortcut for Global Search (respects active overlays)
  useEffect(() => {
    if (!auth) return;
    const onCmdK = (e: KeyboardEvent) => {
      if (
        (e.metaKey || e.ctrlKey) &&
        !e.altKey &&
        e.key.toLowerCase() === 'k'
      ) {
        if (hasOpenOverlay()) return;
        e.preventDefault();
        setGlobalSearchOpen(true);
      }
    };
    window.addEventListener('keydown', onCmdK);
    return () => window.removeEventListener('keydown', onCmdK);
  }, [auth]);

  // Keyboard shortcuts: 'N' for New Card, '/' to focus Board Filter search
  useEffect(() => {
    if (!auth || !boardState || myWorkOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.metaKey ||
        e.ctrlKey ||
        e.altKey ||
        hasOpenOverlay() ||
        globalSearchOpen ||
        Boolean(summaryItem) ||
        itemModalOpen ||
        inboxOpen ||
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
        setModalInitialDueDate(undefined);
        setModalInitialTab(undefined);
        setModalColumnId(boardState.columns[0]?.id);
        setItemModalOpen(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    auth,
    boardState,
    myWorkOpen,
    globalSearchOpen,
    summaryItem,
    itemModalOpen,
    inboxOpen,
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

  const memberColorById = useMemo(
    () => new Map(orgMembers.map((m) => [m.user_id, m.color ?? null])),
    [orgMembers]
  );

  const teamNameById = useMemo(
    () => new Map(teams.map((t) => [t.id, t.name])),
    [teams]
  );

  const teamColorById = useMemo(
    () => new Map(teams.map((t) => [t.id, t.color])),
    [teams]
  );

  const [boardTemplates, setBoardTemplates] = useState<CardTemplate[]>([]);
  const templatesSeqRef = useRef(0);

  const refreshBoardTemplates = useCallback(async (boardId: string | null) => {
    const seq = ++templatesSeqRef.current;
    if (!boardId) {
      setBoardTemplates([]);
      return;
    }
    try {
      const list = await api.listCardTemplates(boardId);
      if (templatesSeqRef.current === seq) {
        setBoardTemplates(list);
      }
    } catch {
      if (templatesSeqRef.current === seq) {
        setBoardTemplates([]);
      }
    }
  }, []);

  useEffect(() => {
    void refreshBoardTemplates(activeBoardId);
  }, [activeBoardId, refreshBoardTemplates]);

  async function handleInstantiateTemplate(template: CardTemplate) {
    try {
      const res = await api.instantiateCardTemplate(template.id, {
        sprint_id: selectedSprintId || undefined,
      });
      pushToast({
        title:
          res.subtasks_created > 0
            ? `Created "${res.item.title}" (+${res.subtasks_created} subtasks)`
            : `Created "${res.item.title}"`,
        tone: 'success',
      });
      await refreshActiveBoard();
    } catch (err) {
      pushToast({
        title:
          err instanceof ApiError
            ? err.message
            : 'Failed to create card from template',
        tone: 'error',
      });
    }
  }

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

  async function handleAuthenticated(
    session: AuthResponse,
    inviteError?: string | null
  ) {
    setAuth(session);
    setBootError(null);
    setError(inviteError ?? null);
    if (inviteError) {
      pushToast({
        title: 'Invite could not be accepted',
        description: inviteError,
        tone: 'error',
      });
    }
    const preferredBoard =
      pendingDeepLinkRef.current?.boardId ?? session.default_board_id;
    try {
      const loaded = await loadWorkspace(preferredBoard, {
        userId: session.user.id,
        role: session.role,
      });
      await consumePendingDeepLink(loaded.activeBoardId, loaded.boardState);
    } catch (err) {
      setWorkspaceLoadFailed(true);
      setError(
        err instanceof ApiError
          ? err.message
          : 'Unable to load workspace data. Please retry.'
      );
    }
  }

  async function handleAcceptPendingInvite() {
    if (!inviteToken) return;
    setAcceptingInvite(true);
    setError(null);
    try {
      const updatedSession = await api.acceptInvite({ token: inviteToken });
      clearInviteQueryParam();
      setInviteToken(null);
      setAuth(updatedSession);
      await loadWorkspace(updatedSession.default_board_id, {
        userId: updatedSession.user.id,
        role: updatedSession.role,
      });
      pushToast({
        title: 'Joined workspace',
        description: `Switched to ${updatedSession.organization.name}.`,
        tone: 'success',
      });
    } catch (err) {
      const msg =
        err instanceof ApiError
          ? err.message
          : 'Could not accept organization invite';
      setError(msg);
      pushToast({
        title: 'Could not accept invite',
        description: msg,
        tone: 'error',
      });
      clearInviteQueryParam();
      setInviteToken(null);
    } finally {
      setAcceptingInvite(false);
    }
  }

  function handleDismissPendingInvite() {
    clearInviteQueryParam();
    setInviteToken(null);
  }

  async function handleRetryWorkspaceLoad() {
    if (!auth) return;
    setError(null);
    try {
      const loaded = await loadWorkspace(
        activeBoardId ??
          pendingDeepLinkRef.current?.boardId ??
          auth.default_board_id,
        {
          userId: auth.user.id,
          role: auth.role,
        }
      );
      await consumePendingDeepLink(loaded.activeBoardId, loaded.boardState);
    } catch (err) {
      setWorkspaceLoadFailed(true);
      setError(
        err instanceof ApiError
          ? err.message
          : 'Unable to load workspace data. Please retry.'
      );
    }
  }

  async function handleLogout(options?: { keepResetToken?: boolean }) {
    try {
      await api.logout();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to sign out');
      return;
    }
    if (!options?.keepResetToken) {
      setResetToken(null);
      clearResetQueryParam();
    }
    setAuth(null);
    setError(null);
    setWorkspaceLoadFailed(false);
    setUrlSyncReady(false);
    clearWorkspaceQueryParams();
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
    setBoardView('kanban');
    setMyWorkOpen(false);
    setMyWorkSummary(null);
    setGlobalSearchOpen(false);
    setSummaryItem(null);
    setSummaryFocusDiscussion(false);
    setItemModalOpen(false);
    setModalInitialDueDate(undefined);
    setModalInitialTab(undefined);
    setEditingItem(null);
    setInboxOpen(false);
    setSprintManagerOpen(false);
    setDiscussionOpen(false);
    setFocusDiscussionMessageId(null);
    setBoardSettingsOpen(false);
    setReleaseNotesOpen(false);
    setWorkspaceSettingsOpen(false);
    setGuideOpen(false);
  }

  async function handleSwitchOrg(orgId: string) {
    moveSeqRef.current += 1;
    myWorkSummarySeqRef.current += 1;
    setGlobalSearchOpen(false);
    setMyWorkSummary(null);
    setSummaryItem(null);
    setSummaryFocusDiscussion(false);
    setItemModalOpen(false);
    setEditingItem(null);
    setInboxOpen(false);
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
    moveSeqRef.current += 1;
    myWorkSummarySeqRef.current += 1;
    setSwitchingDemoUser(true);
    setError(null);
    setGlobalSearchOpen(false);
    setMyWorkSummary(null);
    setSummaryItem(null);
    setSummaryFocusDiscussion(false);
    setItemModalOpen(false);
    setModalInitialTab(undefined);
    setEditingItem(null);
    setBoardSettingsOpen(false);
    setWorkspaceSettingsOpen(false);
    setInboxOpen(false);
    setDiscussionOpen(false);
    setFocusDiscussionMessageId(null);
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
      setMyWorkRefreshTrigger((n) => n + 1);
      pushToast({
        title: 'Demo workspace reset',
        tone: 'success',
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to reset demo workspace'
      );
    } finally {
      setResettingDemo(false);
    }
  }

  async function handleSelectBoard(
    boardId: string
  ): Promise<BoardStateResponse | null> {
    moveSeqRef.current += 1;
    setError(null);
    setMyWorkOpen(false);
    setSummaryItem(null);
    setSummaryFocusDiscussion(false);
    setItemModalOpen(false);
    setEditingItem(null);
    setShowBurndown(false);
    setFocusDiscussionMessageId(null);
    const keepFocus = auth?.role === 'member' && userTeamIds.size > 0;
    try {
      const state = await loadBoardData(boardId, '', false);
      setActiveBoardId(boardId);
      setFilters({ ...EMPTY_FILTERS, myFocus: keepFocus });
      return state;
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to load board');
      return null;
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
    try {
      await loadBurndownForSprint(chartTarget);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to load sprint burndown'
      );
    }
  }

  async function handleCreateBoard(payload: CreateBoardInput) {
    const created = await api.createBoard(payload);
    setMyWorkOpen(false);
    await loadWorkspace(created.id);
    pushToast({
      title: `Created board "${created.name}"`,
      tone: 'success',
    });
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

  async function handleResetAllFilters() {
    const hadArchived = filters.includeArchived;
    setFilters(EMPTY_FILTERS);
    if (selectedSprintId) {
      setSelectedSprintId('');
      const chartTarget =
        sprints.find((s) => s.status === 'active')?.id ||
        sprints[0]?.id ||
        null;
      void loadBurndownForSprint(chartTarget);
    }
    if (hadArchived && activeBoardId) {
      try {
        const state = await api.getBoardState(activeBoardId, false);
        setBoardState(state);
      } catch (err) {
        setError(
          err instanceof ApiError ? err.message : 'Failed to reload board'
        );
      }
    }
  }

  async function handleMoveItem(
    itemId: string,
    targetColumnId: string,
    targetPosition: number
  ) {
    if (!boardState || !activeBoardId) return;
    const seq = ++moveSeqRef.current;
    const targetBoardId = activeBoardId;
    const includeArchived = filters.includeArchived;
    const previous = boardState;
    setBoardState(
      applyOptimisticMove(boardState, itemId, targetColumnId, targetPosition)
    );
    try {
      await api.moveItem(itemId, {
        target_column_id: targetColumnId,
        target_position: targetPosition,
      });
      const chartSprintId =
        selectedSprintId ||
        sprints.find((s) => s.status === 'active')?.id ||
        sprints[0]?.id ||
        null;
      const [freshState] = await Promise.all([
        api.getBoardState(targetBoardId, includeArchived),
        chartSprintId ? loadBurndownForSprint(chartSprintId) : Promise.resolve(),
        refreshNotifications(),
        refreshMyWorkSummary(),
      ]);
      if (
        moveSeqRef.current === seq &&
        activeBoardIdRef.current === targetBoardId
      ) {
        setBoardState(freshState);
      }
    } catch (err) {
      if (
        moveSeqRef.current === seq &&
        activeBoardIdRef.current === targetBoardId
      ) {
        setBoardState(previous);
      }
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
        color: values.color,
        custom_fields: values.custom_fields,
      });
      if (values.column_id && values.column_id !== editingItem.column_id) {
        const targetCount = (boardState?.items ?? []).filter(
          (i) => i.column_id === values.column_id && i.id !== editingItem.id
        ).length;
        await api.moveItem(editingItem.id, {
          target_column_id: values.column_id,
          target_position: targetCount,
        });
      }
      pushToast({ title: 'Card updated', tone: 'success' });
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
        color: values.color,
        custom_fields: values.custom_fields,
      });
      pushToast({ title: 'Card created', tone: 'success' });
    }
    await refreshActiveBoard();
  }

  async function handleArchiveToggle(item: Item) {
    try {
      const updated = item.archived_at
        ? await api.restoreItem(item.id)
        : await api.archiveItem(item.id);
      setSummaryItem((prev) => (prev?.id === updated.id ? updated : prev));
      pushToast({
        title: item.archived_at ? 'Card restored' : 'Card archived',
        tone: item.archived_at ? 'success' : 'info',
      });
      await refreshActiveBoard();
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to update archive state'
      );
      throw err;
    }
  }

  async function handleDeleteItem(item: Item) {
    try {
      await api.deleteItem(item.id);
      setSummaryItem((prev) => (prev?.id === item.id ? null : prev));
      setEditingItem((prev) => (prev?.id === item.id ? null : prev));
      setItemModalOpen(false);
      await refreshActiveBoard();
      pushToast({ title: 'Card deleted', tone: 'info' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to delete card');
      throw err;
    }
  }

  async function handleMarkNotificationRead(id: string) {
    try {
      await api.markNotificationRead(id);
      await refreshNotifications();
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to mark notification read'
      );
    }
  }

  async function handleMarkAllNotificationsRead() {
    try {
      await api.markAllNotificationsRead();
      await refreshNotifications();
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to mark notifications read'
      );
    }
  }

  async function handleNavigateNotification(notification: NotificationRecord) {
    if (notification.event_type === 'team.task_unassigned') {
      openInbox('team_triage');
      return;
    }
    if (notification.event_type === 'team.leader_assigned') {
      setWorkspaceSettingsTab('teams');
      setWorkspaceSettingsOpen(true);
      return;
    }

    const targetBoardId =
      typeof notification.payload.board_id === 'string'
        ? notification.payload.board_id
        : activeBoardId;

    setMyWorkOpen(false);
    let resolvedState = boardState;
    if (targetBoardId && targetBoardId !== activeBoardId) {
      resolvedState = await handleSelectBoard(targetBoardId);
      if (!resolvedState) {
        pushToast({
          title: 'Board unavailable',
          description:
            'You may no longer have access to the board referenced by this notification.',
          tone: 'error',
        });
        return;
      }
    }

    const payloadMsgId =
      typeof notification.payload.board_message_id === 'string'
        ? notification.payload.board_message_id
        : null;

    if (
      notification.event_type === 'board.message_posted' ||
      (notification.event_type === 'item.mentioned' &&
        !notification.item_id &&
        payloadMsgId)
    ) {
      setFocusDiscussionMessageId(payloadMsgId);
      setDiscussionOpen(true);
      return;
    }

    if (notification.item_id && targetBoardId) {
      const wantsDiscussion =
        notification.event_type === 'item.comment_added' ||
        notification.event_type === 'item.mentioned';
      const opened = await openItemWithArchivedFallback(
        targetBoardId,
        notification.item_id,
        resolvedState,
        wantsDiscussion ? 'discussion' : 'details'
      );
      if (!opened) {
        pushToast({
          title: 'Card unavailable',
          description: 'This card may have been deleted or moved.',
          tone: 'info',
        });
      }
    }
  }

  async function navigateToBoardItem(
    targetBoardId: string,
    targetItemId: string,
    initialTab?: ItemModalTab
  ) {
    setMyWorkOpen(false);
    let resolvedState = boardState;
    if (targetBoardId !== activeBoardId) {
      resolvedState = await handleSelectBoard(targetBoardId);
      if (!resolvedState) {
        pushToast({
          title: 'Board unavailable',
          description: 'You may no longer have access to that board.',
          tone: 'error',
        });
        return;
      }
    }
    const opened = await openItemWithArchivedFallback(
      targetBoardId,
      targetItemId,
      resolvedState,
      initialTab
    );
    if (!opened) {
      pushToast({
        title: 'Card unavailable',
        description: 'This card may have been deleted or moved.',
        tone: 'info',
      });
    }
  }

  async function navigateToBoardMessage(
    targetBoardId: string,
    messageId: string
  ) {
    setMyWorkOpen(false);
    if (targetBoardId !== activeBoardId) {
      const resolvedState = await handleSelectBoard(targetBoardId);
      if (!resolvedState) {
        pushToast({
          title: 'Board unavailable',
          description: 'You may no longer have access to that board.',
          tone: 'error',
        });
        return;
      }
    }
    setFocusDiscussionMessageId(messageId);
    setDiscussionOpen(true);
  }

  function handleSelectSearchItem(hit: SearchItemHit) {
    void navigateToBoardItem(hit.board_id, hit.id, 'details');
  }

  function handleSelectSearchComment(hit: SearchCommentHit) {
    void navigateToBoardItem(hit.board_id, hit.item_id, 'discussion');
  }

  function handleSelectSearchMessage(hit: SearchMessageHit) {
    void navigateToBoardMessage(hit.board_id, hit.id);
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
        resetToken={resetToken}
        bootError={bootError}
        onRetryBoot={() => void bootstrapSession()}
        onAuthenticated={handleAuthenticated}
        onClearInvite={() => {
          clearInviteQueryParam();
          setInviteToken(null);
        }}
        onClearReset={() => {
          clearResetQueryParam();
          setResetToken(null);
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
        activeBoard={
          boards.find((b) => b.id === activeBoardId) ?? boardState?.board ?? null
        }
        myWorkOpen={myWorkOpen}
        myWorkOpenCount={myWorkSummary?.assigned_open ?? 0}
        myWorkOverdueCount={myWorkSummary?.overdue_count ?? 0}
        inboxOpen={inboxOpen}
        untriagedCount={boardState?.untriaged_feedback_count ?? 0}
        teamTriageCount={totalTeamTriageCount}
        unreadNotifications={unreadNotifications}
        onSelectBoard={(boardId) => void handleSelectBoard(boardId)}
        onToggleMyWork={() => setMyWorkOpen((prev) => !prev)}
        onOpenSearch={() => setGlobalSearchOpen(true)}
        onCreateBoard={handleCreateBoard}
        onSwitchOrg={handleSwitchOrg}
        onOpenNewItem={() => {
          setMyWorkOpen(false);
          setSummaryItem(null);
          setEditingItem(null);
          setModalInitialDueDate(undefined);
          setModalInitialTab(undefined);
          setModalColumnId(boardState?.columns[0]?.id);
          setItemModalOpen(true);
        }}
        onOpenInbox={(tab) => openInbox(tab)}
        onOpenGuide={() => setGuideOpen(true)}
        onOpenWorkspaceSettings={(tab = 'members') => {
          setWorkspaceSettingsTab(tab);
          setWorkspaceSettingsOpen(true);
        }}
        onOpenAccountSecurity={() => setAccountSecurityOpen(true)}
        theme={theme}
        onChangeTheme={setTheme}
        onLogout={() => handleLogout()}
        createBoardOpenSignal={createBoardOpenSignal}
      />

      {resetToken && (
        <div className="mx-auto max-w-[1600px] px-4 sm:px-6 pt-4">
          <div
            role="status"
            className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-amber-300 dark:border-amber-700/70 bg-amber-50 dark:bg-amber-950/40 px-3.5 py-2.5 text-xs text-amber-900 dark:text-amber-200"
          >
            <span className="min-w-0 flex-1">
              You opened a password reset link while signed in as{' '}
              <strong>{auth.user.email}</strong>. Sign out to set a new password
              with this link, or dismiss to continue working.
            </span>
            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onClick={() => void handleLogout({ keepResetToken: true })}
                className="rounded-md bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-2.5 py-1 text-xs font-semibold text-slate-950"
              >
                Sign out &amp; reset password
              </button>
              <button
                type="button"
                onClick={() => setResetToken(null)}
                className="rounded-md border border-amber-400/70 bg-white/80 dark:bg-[#1E242B] px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-amber-100/60 dark:hover:bg-amber-900/30"
              >
                Dismiss
              </button>
            </div>
          </div>
        </div>
      )}

      {error && (
        <div className="mx-auto max-w-[1600px] px-4 sm:px-6 pt-4">
          <div
            role="alert"
            className="flex items-center justify-between gap-3 rounded-lg border border-red-300 dark:border-red-700/70 bg-red-50 dark:bg-red-950/40 px-3.5 py-2 text-xs text-red-700 dark:text-red-300"
          >
            <span className="min-w-0 flex-1">{error}</span>
            <div className="flex items-center gap-2 shrink-0">
              {workspaceLoadFailed && (
                <button
                  type="button"
                  onClick={() => void handleRetryWorkspaceLoad()}
                  className="inline-flex items-center gap-1 rounded-md border border-red-400/70 dark:border-red-600/70 bg-white/80 dark:bg-red-950/60 px-2 py-0.5 font-semibold hover:bg-red-100 dark:hover:bg-red-900/50"
                >
                  <RefreshCw className="h-3 w-3" />
                  Retry
                </button>
              )}
              <button
                type="button"
                onClick={() => setError(null)}
                aria-label="Dismiss error"
                className="rounded p-0.5 text-red-500 hover:bg-red-100 dark:hover:bg-red-900/50"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        </div>
      )}

      {myWorkOpen ? (
        <MyWorkView
          organizationId={auth.organization.id}
          userId={auth.user.id}
          orgItemTypes={orgItemTypes}
          hasActiveBoard={Boolean(boardState)}
          refreshTrigger={myWorkRefreshTrigger}
          onBackToBoard={() => setMyWorkOpen(false)}
          onOpenItem={(targetBoardId, targetItemId) =>
            void navigateToBoardItem(targetBoardId, targetItemId, 'details')
          }
          onOpenTeamTriage={() => openInbox('team_triage')}
          onSummaryLoaded={setMyWorkSummary}
        />
      ) : boardState && filteredBoardState ? (
        <>
          <BoardHeader
            boardState={boardState}
            categories={boardCategories}
            sprints={sprints}
            teams={teams}
            selectedSprintId={selectedSprintId}
            activeView={boardView}
            burndown={burndown}
            showBurndown={showBurndown}
            toggling={togglingGamification}
            onChangeView={setBoardView}
            onSelectSprint={(id) => void handleSelectSprint(id)}
            onToggleBurndown={() => setShowBurndown((prev) => !prev)}
            onOpenSprintManager={() => setSprintManagerOpen(true)}
            onOpenDiscussion={() => {
              setFocusDiscussionMessageId(null);
              setDiscussionOpen(true);
            }}
            onOpenReleaseNotes={() => setReleaseNotesOpen(true)}
            onOpenSettings={() => setBoardSettingsOpen(true)}
            onToggleGamification={handleToggleGamification}
            templates={boardTemplates}
            onInstantiateTemplate={handleInstantiateTemplate}
          />
          <BoardFilterBar
            filters={filters}
            selectedSprintId={selectedSprintId}
            itemTypes={boardState.item_types ?? orgItemTypes}
            teams={teams}
            userTeamNames={userTeamNames}
            members={orgMembers}
            buildVersions={buildVersions}
            searchInputRef={searchInputRef}
            onChange={(next) => void handleFiltersChange(next)}
            onClearAll={() => void handleResetAllFilters()}
          />
          {boardView === 'kanban' && (
            <BoardView
              boardState={filteredBoardState}
              allBoardItems={boardState.items}
              memberNameById={memberNameById}
              memberColorById={memberColorById}
              teamNameById={teamNameById}
              teamColorById={teamColorById}
              onMoveItem={handleMoveItem}
              onAddCard={(columnId) => {
                setSummaryItem(null);
                setEditingItem(null);
                setModalInitialDueDate(undefined);
                setModalColumnId(columnId);
                setItemModalOpen(true);
              }}
              onEditCard={(item) => openCardSummary(item, false)}
              onResetFilters={() => void handleResetAllFilters()}
            />
          )}
          {boardView === 'table' && (
            <BoardTableView
              boardState={filteredBoardState}
              allBoardItems={boardState.items}
              sprints={sprints}
              memberNameById={memberNameById}
              memberColorById={memberColorById}
              teamNameById={teamNameById}
              teamColorById={teamColorById}
              onMoveItem={handleMoveItem}
              onAddCard={(columnId) => {
                setSummaryItem(null);
                setEditingItem(null);
                setModalInitialDueDate(undefined);
                setModalColumnId(columnId);
                setItemModalOpen(true);
              }}
              onEditCard={(item) => openCardSummary(item, false)}
              onResetFilters={() => void handleResetAllFilters()}
            />
          )}
          {boardView === 'calendar' && (
            <BoardCalendarView
              boardState={filteredBoardState}
              allBoardItems={boardState.items}
              memberNameById={memberNameById}
              memberColorById={memberColorById}
              onAddCardWithDate={(dueDateIso) => {
                setSummaryItem(null);
                setEditingItem(null);
                setModalInitialDueDate(dueDateIso);
                setModalColumnId(boardState.columns[0]?.id);
                setItemModalOpen(true);
              }}
              onEditCard={(item) => openCardSummary(item, false)}
              onResetFilters={() => void handleResetAllFilters()}
            />
          )}
        </>
      ) : (
        <div className="mx-auto max-w-md px-6 py-16 text-center space-y-4">
          <p className="text-sm text-slate-500 dark:text-slate-400">
            {workspaceLoadFailed
              ? 'Could not load boards. Use Retry above to try again.'
              : 'No boards yet. Create your first board to get started.'}
          </p>
          {!workspaceLoadFailed && (
            <button
              type="button"
              onClick={() => setCreateBoardOpenSignal((n) => n + 1)}
              className="inline-flex items-center gap-1.5 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-4 py-2 text-xs font-semibold text-slate-950 transition-colors"
            >
              <Plus className="h-4 w-4" />
              Create Board
            </button>
          )}
        </div>
      )}

      {/* Confirmation modal when an already-authenticated user visits /?invite=<token> */}
      <ModalShell
        open={Boolean(inviteToken)}
        onRequestClose={handleDismissPendingInvite}
        labelledBy="pending-invite-title"
        panelClassName="w-full max-w-md rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl outline-none"
      >
        <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-5 py-3.5">
          <h2
            id="pending-invite-title"
            className="text-sm font-semibold text-slate-900 dark:text-slate-100"
          >
            Accept workspace invitation?
          </h2>
          <ModalCloseButton onClick={handleDismissPendingInvite} />
        </div>
        <div className="p-5 space-y-4">
          <p className="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
            You are currently signed in as{' '}
            <span className="font-semibold text-slate-900 dark:text-slate-100">
              {auth.user.display_name}
            </span>{' '}
            ({auth.user.email}). Would you like to accept this workspace
            invitation and switch into the invited organization?
          </p>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              disabled={acceptingInvite}
              onClick={handleDismissPendingInvite}
              className="rounded-lg border border-slate-300 dark:border-slate-600 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-[#1E242B] disabled:opacity-50"
            >
              Dismiss
            </button>
            <button
              type="button"
              disabled={acceptingInvite}
              onClick={() => void handleAcceptPendingInvite()}
              className="rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3.5 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
            >
              {acceptingInvite ? 'Joining…' : 'Accept & join workspace'}
            </button>
          </div>
        </div>
      </ModalShell>

      <CardSummaryModal
        open={Boolean(resolvedSummaryItem)}
        inert={itemModalOpen}
        focusDiscussion={summaryFocusDiscussion}
        item={resolvedSummaryItem}
        board={boardState?.board ?? null}
        columns={boardState?.columns ?? []}
        boardItems={boardState?.items ?? []}
        itemTypes={boardState?.item_types ?? orgItemTypes}
        customFields={boardState?.custom_fields ?? []}
        sprints={sprints}
        members={orgMembers}
        teams={teams}
        currentUserId={auth.user.id}
        currentUserRole={auth.role}
        onClose={() => {
          setSummaryItem(null);
          setSummaryFocusDiscussion(false);
        }}
        onOpenEdit={(item) => {
          setEditingItem(item);
          setModalColumnId(item.column_id);
          setModalInitialDueDate(undefined);
          setModalInitialTab('details');
          setItemModalOpen(true);
        }}
        onSelectItem={(item) => {
          setSummaryItem(item);
          setSummaryFocusDiscussion(false);
        }}
        onArchiveToggle={handleArchiveToggle}
        onDeleteItem={handleDeleteItem}
        onMutated={refreshActiveBoard}
        onTemplatesChanged={() => void refreshBoardTemplates(activeBoardId)}
      />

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
        initialDueDate={modalInitialDueDate}
        initialTab={modalInitialTab}
        editingItem={editingItem}
        onClose={() => {
          setItemModalOpen(false);
          setEditingItem(null);
          setModalInitialDueDate(undefined);
          setModalInitialTab(undefined);
        }}
        onSelectItem={(item) => {
          setSummaryItem(item);
          setSummaryFocusDiscussion(false);
          setEditingItem(item);
          setModalColumnId(item.column_id);
          setModalInitialDueDate(undefined);
          setModalInitialTab('details');
          setItemModalOpen(true);
        }}
        onSubmit={handleSubmitItem}
        onArchiveToggle={handleArchiveToggle}
        onDeleteItem={handleDeleteItem}
        onMutated={refreshActiveBoard}
      />

      <GlobalSearchModal
        key={`${auth.organization.id}:${auth.user.id}`}
        open={globalSearchOpen}
        organizationId={auth.organization.id}
        userId={auth.user.id}
        activeBoardId={activeBoardId}
        activeBoardName={
          boards.find((b) => b.id === activeBoardId)?.name ??
          boardState?.board.name ??
          null
        }
        orgItemTypes={orgItemTypes}
        onClose={() => setGlobalSearchOpen(false)}
        onSelectItem={handleSelectSearchItem}
        onSelectComment={handleSelectSearchComment}
        onSelectMessage={handleSelectSearchMessage}
      />

      <InboxDrawer
        open={inboxOpen}
        initialTab={inboxTab}
        currentUserId={auth.user.id}
        notifications={notifications}
        unreadNotifications={unreadNotifications}
        onMarkNotificationRead={handleMarkNotificationRead}
        onMarkAllNotificationsRead={handleMarkAllNotificationsRead}
        onRefreshNotifications={refreshNotifications}
        onNavigateNotification={(n) => void handleNavigateNotification(n)}
        onOpenNotificationPreferences={() => {
          setWorkspaceSettingsTab('notifications');
          setWorkspaceSettingsOpen(true);
        }}
        teams={teams}
        orgMembers={orgMembers}
        boards={boards}
        teamTriageCount={totalTeamTriageCount}
        onOpenTeamTriageItem={(targetBoardId, targetItemId) =>
          navigateToBoardItem(targetBoardId, targetItemId, 'details')
        }
        activeBoard={boardState?.board ?? null}
        boardItems={boardState?.items ?? []}
        itemTypes={boardState?.item_types ?? orgItemTypes}
        untriagedFeedbackCount={boardState?.untriaged_feedback_count ?? 0}
        onOpenFeedbackItem={(item) => openCardSummary(item, false)}
        onClose={() => setInboxOpen(false)}
        onMutated={refreshActiveBoard}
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

      <AccountSecurityModal
        open={accountSecurityOpen}
        auth={auth}
        onClose={() => setAccountSecurityOpen(false)}
        onProfileUpdated={(updatedUser) => {
          setAuth((prev) => (prev ? { ...prev, user: updatedUser } : prev));
          setOrgMembers((prev) =>
            prev.map((m) =>
              m.user_id === updatedUser.id
                ? { ...m, display_name: updatedUser.display_name }
                : m
            )
          );
        }}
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
        onOpenTeamTriage={() => openInbox('team_triage')}
        onOpenFeedbackTriage={() => openInbox('feedback')}
        onOpenReleaseNotes={() => setReleaseNotesOpen(true)}
      />

      {activeBoardId && boardState && (
        <>
          <BoardDiscussionDrawer
            open={discussionOpen}
            board={boardState.board}
            boardItems={boardState.items}
            members={orgMembers}
            teams={teams}
            currentUserId={auth.user.id}
            currentUserRole={auth.role}
            focusMessageId={focusDiscussionMessageId}
            onClose={() => {
              setDiscussionOpen(false);
              setFocusDiscussionMessageId(null);
            }}
            onOpenItem={(item) => {
              setDiscussionOpen(false);
              setFocusDiscussionMessageId(null);
              openCardSummary(item, false);
            }}
            onOpenItemById={async (itemId) => {
              setDiscussionOpen(false);
              setFocusDiscussionMessageId(null);
              const opened = await openItemWithArchivedFallback(
                activeBoardId,
                itemId,
                boardState
              );
              if (!opened) {
                pushToast({
                  title: 'Promoted card unavailable',
                  description: 'The linked card may have been deleted.',
                  tone: 'info',
                });
              }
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
            boardItems={boardState.items}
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
            onSelfLockout={async () => {
              setBoardSettingsOpen(false);
              await loadWorkspace(undefined);
            }}
            onClose={() => setBoardSettingsOpen(false)}
            onTemplatesChanged={() => void refreshBoardTemplates(activeBoardId)}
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
