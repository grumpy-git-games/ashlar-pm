import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Archive,
  ArchiveRestore,
  ArrowUpRight,
  Ban,
  Bell,
  BellOff,
  Calendar,
  CheckCircle2,
  Circle,
  CornerDownRight,
  Download,
  FilePlus2,
  FileText,
  Inbox,
  ListChecks,
  MessageSquare,
  Paperclip,
  Pencil,
  RefreshCw,
  Send,
  Trash2,
  Users,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  AttachmentRecord,
  Board,
  BoardCustomField,
  Column,
  FeedbackEntry,
  Item,
  ItemComment,
  ItemWatchersResponse,
  OrganizationItemType,
  OrgMember,
  OrgRole,
  Priority,
  Sprint,
  SubtaskItem,
  SubtasksResponse,
  TeamWithMembers,
} from '../types';
import {
  canUserDeleteItem,
  canUserManageBoard,
  getAccentAvatarClass,
  getAccentDotClass,
  getUserInitials,
  resolveItemTypeMeta,
} from '../utils/itemMeta';
import {
  formatBytes,
  isImageContentType,
  SafeMarkdown,
} from '../utils/safeMarkdown';
import { ConfirmAction } from './ConfirmAction';
import { ItemDependenciesPanel } from './ItemDependenciesPanel';
import {
  filterBoardMentionAudience,
  MentionTextarea,
  resolveMentionsFromBody,
} from './MentionTextarea';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { useToast } from './ToastProvider';

interface CardSummaryModalProps {
  open: boolean;
  inert?: boolean;
  focusDiscussion?: boolean;
  item: Item | null;
  board?: Board | null;
  columns: Column[];
  boardItems: Item[];
  itemTypes: OrganizationItemType[];
  customFields: BoardCustomField[];
  sprints: Sprint[];
  members: OrgMember[];
  teams: TeamWithMembers[];
  currentUserId: string;
  currentUserRole: OrgRole;
  onClose: () => void;
  onOpenEdit: (item: Item) => void;
  onSelectItem: (item: Item) => void;
  onArchiveToggle?: (item: Item) => Promise<void>;
  onDeleteItem?: (item: Item) => Promise<void>;
  onMutated?: () => Promise<void>;
  onTemplatesChanged?: () => void;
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

export function CardSummaryModal({
  open,
  inert = false,
  focusDiscussion = false,
  item,
  board,
  columns,
  boardItems,
  itemTypes,
  customFields,
  sprints,
  members,
  teams,
  currentUserId,
  currentUserRole,
  onClose,
  onOpenEdit,
  onSelectItem,
  onArchiveToggle,
  onDeleteItem,
  onMutated,
  onTemplatesChanged,
}: CardSummaryModalProps) {
  const { pushToast } = useToast();
  const commentsSectionRef = useRef<HTMLDivElement>(null);
  const prevInertRef = useRef<boolean>(inert);

  const [error, setError] = useState<string | null>(null);
  const [extrasError, setExtrasError] = useState<string | null>(null);
  const [loadingExtras, setLoadingExtras] = useState(false);

  const [comments, setComments] = useState<ItemComment[]>([]);
  const [linkedFeedback, setLinkedFeedback] = useState<FeedbackEntry[]>([]);
  const [subtasksData, setSubtasksData] = useState<SubtasksResponse | null>(
    null
  );
  const [attachments, setAttachments] = useState<AttachmentRecord[]>([]);
  const [watchersData, setWatchersData] = useState<ItemWatchersResponse | null>(
    null
  );

  const [watchBusy, setWatchBusy] = useState(false);
  const [togglingSubtaskId, setTogglingSubtaskId] = useState<string | null>(
    null
  );
  const [actionBusy, setActionBusy] = useState(false);

  const [commentBody, setCommentBody] = useState('');
  const [postingComment, setPostingComment] = useState(false);
  const [editingCommentId, setEditingCommentId] = useState<string | null>(null);
  const [editingCommentBody, setEditingCommentBody] = useState('');
  const [savingCommentEdit, setSavingCommentEdit] = useState(false);
  const [deletingCommentId, setDeletingCommentId] = useState<string | null>(
    null
  );
  const [lightboxAtt, setLightboxAtt] = useState<AttachmentRecord | null>(null);

  const loadSeqRef = useRef(0);

  const loadExtras = useCallback(async (itemId: string) => {
    const seq = ++loadSeqRef.current;
    setLoadingExtras(true);
    setExtrasError(null);
    const settled = await Promise.allSettled([
      api.listItemComments(itemId),
      api.listItemFeedback(itemId),
      api.listItemSubtasks(itemId),
      api.listItemAttachments(itemId),
      api.listItemWatchers(itemId),
    ]);
    if (loadSeqRef.current !== seq) return;

    const failed: string[] = [];
    if (settled[0].status === 'fulfilled') setComments(settled[0].value);
    else failed.push('comments');

    if (settled[1].status === 'fulfilled') setLinkedFeedback(settled[1].value);
    else failed.push('feedback');

    if (settled[2].status === 'fulfilled') setSubtasksData(settled[2].value);
    else failed.push('subtasks');

    if (settled[3].status === 'fulfilled') setAttachments(settled[3].value);
    else failed.push('attachments');

    if (settled[4].status === 'fulfilled') setWatchersData(settled[4].value);
    else failed.push('watchers');

    if (failed.length > 0) {
      setExtrasError(`Some card details failed to load (${failed.join(', ')}).`);
    }
    setLoadingExtras(false);
  }, []);

  // Load extras when opened or switching to another item
  useEffect(() => {
    if (!open || !item) return;
    setError(null);
    setCommentBody('');
    setEditingCommentId(null);
    setEditingCommentBody('');
    setLightboxAtt(null);
    void loadExtras(item.id);
  }, [open, item?.id, loadExtras]);

  // Refresh extras automatically when returning from the Edit drawer (inert: true -> false)
  useEffect(() => {
    const wasInert = prevInertRef.current;
    prevInertRef.current = inert;
    if (open && item && wasInert && !inert) {
      void loadExtras(item.id);
    }
  }, [open, item, inert, loadExtras]);

  // Scroll to comments when opened specifically for discussion (e.g. comment notification or search hit)
  useEffect(() => {
    if (!open || !item || !focusDiscussion || loadingExtras) return;
    const raf = window.requestAnimationFrame(() => {
      commentsSectionRef.current?.scrollIntoView({
        behavior: 'smooth',
        block: 'start',
      });
    });
    return () => window.cancelAnimationFrame(raf);
  }, [open, item?.id, focusDiscussion, loadingExtras]);

  const authorizedAudience = useMemo(
    () => filterBoardMentionAudience(board, members, teams),
    [board, members, teams]
  );

  const canManageBoard = useMemo(
    () =>
      board
        ? canUserManageBoard(board, teams, currentUserId, currentUserRole)
        : currentUserRole === 'owner' || currentUserRole === 'admin',
    [board, teams, currentUserId, currentUserRole]
  );

  const canDeleteCard = useMemo(
    () =>
      item
        ? canUserDeleteItem(item, teams, currentUserId, currentUserRole)
        : false,
    [item, teams, currentUserId, currentUserRole]
  );

  const column = useMemo(
    () => (item ? columns.find((c) => c.id === item.column_id) ?? null : null),
    [columns, item]
  );

  const sprint = useMemo(
    () =>
      item?.sprint_id
        ? sprints.find((s) => s.id === item.sprint_id) ?? null
        : null,
    [sprints, item]
  );

  const assignee = useMemo(
    () =>
      item?.assignee_user_id
        ? members.find((m) => m.user_id === item.assignee_user_id) ?? null
        : null,
    [members, item]
  );

  const assignedTeam = useMemo(
    () =>
      item?.assignee_team_id
        ? teams.find((t) => t.id === item.assignee_team_id) ?? null
        : null,
    [teams, item]
  );

  const parentItem = useMemo(
    () =>
      item?.parent_item_id
        ? boardItems.find((i) => i.id === item.parent_item_id) ?? null
        : null,
    [boardItems, item]
  );

  const doneColumn = useMemo(
    () => columns.find((c) => c.is_done_column) ?? null,
    [columns]
  );
  const reopenColumn = useMemo(
    () => columns.find((c) => !c.is_done_column) ?? columns[0] ?? null,
    [columns]
  );

  if (!item) return null;

  const typeInfo = resolveItemTypeMeta(item.item_type, itemTypes);
  const TypeIcon = typeInfo.icon;

  const overdue =
    Boolean(item.due_date) &&
    !column?.is_done_column &&
    !item.completed_at &&
    item.due_date! < getLocalTodayIso();

  const populatedCustomFields = customFields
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

  const subtasks = subtasksData?.subtasks ?? [];
  const subtaskTotal = subtasksData?.subtask_total ?? item.subtask_total;
  const subtaskDone = subtasksData?.subtask_done ?? item.subtask_done;
  const subtaskPct =
    subtaskTotal === 0 ? 0 : Math.round((subtaskDone / subtaskTotal) * 100);

  async function handleToggleWatch() {
    if (!item || watchBusy) return;
    setWatchBusy(true);
    setError(null);
    try {
      if (watchersData?.is_watching) {
        await api.unwatchItem(item.id);
        const refreshed = await api.listItemWatchers(item.id);
        setWatchersData(refreshed);
      } else {
        const updated = await api.watchItem(item.id);
        setWatchersData(updated);
      }
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update watch status'
      );
    } finally {
      setWatchBusy(false);
    }
  }

  async function handleToggleSubtask(sub: SubtaskItem) {
    if (!item || togglingSubtaskId) return;
    const targetCol = sub.is_done_column ? reopenColumn : doneColumn;
    if (!targetCol) {
      pushToast({
        title: 'No target column configured',
        description: 'Configure a Done column in Board Settings to toggle subtasks.',
        tone: 'info',
      });
      return;
    }
    setTogglingSubtaskId(sub.id);
    setError(null);
    try {
      await api.moveItem(sub.id, {
        target_column_id: targetCol.id,
        target_position: 0,
      });
      await Promise.all([
        loadExtras(item.id),
        onMutated ? onMutated() : Promise.resolve(),
      ]);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update subtask status'
      );
    } finally {
      setTogglingSubtaskId(null);
    }
  }

  async function handlePostComment(e?: React.FormEvent) {
    e?.preventDefault();
    if (!item || !commentBody.trim()) return;
    setPostingComment(true);
    setError(null);
    try {
      const mentions = resolveMentionsFromBody(
        commentBody,
        authorizedAudience.members,
        authorizedAudience.teams
      );
      const created = await api.createItemComment(item.id, {
        body: commentBody.trim(),
        ...mentions,
      });
      setComments((prev) => [...prev, created]);
      setCommentBody('');
      const refreshedWatchers = await api
        .listItemWatchers(item.id)
        .catch(() => null);
      if (refreshedWatchers) {
        setWatchersData(refreshedWatchers);
      }
      if (onMutated) {
        await onMutated();
      }
      pushToast({ title: 'Comment posted', tone: 'success' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to add comment');
    } finally {
      setPostingComment(false);
    }
  }

  async function handleSaveCommentEdit(commentId: string) {
    if (!editingCommentBody.trim()) return;
    setSavingCommentEdit(true);
    setError(null);
    try {
      const updated = await api.updateComment(
        commentId,
        editingCommentBody.trim()
      );
      setComments((prev) =>
        prev.map((c) => (c.id === commentId ? updated : c))
      );
      setEditingCommentId(null);
      setEditingCommentBody('');
      pushToast({ title: 'Comment updated', tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to edit comment'
      );
    } finally {
      setSavingCommentEdit(false);
    }
  }

  async function handleDeleteComment(commentId: string) {
    setDeletingCommentId(commentId);
    setError(null);
    try {
      await api.deleteComment(commentId);
      setComments((prev) =>
        prev.map((c) =>
          c.id === commentId
            ? {
                ...c,
                body: '',
                is_deleted: true,
                deleted_at: new Date().toISOString(),
              }
            : c
        )
      );
      pushToast({ title: 'Comment removed', tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete comment'
      );
    } finally {
      setDeletingCommentId(null);
    }
  }

  async function handleArchiveClick() {
    if (!item || !onArchiveToggle) return;
    setActionBusy(true);
    setError(null);
    try {
      await onArchiveToggle(item);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to update card');
    } finally {
      setActionBusy(false);
    }
  }

  async function handleDeleteClick() {
    if (!item || !onDeleteItem || !canDeleteCard) return;
    setActionBusy(true);
    setError(null);
    try {
      await onDeleteItem(item);
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to delete card');
    } finally {
      setActionBusy(false);
    }
  }

  return (
    <>
      <ModalShell
        open={open}
        onRequestClose={onClose}
        variant="modal"
        zIndexClass="z-40"
        inert={inert}
        labelledBy="card-summary-title"
        panelClassName="w-full max-w-3xl h-[min(86vh,820px)] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl overflow-hidden outline-none"
      >
        {/* Pinned Header */}
        <div className="shrink-0 flex items-center justify-between gap-3 border-b border-slate-200 dark:border-slate-700 px-5 sm:px-6 py-3.5 bg-[#F8F9FA] dark:bg-[#232A33]">
          <div className="flex flex-wrap items-center gap-1.5 min-w-0">
            <span
              className={`inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[11px] font-semibold uppercase tracking-wide ${typeInfo.badgeClass}`}
            >
              <TypeIcon className="h-3 w-3 shrink-0" />
              {typeInfo.label}
            </span>
            <span
              className={`rounded px-2 py-0.5 text-[11px] font-semibold capitalize ${PRIORITY_BADGE[item.priority]}`}
            >
              {item.priority}
            </span>
            {column && (
              <span className="rounded-md border border-slate-200 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2 py-0.5 text-[11px] font-medium text-slate-700 dark:text-slate-200">
                {column.name}
              </span>
            )}
            {item.open_blocker_count > 0 && (
              <span
                title={`${item.open_blocker_count} open blocker${item.open_blocker_count === 1 ? '' : 's'}`}
                className="inline-flex items-center gap-1 rounded-full border border-rose-200 bg-rose-50 px-2 py-0.5 text-[10px] font-semibold text-rose-700 dark:border-rose-800/70 dark:bg-rose-950/60 dark:text-rose-300"
              >
                <Ban className="h-2.5 w-2.5" />
                Blocked ({item.open_blocker_count})
              </span>
            )}
            {item.archived_at && (
              <span className="inline-flex items-center gap-1 rounded-full bg-slate-200 dark:bg-slate-700 px-2 py-0.5 text-[10px] font-semibold text-slate-600 dark:text-slate-300">
                <Archive className="h-2.5 w-2.5" />
                Archived
              </span>
            )}
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              disabled={watchBusy}
              onClick={() => void handleToggleWatch()}
              title={
                watchersData?.is_watching
                  ? 'Stop watching card comments'
                  : 'Watch card for comment notifications'
              }
              className={`inline-flex h-8 items-center gap-1.5 rounded-lg border px-2.5 text-xs font-medium transition-colors disabled:opacity-50 ${
                watchersData?.is_watching
                  ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37]'
                  : 'border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] text-slate-600 dark:text-slate-300 hover:border-[#C59B27]'
              }`}
            >
              {watchersData?.is_watching ? (
                <>
                  <Bell className="h-3.5 w-3.5" />
                  <span>Watching ({watchersData.watchers.length})</span>
                </>
              ) : (
                <>
                  <BellOff className="h-3.5 w-3.5" />
                  <span>Watch ({watchersData?.watchers.length ?? 0})</span>
                </>
              )}
            </button>
            <ModalCloseButton onClick={onClose} />
          </div>
        </div>

        {/* Pinned Error / Partial Load Banners */}
        {error && (
          <div
            role="alert"
            className="shrink-0 flex items-center justify-between gap-2 border-b border-red-200 dark:border-red-800/80 bg-red-50 dark:bg-red-950/40 px-5 sm:px-6 py-2 text-xs text-red-700 dark:text-red-300"
          >
            <span>{error}</span>
            <button
              type="button"
              onClick={() => setError(null)}
              aria-label="Dismiss error"
              className="rounded p-0.5 text-red-500 hover:bg-red-100 dark:hover:bg-red-900/50"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}

        {extrasError && (
          <div
            role="alert"
            className="shrink-0 flex items-center justify-between gap-2 border-b border-amber-200 dark:border-amber-800/70 bg-amber-50/90 dark:bg-amber-950/30 px-5 sm:px-6 py-2 text-xs text-amber-800 dark:text-amber-200"
          >
            <span>{extrasError}</span>
            <button
              type="button"
              disabled={loadingExtras}
              onClick={() => void loadExtras(item.id)}
              className="inline-flex items-center gap-1 rounded-md border border-amber-400/70 px-2 py-0.5 text-[11px] font-semibold hover:bg-amber-100 dark:hover:bg-amber-900/40 disabled:opacity-50"
            >
              <RefreshCw
                className={`h-3 w-3 ${loadingExtras ? 'animate-spin' : ''}`}
              />
              Retry
            </button>
          </div>
        )}

        {/* Scrollable Summary Body */}
        <div className="flex-1 overflow-y-auto px-5 sm:px-6 py-5 space-y-5">
          {/* Title & Parent Link */}
          <div className="space-y-1.5">
            {item.parent_item_id && (
              <div className="flex items-center gap-1.5 text-xs text-slate-500 dark:text-slate-400">
                <CornerDownRight className="h-3.5 w-3.5 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
                <span>Subtask of</span>
                {parentItem ? (
                  <button
                    type="button"
                    onClick={() => onSelectItem(parentItem)}
                    className="inline-flex items-center gap-0.5 font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:underline truncate"
                  >
                    <span className="truncate">{parentItem.title}</span>
                    <ArrowUpRight className="h-3 w-3 shrink-0" />
                  </button>
                ) : (
                  <span className="font-medium text-slate-700 dark:text-slate-300">
                    Parent card
                  </span>
                )}
              </div>
            )}
            <h2
              id="card-summary-title"
              className="text-lg font-semibold text-slate-900 dark:text-slate-100 leading-snug break-words"
            >
              {item.title}
            </h2>
          </div>

          {/* Metadata Strip */}
          <div className="grid grid-cols-2 sm:grid-cols-3 gap-3 rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 text-xs">
            <div>
              <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                Assignee
              </span>
              {assignee ? (
                <span
                  title={assignee.email}
                  className="inline-flex items-center gap-1.5 font-medium text-slate-800 dark:text-slate-200"
                >
                  <span
                    className={`inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[9px] font-bold ${getAccentAvatarClass(assignee.color)}`}
                  >
                    {getUserInitials(assignee.display_name)}
                  </span>
                  <span className="truncate">{assignee.display_name}</span>
                </span>
              ) : (
                <span className="text-slate-500 dark:text-slate-400">
                  {assignedTeam ? 'Needs Assignee' : 'Unassigned'}
                </span>
              )}
            </div>

            <div>
              <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                Team
              </span>
              {assignedTeam ? (
                <span className="inline-flex items-center gap-1.5 font-medium text-slate-800 dark:text-slate-200">
                  <span
                    className={`h-2.5 w-2.5 shrink-0 rounded-full ${getAccentDotClass(assignedTeam.color)}`}
                  />
                  <Users className="h-3.5 w-3.5 text-slate-400 shrink-0" />
                  <span className="truncate">{assignedTeam.name}</span>
                </span>
              ) : (
                <span className="text-slate-500 dark:text-slate-400">None</span>
              )}
            </div>

            <div>
              <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                Due Date
              </span>
              {item.due_date ? (
                <span
                  className={`inline-flex items-center gap-1.5 font-medium ${
                    overdue
                      ? 'text-red-600 dark:text-red-400 font-semibold'
                      : 'text-slate-800 dark:text-slate-200'
                  }`}
                >
                  <Calendar className="h-3.5 w-3.5 shrink-0" />
                  {item.due_date}
                  {overdue && (
                    <span className="rounded bg-red-100 dark:bg-red-950/70 px-1 py-0.5 text-[10px] font-semibold text-red-700 dark:text-red-300">
                      Overdue
                    </span>
                  )}
                </span>
              ) : (
                <span className="text-slate-500 dark:text-slate-400">None</span>
              )}
            </div>

            {sprint && (
              <div>
                <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                  Sprint
                </span>
                <span className="font-medium text-slate-800 dark:text-slate-200 truncate block">
                  {sprint.name}
                </span>
              </div>
            )}

            {typeInfo.show_story_points && item.story_points !== null && (
              <div>
                <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                  Story Points
                </span>
                <span className="font-medium text-slate-800 dark:text-slate-200">
                  {item.story_points} pts
                </span>
              </div>
            )}

            {item.severity && (
              <div>
                <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                  Severity
                </span>
                <span className="font-medium capitalize text-slate-800 dark:text-slate-200">
                  {item.severity}
                </span>
              </div>
            )}

            {item.build_version && (
              <div>
                <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                  Build Version
                </span>
                <span className="font-mono text-[11px] font-medium text-slate-800 dark:text-slate-200">
                  {item.build_version}
                </span>
              </div>
            )}

            {typeInfo.show_deal_fields && item.deal_value_cents !== null && (
              <div>
                <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                  Value
                </span>
                <span className="font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                  {formatDealValue(item.deal_value_cents)}
                </span>
              </div>
            )}

            {item.deal_contact && (
              <div>
                <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                  {typeInfo.contact_field_label ?? 'Contact'}
                </span>
                <span className="font-medium text-slate-800 dark:text-slate-200 truncate block">
                  {item.deal_contact}
                </span>
              </div>
            )}

            {populatedCustomFields.map(({ field, formatted }) => (
              <div key={field.id}>
                <span className="block text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500 mb-0.5">
                  {field.label}
                </span>
                <span className="font-medium text-slate-800 dark:text-slate-200 break-words">
                  {formatted}
                </span>
              </div>
            ))}
          </div>

          <div className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5">
            <ItemDependenciesPanel
              itemId={item.id}
              boardItems={boardItems}
              compact
              onNavigateItem={(targetId) => {
                const found = boardItems.find((i) => i.id === targetId);
                if (found) onSelectItem(found);
              }}
              onDependenciesChanged={() => {
                void onMutated?.();
              }}
            />
          </div>

          {/* Description */}
          <div className="space-y-1.5">
            <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
              Description
            </h3>
            {item.description ? (
              <div className="rounded-lg border border-slate-200/80 dark:border-slate-700/80 bg-[#F8F9FA]/60 dark:bg-[#1E242B]/60 px-3.5 py-3">
                <SafeMarkdown
                  text={item.description}
                  members={members}
                  teams={teams}
                />
              </div>
            ) : (
              <p className="text-xs italic text-slate-400 dark:text-slate-500">
                No description yet. Click Edit to add details.
              </p>
            )}
          </div>

          {/* Interactive Subtasks Checklist */}
          {subtaskTotal > 0 && (
            <div className="space-y-2.5 border-t border-slate-200 dark:border-slate-700 pt-4">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5">
                  <ListChecks className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    Subtasks ({subtaskDone}/{subtaskTotal})
                  </h3>
                </div>
                <span className="text-[11px] font-semibold text-slate-600 dark:text-slate-300">
                  {subtaskPct}%
                </span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700">
                <div
                  className="h-full rounded-full bg-[#C59B27] dark:bg-[#D4AF37] transition-all"
                  style={{ width: `${subtaskPct}%` }}
                />
              </div>
              <div className="space-y-1.5">
                {subtasks.map((sub) => {
                  const fullSubItem = boardItems.find((i) => i.id === sub.id);
                  const busy = togglingSubtaskId === sub.id;
                  return (
                    <div
                      key={sub.id}
                      className="flex items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                    >
                      <div className="flex items-center gap-2 min-w-0 flex-1">
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void handleToggleSubtask(sub)}
                          aria-label={
                            sub.is_done_column
                              ? `Mark "${sub.title}" incomplete`
                              : `Mark "${sub.title}" complete`
                          }
                          title={
                            sub.is_done_column
                              ? 'Reopen subtask'
                              : 'Mark subtask complete'
                          }
                          className="shrink-0 text-slate-400 hover:text-[#C59B27] dark:hover:text-[#D4AF37] disabled:opacity-50"
                        >
                          {sub.is_done_column ? (
                            <CheckCircle2 className="h-4 w-4 text-emerald-600 dark:text-emerald-400" />
                          ) : (
                            <Circle className="h-4 w-4" />
                          )}
                        </button>
                        {fullSubItem ? (
                          <button
                            type="button"
                            onClick={() => onSelectItem(fullSubItem)}
                            className={`text-left text-xs font-medium truncate hover:underline ${
                              sub.is_done_column
                                ? 'line-through text-slate-400 dark:text-slate-500'
                                : 'text-slate-800 dark:text-slate-100'
                            }`}
                          >
                            {sub.title}
                          </button>
                        ) : (
                          <span
                            className={`text-xs font-medium truncate ${
                              sub.is_done_column
                                ? 'line-through text-slate-400 dark:text-slate-500'
                                : 'text-slate-800 dark:text-slate-100'
                            }`}
                          >
                            {sub.title}
                          </span>
                        )}
                      </div>
                      <div className="flex items-center gap-2 shrink-0 text-[10px] text-slate-500 dark:text-slate-400">
                        {sub.assignee_display_name && (
                          <span className="hidden sm:inline truncate max-w-[110px]">
                            {sub.assignee_display_name}
                          </span>
                        )}
                        <span className="rounded bg-slate-200/70 dark:bg-[#2A323D] px-1.5 py-0.5 font-medium text-slate-600 dark:text-slate-300">
                          {sub.column_name}
                        </span>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* Attachments */}
          {attachments.length > 0 && (
            <div className="space-y-2 border-t border-slate-200 dark:border-slate-700 pt-4">
              <div className="flex items-center gap-1.5">
                <Paperclip className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  Attachments ({attachments.length})
                </h3>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                {attachments.map((att) => {
                  const isImg = isImageContentType(att.content_type);
                  const dlUrl = api.attachmentDownloadUrl(att.id);
                  return (
                    <div
                      key={att.id}
                      className="flex items-center gap-2.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-2"
                    >
                      {isImg ? (
                        <button
                          type="button"
                          onClick={() => setLightboxAtt(att)}
                          title={`Preview ${att.original_filename}`}
                          className="block h-10 w-10 shrink-0 overflow-hidden rounded border border-slate-200 dark:border-slate-700 hover:ring-2 hover:ring-[#C59B27]"
                        >
                          <img
                            src={dlUrl}
                            alt={att.original_filename}
                            className="h-full w-full object-cover"
                          />
                        </button>
                      ) : (
                        <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded bg-slate-200/80 dark:bg-[#2A323D] text-slate-600 dark:text-slate-300">
                          <FileText className="h-4 w-4" />
                        </span>
                      )}
                      <div className="min-w-0 flex-1">
                        {isImg ? (
                          <button
                            type="button"
                            onClick={() => setLightboxAtt(att)}
                            className="block w-full truncate text-left text-xs font-medium text-slate-800 dark:text-slate-100 hover:underline"
                          >
                            {att.original_filename}
                          </button>
                        ) : (
                          <a
                            href={dlUrl}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="block truncate text-xs font-medium text-slate-800 dark:text-slate-100 hover:underline"
                          >
                            {att.original_filename}
                          </a>
                        )}
                        <p className="text-[10px] text-slate-400 truncate">
                          {formatBytes(att.size_bytes)}
                        </p>
                      </div>
                      <a
                        href={dlUrl}
                        download={att.original_filename}
                        title="Download"
                        aria-label={`Download ${att.original_filename}`}
                        className="rounded p-1 text-slate-400 hover:text-[#8c6b12] dark:hover:text-[#D4AF37] shrink-0"
                      >
                        <Download className="h-3.5 w-3.5" />
                      </a>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* Linked Feedback */}
          {linkedFeedback.length > 0 && (
            <div className="space-y-2 border-t border-slate-200 dark:border-slate-700 pt-4">
              <div className="flex items-center gap-1.5">
                <Inbox className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  Linked Feedback ({linkedFeedback.length})
                </h3>
              </div>
              <div className="space-y-1.5">
                {linkedFeedback.map((fb) => (
                  <div
                    key={fb.id}
                    className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2 text-xs"
                  >
                    <div className="flex items-center justify-between gap-2 text-[10px] text-slate-400 mb-0.5">
                      <span className="font-semibold uppercase text-slate-500 dark:text-slate-400">
                        {fb.source}
                        {fb.reporter_label ? ` · ${fb.reporter_label}` : ''}
                      </span>
                      <span>{new Date(fb.created_at).toLocaleDateString()}</span>
                    </div>
                    <p className="font-medium text-slate-800 dark:text-slate-200 break-words">
                      {fb.summary}
                    </p>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Comments & Discussion */}
          <div
            ref={commentsSectionRef}
            className="border-t border-slate-200 dark:border-slate-700 pt-4 space-y-3"
          >
            <div className="flex items-center gap-1.5">
              <MessageSquare className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                Comments ({comments.length})
              </h3>
            </div>

            <div className="space-y-2">
              {loadingExtras ? (
                <p className="text-xs text-slate-400">Loading comments…</p>
              ) : comments.length === 0 ? (
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  No comments yet.
                </p>
              ) : (
                comments.map((c) => {
                  const isAuthor = c.author_id === currentUserId;
                  const canDeleteComment =
                    !c.is_deleted && (canManageBoard || isAuthor);
                  const isEditingThis = editingCommentId === c.id;
                  return (
                    <div
                      key={c.id}
                      className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                    >
                      <div className="flex items-center justify-between gap-2 mb-1">
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span className="text-[11px] font-semibold text-slate-800 dark:text-slate-200 truncate">
                            {c.author_display_name ?? 'Former member'}
                          </span>
                          {c.edited_at && !c.is_deleted && (
                            <span className="text-[10px] italic text-slate-400">
                              (edited)
                            </span>
                          )}
                        </div>
                        <div className="flex items-center gap-2 shrink-0">
                          <span className="text-[10px] text-slate-400">
                            {new Date(c.created_at).toLocaleString()}
                          </span>
                          {!c.is_deleted && isAuthor && !isEditingThis && (
                            <button
                              type="button"
                              onClick={() => {
                                setEditingCommentId(c.id);
                                setEditingCommentBody(c.body);
                              }}
                              title="Edit comment"
                              aria-label="Edit comment"
                              className="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                            >
                              <Pencil className="h-3 w-3" />
                            </button>
                          )}
                          {canDeleteComment && !isEditingThis && (
                            <ConfirmAction
                              compact
                              busy={deletingCommentId === c.id}
                              confirmLabel="Delete"
                              onConfirm={() => handleDeleteComment(c.id)}
                              triggerTitle="Delete comment"
                              triggerAriaLabel="Delete comment"
                              triggerClassName="text-slate-400 hover:text-red-500 disabled:opacity-40"
                              triggerLabel={<Trash2 className="h-3 w-3" />}
                            />
                          )}
                        </div>
                      </div>

                      {c.is_deleted ? (
                        <p className="text-xs italic text-slate-400 dark:text-slate-500">
                          [Message removed]
                        </p>
                      ) : isEditingThis ? (
                        <div className="space-y-1.5 mt-1">
                          <MentionTextarea
                            value={editingCommentBody}
                            onChange={setEditingCommentBody}
                            onSubmit={() => void handleSaveCommentEdit(c.id)}
                            board={board}
                            members={members}
                            teams={teams}
                            rows={2}
                            autoFocus
                            disabled={savingCommentEdit}
                          />
                          <div className="flex justify-end gap-2">
                            <button
                              type="button"
                              onClick={() => {
                                setEditingCommentId(null);
                                setEditingCommentBody('');
                              }}
                              className="text-[11px] text-slate-500 hover:text-slate-800 dark:text-slate-400"
                            >
                              Cancel
                            </button>
                            <button
                              type="button"
                              disabled={
                                savingCommentEdit || !editingCommentBody.trim()
                              }
                              onClick={() => void handleSaveCommentEdit(c.id)}
                              className="rounded bg-[#C59B27] dark:bg-[#D4AF37] px-2.5 py-0.5 text-[11px] font-semibold text-slate-950 disabled:opacity-50"
                            >
                              {savingCommentEdit ? 'Saving…' : 'Save'}
                            </button>
                          </div>
                        </div>
                      ) : (
                        <SafeMarkdown
                          text={c.body}
                          members={members}
                          teams={teams}
                        />
                      )}
                    </div>
                  );
                })
              )}
            </div>

            <form
              onSubmit={(e) => void handlePostComment(e)}
              className="space-y-2"
            >
              <MentionTextarea
                value={commentBody}
                onChange={setCommentBody}
                onSubmit={() => void handlePostComment()}
                board={board}
                members={members}
                teams={teams}
                rows={2}
                disabled={postingComment}
                ariaLabel="New comment"
                placeholder="Write a comment… type @ to mention a teammate or team"
              />
              <div className="flex items-center justify-between gap-2">
                <span className="text-[10px] text-slate-400">
                  Markdown &amp; @mentions supported · Ctrl/⌘+Enter to post
                </span>
                <button
                  type="submit"
                  disabled={postingComment || !commentBody.trim()}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] hover:border-[#C59B27] px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
                >
                  <Send className="h-3.5 w-3.5" />
                  {postingComment ? 'Posting…' : 'Post'}
                </button>
              </div>
            </form>
          </div>
        </div>

        {/* Sticky Footer */}
        <div className="shrink-0 flex flex-wrap items-center justify-between gap-2 border-t border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#232A33] px-5 sm:px-6 py-3.5">
          <div className="flex items-center gap-2">
            {onArchiveToggle && (
              <button
                type="button"
                disabled={actionBusy}
                onClick={() => void handleArchiveClick()}
                className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 text-xs font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27]/70 disabled:opacity-50 transition-colors"
              >
                {item.archived_at ? (
                  <>
                    <ArchiveRestore className="h-3.5 w-3.5" />
                    Unarchive
                  </>
                ) : (
                  <>
                    <Archive className="h-3.5 w-3.5" />
                    Archive
                  </>
                )}
              </button>
            )}

            {onDeleteItem && canDeleteCard && (
              <ConfirmAction
                busy={actionBusy}
                confirmLabel="Confirm Delete"
                onConfirm={handleDeleteClick}
                triggerClassName="inline-flex h-8 items-center gap-1.5 rounded-lg border border-red-300 dark:border-red-800/80 px-3 text-xs font-medium text-red-700 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50 transition-colors"
                triggerLabel={
                  <>
                    <Trash2 className="h-3.5 w-3.5" />
                    Delete
                  </>
                }
              />
            )}
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onClose}
              className="inline-flex h-8 items-center rounded-lg px-3.5 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-[#1E242B] transition-colors"
            >
              Close
            </button>
            {canManageBoard && (
              <button
                type="button"
                onClick={async () => {
                  try {
                    const name = window.prompt(
                      'Template name:',
                      item.title.slice(0, 80)
                    );
                    if (!name?.trim()) return;
                    await api.createCardTemplate(item.board_id, {
                      name: name.trim(),
                      item_type: item.item_type,
                      title_template: item.title,
                      description: item.description,
                      priority: item.priority,
                      default_column_id: item.column_id,
                      assignee_user_id: item.assignee_user_id,
                      assignee_team_id: item.assignee_team_id,
                      color: item.color,
                      story_points: item.story_points,
                      custom_fields: item.custom_fields,
                    });
                    onTemplatesChanged?.();
                    pushToast({
                      title: `Saved template "${name.trim()}"`,
                      tone: 'success',
                    });
                  } catch (err) {
                    setError(
                      err instanceof ApiError
                        ? err.message
                        : 'Failed to save template'
                    );
                  }
                }}
                className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 text-xs font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27] transition-colors"
              >
                <FilePlus2 className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                Save as Template
              </button>
            )}

            <button
              type="button"
              onClick={() => onOpenEdit(item)}
              className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-4 text-xs font-semibold text-slate-950 transition-colors"
            >
              <Pencil className="h-3.5 w-3.5" />
              Edit
            </button>
          </div>
        </div>
      </ModalShell>

      {/* Inline Image Lightbox Preview */}
      <ModalShell
        open={Boolean(lightboxAtt)}
        onRequestClose={() => setLightboxAtt(null)}
        zIndexClass="z-[60]"
        ariaLabel={lightboxAtt?.original_filename ?? 'Image preview'}
        panelClassName="w-full max-w-4xl overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl outline-none"
      >
        {lightboxAtt && (
          <>
            <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-4 py-3">
              <div className="min-w-0">
                <p className="truncate text-xs font-semibold text-slate-900 dark:text-slate-100">
                  {lightboxAtt.original_filename}
                </p>
                <p className="text-[10px] text-slate-400">
                  {formatBytes(lightboxAtt.size_bytes)}
                </p>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <a
                  href={api.attachmentDownloadUrl(lightboxAtt.id)}
                  download={lightboxAtt.original_filename}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-600 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27]"
                >
                  <Download className="h-3.5 w-3.5" />
                  Download
                </a>
                <ModalCloseButton onClick={() => setLightboxAtt(null)} />
              </div>
            </div>
            <div className="flex max-h-[80vh] items-center justify-center bg-slate-950/90 p-4">
              <img
                src={api.attachmentDownloadUrl(lightboxAtt.id)}
                alt={lightboxAtt.original_filename}
                className="max-h-[74vh] max-w-full rounded object-contain"
              />
            </div>
          </>
        )}
      </ModalShell>
    </>
  );
}
