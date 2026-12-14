import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  ArrowUpRight,
  Bell,
  CheckCheck,
  Inbox,
  Link2,
  Plus,
  RefreshCw,
  Search,
  Settings,
  Trash2,
  UserCheck,
  Users,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  Board,
  FeedbackEntry,
  FeedbackStatus,
  Item,
  ItemType,
  NotificationEventType,
  NotificationRecord,
  OrganizationItemType,
  OrgMember,
  TeamTriageItem,
  TeamWithMembers,
} from '../types';
import { resolveItemTypeMeta } from '../utils/itemMeta';
import { ConfirmAction } from './ConfirmAction';
import { filterBoardMentionAudience } from './MentionTextarea';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { useToast } from './ToastProvider';

export type InboxTab = 'notifications' | 'team_triage' | 'feedback';

interface InboxDrawerProps {
  open: boolean;
  initialTab?: InboxTab;
  currentUserId: string;
  // Notifications
  notifications: NotificationRecord[];
  unreadNotifications: number;
  onMarkNotificationRead: (id: string) => Promise<void>;
  onMarkAllNotificationsRead: () => Promise<void>;
  onRefreshNotifications?: () => Promise<void>;
  onNavigateNotification: (notification: NotificationRecord) => void;
  onOpenNotificationPreferences: () => void;
  // Team Triage
  teams: TeamWithMembers[];
  orgMembers: OrgMember[];
  boards: Board[];
  teamTriageCount: number;
  onOpenTeamTriageItem: (boardId: string, itemId: string) => Promise<void>;
  // Feedback Triage
  activeBoard: Board | null;
  boardItems: Item[];
  itemTypes: OrganizationItemType[];
  untriagedFeedbackCount: number;
  onOpenFeedbackItem: (item: Item) => void;
  // Shared
  onClose: () => void;
  onMutated: () => Promise<void>;
}

const EVENT_LABEL: Record<NotificationEventType, string> = {
  'team.task_unassigned': 'Team Triage',
  'item.assigned': 'Assigned',
  'team.leader_assigned': 'Team Lead',
  'item.comment_added': 'Comment',
  'item.mentioned': 'Mention',
  'board.message_posted': 'Discussion',
};

function relativeTime(iso: string): string {
  const diffSec = Math.max(0, Math.floor((Date.now() - Date.parse(iso)) / 1000));
  if (diffSec < 60) return 'just now';
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
  return `${Math.floor(diffSec / 86400)}d ago`;
}

export function InboxDrawer({
  open,
  initialTab = 'notifications',
  currentUserId,
  notifications,
  unreadNotifications,
  onMarkNotificationRead,
  onMarkAllNotificationsRead,
  onRefreshNotifications,
  onNavigateNotification,
  onOpenNotificationPreferences,
  teams,
  orgMembers,
  boards,
  teamTriageCount,
  onOpenTeamTriageItem,
  activeBoard,
  boardItems,
  itemTypes,
  untriagedFeedbackCount,
  onOpenFeedbackItem,
  onClose,
  onMutated,
}: InboxDrawerProps) {
  const { pushToast } = useToast();
  const [activeTab, setActiveTab] = useState<InboxTab>(initialTab);

  // Sync active tab whenever drawer opens
  useEffect(() => {
    if (open) {
      setActiveTab(initialTab);
    }
  }, [open, initialTab]);

  // --- Notifications state ---
  const [markingAll, setMarkingAll] = useState(false);
  const [refreshingNotifs, setRefreshingNotifs] = useState(false);

  async function handleRefreshNotifs() {
    if (!onRefreshNotifications) return;
    setRefreshingNotifs(true);
    try {
      await onRefreshNotifications();
    } finally {
      setRefreshingNotifs(false);
    }
  }

  async function handleMarkAllRead() {
    setMarkingAll(true);
    try {
      await onMarkAllNotificationsRead();
    } finally {
      setMarkingAll(false);
    }
  }

  // --- Team Triage state ---
  const [selectedTeamId, setSelectedTeamId] = useState<string>('');
  const [teamItems, setTeamItems] = useState<TeamTriageItem[]>([]);
  const [loadingTeam, setLoadingTeam] = useState(false);
  const [assigningItemId, setAssigningItemId] = useState<string | null>(null);
  const [openingTeamItemId, setOpeningTeamItemId] = useState<string | null>(
    null
  );
  const [memberPickByItem, setMemberPickByItem] = useState<
    Record<string, string>
  >({});
  const [teamError, setTeamError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    if (teams.length > 0 && !teams.some((t) => t.id === selectedTeamId)) {
      const withWork = teams.find((t) => t.unassigned_triage_count > 0);
      setSelectedTeamId((withWork ?? teams[0]).id);
    }
  }, [open, teams, selectedTeamId]);

  const loadTeamTriage = useCallback(async (teamId: string) => {
    if (!teamId) {
      setTeamItems([]);
      return;
    }
    setLoadingTeam(true);
    setTeamError(null);
    try {
      const list = await api.listTeamTriage(teamId);
      setTeamItems(list);
    } catch (err) {
      setTeamError(
        err instanceof ApiError
          ? err.message
          : 'Failed to load team triage queue'
      );
    } finally {
      setLoadingTeam(false);
    }
  }, []);

  useEffect(() => {
    if (open && activeTab === 'team_triage' && selectedTeamId) {
      void loadTeamTriage(selectedTeamId);
    }
  }, [open, activeTab, selectedTeamId, loadTeamTriage]);

  const activeTeam = useMemo(
    () => teams.find((t) => t.id === selectedTeamId) ?? null,
    [teams, selectedTeamId]
  );

  const boardsById = useMemo(
    () => new Map(boards.map((b) => [b.id, b])),
    [boards]
  );

  const teamMemberIdSet = useMemo(
    () => new Set((activeTeam?.members ?? []).map((m) => m.user_id)),
    [activeTeam]
  );

  const memberById = useMemo(
    () => new Map(orgMembers.map((m) => [m.user_id, m])),
    [orgMembers]
  );

  async function handleAssignTeamItem(
    item: TeamTriageItem,
    userId: string,
    isSelfClaim: boolean
  ) {
    if (!userId) return;
    setAssigningItemId(item.id);
    setTeamError(null);
    try {
      await api.updateItem(item.id, { assignee_user_id: userId });
      await onMutated();
      if (selectedTeamId) {
        await loadTeamTriage(selectedTeamId);
      }
      const assigneeName = memberById.get(userId)?.display_name ?? 'member';
      pushToast({
        title: isSelfClaim ? 'Card claimed' : `Assigned to ${assigneeName}`,
        description: item.title,
        tone: 'success',
      });
    } catch (err) {
      setTeamError(
        err instanceof ApiError ? err.message : 'Failed to assign item'
      );
    } finally {
      setAssigningItemId(null);
    }
  }

  async function handleViewTeamCard(item: TeamTriageItem) {
    setOpeningTeamItemId(item.id);
    try {
      onClose();
      await onOpenTeamTriageItem(item.board_id, item.id);
    } finally {
      setOpeningTeamItemId(null);
    }
  }

  // --- Feedback Triage state ---
  const boardId = activeBoard?.id ?? '';
  const [statusTab, setStatusTab] = useState<FeedbackStatus>('untriaged');
  const [entries, setEntries] = useState<FeedbackEntry[]>([]);
  const [loadingFeedback, setLoadingFeedback] = useState(false);
  const [feedbackError, setFeedbackError] = useState<string | null>(null);
  const [busyFeedbackId, setBusyFeedbackId] = useState<string | null>(null);

  const [showCreateForm, setShowCreateForm] = useState(false);
  const [source, setSource] = useState('playtest');
  const [reporterLabel, setReporterLabel] = useState('');
  const [summary, setSummary] = useState('');
  const [details, setDetails] = useState('');
  const [creatingFeedback, setCreatingFeedback] = useState(false);

  const [linkingEntryId, setLinkingEntryId] = useState<string | null>(null);
  const [cardQuery, setCardQuery] = useState('');

  useEffect(() => {
    setEntries([]);
    setLinkingEntryId(null);
    setCardQuery('');
    setShowCreateForm(false);
    setReporterLabel('');
    setSummary('');
    setDetails('');
    setFeedbackError(null);
  }, [boardId]);

  const loadFeedbackEntries = useCallback(
    async (overrideStatus?: FeedbackStatus) => {
      if (!boardId) {
        setEntries([]);
        return;
      }
      const targetStatus = overrideStatus ?? statusTab;
      setLoadingFeedback(true);
      setFeedbackError(null);
      try {
        const data = await api.listFeedback(boardId, targetStatus);
        setEntries(data);
      } catch (err) {
        setFeedbackError(
          err instanceof ApiError
            ? err.message
            : 'Failed to load feedback queue'
        );
      } finally {
        setLoadingFeedback(false);
      }
    },
    [boardId, statusTab]
  );

  useEffect(() => {
    if (open && activeTab === 'feedback' && boardId) {
      void loadFeedbackEntries();
    }
  }, [open, activeTab, boardId, loadFeedbackEntries]);

  const itemsById = useMemo(() => {
    const map = new Map<string, Item>();
    for (const item of boardItems) {
      map.set(item.id, item);
    }
    return map;
  }, [boardItems]);

  const promotionTypeSlugs = useMemo<ItemType[]>(() => {
    const allowed =
      activeBoard?.allowed_item_types && activeBoard.allowed_item_types.length > 0
        ? activeBoard.allowed_item_types
        : itemTypes.length > 0
          ? itemTypes.map((t) => t.slug)
          : ['bug', 'task'];

    const ordered: string[] = [];
    if (
      activeBoard?.default_item_type &&
      allowed.includes(activeBoard.default_item_type)
    ) {
      ordered.push(activeBoard.default_item_type);
    }
    for (const slug of allowed) {
      if (!ordered.includes(slug)) {
        ordered.push(slug);
      }
    }
    return ordered.slice(0, 4);
  }, [activeBoard?.allowed_item_types, activeBoard?.default_item_type, itemTypes]);

  const { linkableItems, totalLinkableMatches } = useMemo(() => {
    const activeItems = boardItems.filter((item) => !item.archived_at);
    const q = cardQuery.trim().toLowerCase();
    const matched = q
      ? activeItems.filter(
          (item) =>
            item.title.toLowerCase().includes(q) ||
            item.item_type.toLowerCase().includes(q) ||
            (item.build_version ?? '').toLowerCase().includes(q)
        )
      : activeItems;
    return {
      linkableItems: matched.slice(0, 8),
      totalLinkableMatches: matched.length,
    };
  }, [boardItems, cardQuery]);

  async function handleCreateFeedback(e: React.FormEvent) {
    e.preventDefault();
    if (!boardId || !summary.trim()) return;
    setCreatingFeedback(true);
    setFeedbackError(null);
    try {
      await api.createFeedback(boardId, {
        source,
        reporter_label: reporterLabel.trim() || undefined,
        summary: summary.trim(),
        details: details.trim() || undefined,
      });
      setSummary('');
      setDetails('');
      setReporterLabel('');
      setShowCreateForm(false);
      setStatusTab('untriaged');
      await Promise.all([loadFeedbackEntries('untriaged'), onMutated()]);
      pushToast({ title: 'Feedback report added to queue', tone: 'success' });
    } catch (err) {
      setFeedbackError(
        err instanceof ApiError ? err.message : 'Failed to log feedback'
      );
    } finally {
      setCreatingFeedback(false);
    }
  }

  async function handlePromoteFeedback(feedbackId: string, itemType: ItemType) {
    setBusyFeedbackId(feedbackId);
    setFeedbackError(null);
    try {
      const res = await api.promoteFeedback(feedbackId, {
        item_type: itemType,
      });
      await Promise.all([loadFeedbackEntries(), onMutated()]);
      const meta = resolveItemTypeMeta(itemType, itemTypes);
      const createdItem = res.item;
      pushToast({
        title: `Promoted to ${meta.label}`,
        description: createdItem?.title,
        tone: 'success',
        action: createdItem
          ? {
              label: 'Open Card',
              onClick: () => {
                onClose();
                onOpenFeedbackItem(createdItem);
              },
            }
          : undefined,
      });
    } catch (err) {
      setFeedbackError(
        err instanceof ApiError ? err.message : 'Failed to promote feedback'
      );
    } finally {
      setBusyFeedbackId(null);
    }
  }

  async function handleLinkFeedback(feedbackId: string, itemId: string) {
    setBusyFeedbackId(feedbackId);
    setFeedbackError(null);
    try {
      await api.linkFeedback(feedbackId, itemId);
      setLinkingEntryId(null);
      setCardQuery('');
      await Promise.all([loadFeedbackEntries(), onMutated()]);
      const target = itemsById.get(itemId);
      pushToast({
        title: 'Feedback linked to card',
        description: target?.title,
        tone: 'success',
      });
    } catch (err) {
      setFeedbackError(
        err instanceof ApiError ? err.message : 'Failed to link feedback'
      );
    } finally {
      setBusyFeedbackId(null);
    }
  }

  async function handleDismissFeedback(feedbackId: string) {
    setBusyFeedbackId(feedbackId);
    setFeedbackError(null);
    try {
      await api.dismissFeedback(feedbackId);
      await Promise.all([loadFeedbackEntries(), onMutated()]);
      pushToast({ title: 'Feedback dismissed', tone: 'info' });
    } catch (err) {
      setFeedbackError(
        err instanceof ApiError ? err.message : 'Failed to dismiss feedback'
      );
    } finally {
      setBusyFeedbackId(null);
    }
  }

  const tabs: {
    id: InboxTab;
    label: string;
    icon: typeof Bell;
    count: number;
  }[] = [
    {
      id: 'notifications',
      label: 'Notifications',
      icon: Bell,
      count: unreadNotifications,
    },
    {
      id: 'team_triage',
      label: 'Team Triage',
      icon: Users,
      count: teamTriageCount,
    },
    {
      id: 'feedback',
      label: 'Feedback',
      icon: Inbox,
      count: activeBoard ? untriagedFeedbackCount : 0,
    },
  ];

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      variant="drawer"
      labelledBy="inbox-drawer-title"
      panelClassName="flex h-full w-full max-w-xl flex-col border-l border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl outline-none"
    >
      {/* Pinned Drawer Header */}
      <div className="shrink-0 flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-5 py-3.5">
        <div className="flex items-center gap-2 min-w-0">
          <Inbox className="h-4 w-4 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
          <h2
            id="inbox-drawer-title"
            className="text-sm font-semibold text-slate-900 dark:text-slate-100 truncate"
          >
            Triage &amp; Notifications
          </h2>
        </div>
        <ModalCloseButton onClick={onClose} />
      </div>

      {/* Pinned 3-Tab Switcher */}
      <div
        role="tablist"
        aria-label="Inbox sections"
        className="shrink-0 flex items-center gap-1 border-b border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#232A33] px-5 pt-2"
      >
        {tabs.map(({ id, label, icon: Icon, count }) => {
          const active = activeTab === id;
          return (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={active}
              onClick={() => setActiveTab(id)}
              className={`inline-flex shrink-0 items-center gap-1.5 border-b-2 px-3 py-2 text-xs font-medium transition-colors ${
                active
                  ? 'border-[#C59B27] dark:border-[#D4AF37] text-[#8c6b12] dark:text-[#D4AF37]'
                  : 'border-transparent text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
              }`}
            >
              <Icon className="h-3.5 w-3.5 shrink-0" />
              <span>{label}</span>
              {count > 0 && (
                <span className="rounded-full bg-[#C59B27] dark:bg-[#D4AF37] px-1.5 py-0.5 text-[10px] font-bold leading-none text-slate-950">
                  {count > 99 ? '99+' : count}
                </span>
              )}
            </button>
          );
        })}
      </div>

      {/* TAB 1: NOTIFICATIONS */}
      {activeTab === 'notifications' && (
        <>
          <div className="shrink-0 flex items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-5 py-2.5">
            <span className="text-xs text-slate-500 dark:text-slate-400">
              {unreadNotifications > 0
                ? `${unreadNotifications} unread notification${unreadNotifications === 1 ? '' : 's'}`
                : 'All caught up'}
            </span>
            <div className="flex items-center gap-1.5">
              {onRefreshNotifications && (
                <button
                  type="button"
                  disabled={refreshingNotifs}
                  onClick={() => void handleRefreshNotifs()}
                  aria-label="Refresh notifications"
                  title="Refresh notifications"
                  className="inline-flex h-7 w-7 items-center justify-center rounded-md text-slate-500 hover:bg-slate-100 hover:text-slate-800 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-slate-100 disabled:opacity-50"
                >
                  <RefreshCw
                    className={`h-3.5 w-3.5 ${refreshingNotifs ? 'animate-spin' : ''}`}
                  />
                </button>
              )}
              {unreadNotifications > 0 && (
                <button
                  type="button"
                  disabled={markingAll}
                  onClick={() => void handleMarkAllRead()}
                  className="inline-flex h-7 items-center gap-1 rounded-md px-2 text-[11px] font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#1E242B] disabled:opacity-50"
                >
                  <CheckCheck className="h-3.5 w-3.5" />
                  Read all
                </button>
              )}
              <button
                type="button"
                aria-label="Notification preferences"
                title="Notification preferences"
                onClick={() => {
                  onClose();
                  onOpenNotificationPreferences();
                }}
                className="inline-flex h-7 w-7 items-center justify-center rounded-md text-slate-500 hover:bg-slate-100 hover:text-slate-800 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-slate-100"
              >
                <Settings className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <div className="flex-1 overflow-y-auto divide-y divide-slate-100 dark:divide-slate-700/60">
            {notifications.length === 0 ? (
              <div className="py-12 px-5 text-center text-xs text-slate-500 dark:text-slate-400">
                All caught up. No notifications yet.
              </div>
            ) : (
              notifications.map((n) => {
                const unread = n.read_at === null;
                return (
                  <button
                    key={n.id}
                    type="button"
                    onClick={() => {
                      if (unread) {
                        void onMarkNotificationRead(n.id);
                      }
                      if (n.event_type === 'team.task_unassigned') {
                        setActiveTab('team_triage');
                        return;
                      }
                      onClose();
                      onNavigateNotification(n);
                    }}
                    className={`w-full text-left px-5 py-3 transition-colors hover:bg-slate-50 dark:hover:bg-[#1E242B]/70 ${
                      unread ? 'bg-[#C59B27]/5 dark:bg-[#D4AF37]/5' : ''
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2 mb-1">
                      <span className="inline-flex items-center gap-1.5">
                        {unread && (
                          <span className="h-1.5 w-1.5 rounded-full bg-[#C59B27] dark:bg-[#D4AF37]" />
                        )}
                        <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-semibold text-slate-600 dark:text-slate-300">
                          {EVENT_LABEL[n.event_type] ?? n.event_type}
                        </span>
                      </span>
                      <span className="text-[10px] text-slate-400 dark:text-slate-500">
                        {relativeTime(n.created_at)}
                      </span>
                    </div>
                    <p className="text-xs font-medium text-slate-900 dark:text-slate-100 leading-snug">
                      {n.title}
                    </p>
                    {n.body && (
                      <p className="text-[11px] text-slate-500 dark:text-slate-400 line-clamp-2 mt-0.5">
                        {n.body}
                      </p>
                    )}
                  </button>
                );
              })
            )}
          </div>
        </>
      )}

      {/* TAB 2: TEAM TRIAGE */}
      {activeTab === 'team_triage' && (
        <>
          <div className="shrink-0 border-b border-slate-200 dark:border-slate-700 px-5 py-3 bg-[#F8F9FA] dark:bg-[#232A33]">
            {teams.length === 0 ? (
              <p className="text-xs text-slate-500 dark:text-slate-400">
                No teams exist in this workspace yet. Create teams in Workspace
                Settings.
              </p>
            ) : (
              <div className="flex flex-wrap items-center gap-1.5">
                {teams.map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => setSelectedTeamId(t.id)}
                    className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors ${
                      selectedTeamId === t.id
                        ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37]'
                        : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-[#1E242B] text-slate-700 dark:text-slate-200 hover:border-[#C59B27]/60'
                    }`}
                  >
                    <span>{t.name}</span>
                    {t.unassigned_triage_count > 0 && (
                      <span className="rounded-full bg-[#C59B27] dark:bg-[#D4AF37] px-1.5 py-0.5 text-[10px] font-bold leading-none text-slate-950">
                        {t.unassigned_triage_count}
                      </span>
                    )}
                  </button>
                ))}
              </div>
            )}
          </div>

          {teamError && (
            <div
              role="alert"
              className="shrink-0 mx-5 mt-3 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
            >
              {teamError}
            </div>
          )}

          <div className="flex-1 overflow-y-auto p-5 space-y-3">
            {loadingTeam ? (
              <p className="py-8 text-center text-xs text-slate-500 dark:text-slate-400">
                Loading unassigned team items…
              </p>
            ) : teamItems.length === 0 ? (
              <div className="rounded-xl border border-dashed border-slate-300 dark:border-slate-700 py-10 px-4 text-center text-xs text-slate-500 dark:text-slate-400">
                {activeTeam
                  ? `No unassigned tasks waiting in ${activeTeam.name}.`
                  : 'Select a team to inspect unassigned tasks.'}
              </div>
            ) : (
              teamItems.map((item) => {
                const itemBoard = boardsById.get(item.board_id);
                const eligibleMembers = filterBoardMentionAudience(
                  itemBoard,
                  orgMembers,
                  teams
                ).members;
                const teamMembers = eligibleMembers.filter((m) =>
                  teamMemberIdSet.has(m.user_id)
                );
                const otherMembers = eligibleMembers.filter(
                  (m) => !teamMemberIdSet.has(m.user_id)
                );
                const defaultPick =
                  teamMembers[0]?.user_id ?? otherMembers[0]?.user_id ?? '';
                const selectedAssignee =
                  memberPickByItem[item.id] ?? defaultPick;
                const selectedMember = selectedAssignee
                  ? memberById.get(selectedAssignee) ?? null
                  : null;
                const busy = assigningItemId === item.id;

                return (
                  <div
                    key={item.id}
                    className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-2.5 overflow-hidden"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-[10px] font-medium text-slate-500 dark:text-slate-400 truncate min-w-0">
                        {item.board_name} · {item.column_name}
                      </span>
                      <div className="flex items-center gap-1.5 shrink-0">
                        <span className="rounded bg-slate-200/80 dark:bg-[#2A323D] px-1.5 py-0.5 text-[10px] font-semibold uppercase text-slate-700 dark:text-slate-300">
                          {item.item_type} · {item.priority}
                        </span>
                        <button
                          type="button"
                          disabled={openingTeamItemId === item.id}
                          onClick={() => void handleViewTeamCard(item)}
                          className="inline-flex items-center gap-0.5 rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27] px-2 py-0.5 text-[10px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
                        >
                          View Card
                          <ArrowUpRight className="h-2.5 w-2.5" />
                        </button>
                      </div>
                    </div>

                    <p className="text-xs font-semibold text-slate-900 dark:text-slate-100 break-words">
                      {item.title}
                    </p>
                    {item.description && (
                      <p className="text-[11px] text-slate-500 dark:text-slate-400 line-clamp-2 break-words">
                        {item.description}
                      </p>
                    )}

                    <div className="flex flex-wrap items-center gap-2 pt-1 min-w-0">
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() =>
                          void handleAssignTeamItem(item, currentUserId, true)
                        }
                        className="inline-flex h-7 shrink-0 items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-2.5 text-[11px] font-semibold text-slate-950 disabled:opacity-50"
                      >
                        <UserCheck className="h-3.5 w-3.5" />
                        {busy ? 'Assigning…' : 'Claim'}
                      </button>

                      <div className="flex flex-1 items-center gap-1.5 min-w-0">
                        <select
                          aria-label={`Assign ${item.title} to member`}
                          title={
                            selectedMember
                              ? `${selectedMember.display_name} (${selectedMember.email})`
                              : undefined
                          }
                          value={selectedAssignee}
                          disabled={busy}
                          onChange={(e) =>
                            setMemberPickByItem((prev) => ({
                              ...prev,
                              [item.id]: e.target.value,
                            }))
                          }
                          className="h-7 min-w-0 flex-1 w-full truncate rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 text-[11px] text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                        >
                          {teamMembers.length > 0 && (
                            <optgroup label="Team Members">
                              {teamMembers.map((m) => (
                                <option
                                  key={m.user_id}
                                  value={m.user_id}
                                  title={m.email}
                                >
                                  {m.display_name}
                                </option>
                              ))}
                            </optgroup>
                          )}
                          {otherMembers.length > 0 && (
                            <optgroup label="Other Eligible Members">
                              {otherMembers.map((m) => (
                                <option
                                  key={m.user_id}
                                  value={m.user_id}
                                  title={m.email}
                                >
                                  {m.display_name}
                                </option>
                              ))}
                            </optgroup>
                          )}
                        </select>
                        <button
                          type="button"
                          disabled={busy || !selectedAssignee}
                          onClick={() =>
                            void handleAssignTeamItem(
                              item,
                              selectedAssignee,
                              false
                            )
                          }
                          className="inline-flex h-7 shrink-0 items-center rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27] px-2.5 text-[11px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
                        >
                          {busy ? 'Assigning…' : 'Assign'}
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </>
      )}

      {/* TAB 3: FEEDBACK TRIAGE */}
      {activeTab === 'feedback' && (
        <>
          {!activeBoard ? (
            <div className="flex-1 flex items-center justify-center p-8 text-center">
              <p className="text-xs text-slate-500 dark:text-slate-400">
                Select or create a board to view and triage its feedback queue.
              </p>
            </div>
          ) : (
            <>
              <div className="shrink-0 flex items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-5 py-2.5">
                <div className="min-w-0">
                  <p className="text-xs font-medium text-slate-800 dark:text-slate-200 truncate">
                    {activeBoard.name}
                  </p>
                  <p className="text-[11px] text-slate-500 dark:text-slate-400 truncate">
                    Promote raw reports into cards or collate duplicates
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => setShowCreateForm((prev) => !prev)}
                  className="inline-flex h-7 shrink-0 items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-2.5 text-xs font-semibold text-slate-950 transition-colors"
                >
                  <Plus className="h-3.5 w-3.5" />
                  Log Report
                </button>
              </div>

              <div className="shrink-0 border-b border-slate-200 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#232A33] px-5 py-2">
                <div className="grid grid-cols-3 gap-1 rounded-lg bg-slate-200/70 dark:bg-[#1E242B] p-0.5">
                  {(['untriaged', 'linked', 'dismissed'] as const).map((tab) => (
                    <button
                      key={tab}
                      type="button"
                      onClick={() => {
                        setStatusTab(tab);
                        setLinkingEntryId(null);
                      }}
                      className={`rounded-md py-1 text-xs font-medium capitalize transition-colors ${
                        statusTab === tab
                          ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                          : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'
                      }`}
                    >
                      {tab}
                    </button>
                  ))}
                </div>
              </div>

              {feedbackError && (
                <div
                  role="alert"
                  className="shrink-0 mx-5 mt-3 rounded-lg border border-red-300 dark:border-red-700/70 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
                >
                  {feedbackError}
                </div>
              )}

              <div className="flex-1 overflow-y-auto p-5 space-y-3 bg-[#F8F9FA] dark:bg-[#1E242B]">
                {showCreateForm && (
                  <form
                    onSubmit={handleCreateFeedback}
                    className="rounded-xl border border-[#C59B27]/50 bg-white dark:bg-[#2A323D] p-4 shadow-sm space-y-3"
                  >
                    <div className="flex items-center justify-between">
                      <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-700 dark:text-slate-200">
                        Log Feedback Report
                      </h3>
                      <button
                        type="button"
                        onClick={() => setShowCreateForm(false)}
                        className="text-xs text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
                      >
                        Cancel
                      </button>
                    </div>

                    <div className="grid grid-cols-2 gap-2.5">
                      <div>
                        <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
                          Source
                        </label>
                        <select
                          value={source}
                          onChange={(e) => setSource(e.target.value)}
                          className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100"
                        >
                          <option value="playtest">Playtest</option>
                          <option value="discord">Discord</option>
                          <option value="email">Email</option>
                          <option value="internal">Internal</option>
                        </select>
                      </div>

                      <div>
                        <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
                          Reporter (optional)
                        </label>
                        <input
                          type="text"
                          value={reporterLabel}
                          onChange={(e) => setReporterLabel(e.target.value)}
                          placeholder="@player42"
                          className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100"
                        />
                      </div>
                    </div>

                    <div>
                      <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
                        Summary
                      </label>
                      <input
                        type="text"
                        required
                        value={summary}
                        onChange={(e) => setSummary(e.target.value)}
                        placeholder="Inventory scroll freezes on ultrawide monitors"
                        className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100"
                      />
                    </div>

                    <div>
                      <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
                        Details (optional)
                      </label>
                      <textarea
                        rows={2}
                        value={details}
                        onChange={(e) => setDetails(e.target.value)}
                        placeholder="Raw quote, log snippet, or reproduction notes…"
                        className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100"
                      />
                    </div>

                    <div className="flex justify-end">
                      <button
                        type="submit"
                        disabled={creatingFeedback}
                        className="rounded-lg bg-[#C59B27] dark:bg-[#D4AF37] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                      >
                        {creatingFeedback ? 'Saving…' : 'Add to Queue'}
                      </button>
                    </div>
                  </form>
                )}

                {loadingFeedback ? (
                  <p className="py-8 text-center text-xs text-slate-500 dark:text-slate-400">
                    Loading reports…
                  </p>
                ) : entries.length === 0 ? (
                  <div className="rounded-xl border border-dashed border-slate-300 dark:border-slate-700 p-8 text-center">
                    <p className="text-sm font-medium text-slate-700 dark:text-slate-200 mb-1">
                      No {statusTab} feedback
                    </p>
                    <p className="text-xs text-slate-500 dark:text-slate-400">
                      {statusTab === 'untriaged'
                        ? 'Inbox is clear. Log a new report to start triaging.'
                        : `Reports marked as ${statusTab} will appear here.`}
                    </p>
                  </div>
                ) : (
                  entries.map((entry) => {
                    const linkedCard = entry.linked_item_id
                      ? itemsById.get(entry.linked_item_id)
                      : undefined;
                    const isBusy = busyFeedbackId === entry.id;
                    const isLinking = linkingEntryId === entry.id;

                    return (
                      <article
                        key={entry.id}
                        className="rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] p-4 shadow-sm"
                      >
                        <div className="flex items-center justify-between gap-2 mb-1.5">
                          <div className="flex items-center gap-1.5 min-w-0">
                            <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-slate-600 dark:text-slate-300 shrink-0">
                              {entry.source}
                            </span>
                            {entry.reporter_label && (
                              <span className="text-[11px] font-medium text-slate-500 dark:text-slate-400 truncate">
                                {entry.reporter_label}
                              </span>
                            )}
                          </div>
                          <span className="text-[10px] text-slate-400 shrink-0">
                            {new Date(entry.created_at).toLocaleDateString()}
                          </span>
                        </div>

                        <h3 className="text-sm font-medium text-slate-900 dark:text-slate-100 leading-snug mb-1 break-words">
                          {entry.summary}
                        </h3>
                        {entry.details && (
                          <p className="text-xs text-slate-600 dark:text-slate-300 mb-3 whitespace-pre-wrap break-words">
                            {entry.details}
                          </p>
                        )}

                        {entry.status === 'untriaged' && (
                          <div className="space-y-2.5 pt-2 border-t border-slate-100 dark:border-slate-700/70">
                            <div className="flex flex-wrap items-center gap-1.5">
                              {promotionTypeSlugs.map((slug) => {
                                const meta = resolveItemTypeMeta(
                                  slug,
                                  itemTypes
                                );
                                const TypeIcon = meta.icon;
                                return (
                                  <button
                                    key={slug}
                                    type="button"
                                    disabled={isBusy}
                                    onClick={() =>
                                      void handlePromoteFeedback(entry.id, slug)
                                    }
                                    className={`inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] font-semibold transition-colors disabled:opacity-50 ${meta.badgeClass}`}
                                  >
                                    <TypeIcon className="h-3 w-3 shrink-0" />
                                    Promote {meta.label}
                                  </button>
                                );
                              })}
                              <button
                                type="button"
                                disabled={isBusy}
                                onClick={() => {
                                  setLinkingEntryId(isLinking ? null : entry.id);
                                  setCardQuery('');
                                }}
                                className="inline-flex items-center gap-1 rounded-md bg-[#C59B27]/15 hover:bg-[#C59B27]/25 text-[#8c6b12] dark:text-[#D4AF37] px-2 py-1 text-[11px] font-semibold transition-colors disabled:opacity-50"
                              >
                                <Link2 className="h-3 w-3" />
                                Link Existing
                              </button>
                              <span className="ml-auto">
                                <ConfirmAction
                                  compact
                                  busy={isBusy}
                                  confirmLabel="Dismiss"
                                  onConfirm={() =>
                                    handleDismissFeedback(entry.id)
                                  }
                                  triggerClassName="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-800 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-slate-200 disabled:opacity-50"
                                  triggerLabel={
                                    <>
                                      <Trash2 className="h-3 w-3" />
                                      Dismiss
                                    </>
                                  }
                                />
                              </span>
                            </div>

                            {isLinking && (
                              <div className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-2.5 space-y-2">
                                <div className="relative">
                                  <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-400" />
                                  <input
                                    type="text"
                                    autoFocus
                                    value={cardQuery}
                                    onChange={(e) =>
                                      setCardQuery(e.target.value)
                                    }
                                    placeholder="Search active board cards to collate onto…"
                                    className="w-full rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] pl-8 pr-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                                  />
                                </div>

                                <div className="max-h-40 overflow-y-auto space-y-1">
                                  {linkableItems.length === 0 ? (
                                    <p className="py-2 text-center text-[11px] text-slate-400">
                                      No matching active cards on this board.
                                    </p>
                                  ) : (
                                    linkableItems.map((card) => (
                                      <button
                                        key={card.id}
                                        type="button"
                                        disabled={isBusy}
                                        onClick={() =>
                                          void handleLinkFeedback(
                                            entry.id,
                                            card.id
                                          )
                                        }
                                        className="flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-xs hover:bg-slate-200/70 dark:hover:bg-[#2A323D] transition-colors"
                                      >
                                        <span className="truncate font-medium text-slate-800 dark:text-slate-200">
                                          {card.title}
                                        </span>
                                        <span className="shrink-0 rounded-full bg-[#C59B27]/15 px-1.5 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                                          ×{card.feedback_count}
                                        </span>
                                      </button>
                                    ))
                                  )}
                                </div>
                                {totalLinkableMatches > linkableItems.length && (
                                  <p className="text-[10px] text-slate-400 text-right">
                                    Showing {linkableItems.length} of{' '}
                                    {totalLinkableMatches} cards — refine search
                                    to filter
                                  </p>
                                )}
                              </div>
                            )}
                          </div>
                        )}

                        {entry.status === 'linked' && (
                          <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-slate-100 dark:border-slate-700/70">
                            <span className="text-[11px] text-slate-600 dark:text-slate-300 truncate min-w-0">
                              Linked to:{' '}
                              {linkedCard ? (
                                <button
                                  type="button"
                                  onClick={() => {
                                    onClose();
                                    onOpenFeedbackItem(linkedCard);
                                  }}
                                  className="inline-flex items-center gap-0.5 font-semibold text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                                >
                                  <span className="truncate">
                                    {linkedCard.title}
                                  </span>
                                  <ArrowUpRight className="h-3 w-3 shrink-0" />
                                </button>
                              ) : (
                                <strong className="font-semibold text-slate-900 dark:text-slate-100">
                                  Archived or deleted card
                                </strong>
                              )}
                            </span>
                            <ConfirmAction
                              compact
                              busy={isBusy}
                              confirmLabel="Unlink & Dismiss"
                              onConfirm={() => handleDismissFeedback(entry.id)}
                              triggerClassName="shrink-0 rounded-md px-2 py-1 text-[11px] font-medium text-slate-500 hover:bg-slate-100 hover:text-red-600 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-red-400 disabled:opacity-50"
                              triggerLabel="Unlink & Dismiss"
                            />
                          </div>
                        )}
                      </article>
                    );
                  })
                )}
              </div>
            </>
          )}
        </>
      )}
    </ModalShell>
  );
}
