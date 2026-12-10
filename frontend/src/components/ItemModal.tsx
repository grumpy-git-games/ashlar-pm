import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Archive,
  ArchiveRestore,
  ArrowUpRight,
  Bell,
  BellOff,
  CheckCircle2,
  Circle,
  Download,
  FileText,
  Inbox,
  Link2,
  ListChecks,
  MessageSquare,
  Paperclip,
  Pencil,
  Plus,
  Send,
  Trash2,
  Unlink,
  Upload,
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
  ItemType,
  ItemWatchersResponse,
  OrganizationItemType,
  OrgMember,
  OrgRole,
  Priority,
  Severity,
  Sprint,
  SubtasksResponse,
  TeamWithMembers,
} from '../types';
import { canUserManageBoard, resolveItemTypeMeta } from '../utils/itemMeta';
import {
  formatBytes,
  isImageContentType,
  SafeMarkdown,
} from '../utils/safeMarkdown';
import {
  MentionTextarea,
  resolveMentionsFromBody,
} from './MentionTextarea';

export interface ItemFormValues {
  column_id: string;
  sprint_id: string | null;
  parent_item_id: string | null;
  assignee_user_id: string | null;
  assignee_team_id: string | null;
  item_type: ItemType;
  title: string;
  description: string;
  priority: Priority;
  severity: Severity | '';
  build_version: string;
  story_points: number | null;
  deal_value_cents: number | null;
  deal_contact: string;
  due_date: string | null;
  custom_fields: Record<string, unknown>;
}

interface ItemModalProps {
  open: boolean;
  boardId: string;
  board?: Board | null;
  columns: Column[];
  boardItems: Item[];
  itemTypes: OrganizationItemType[];
  customFields: BoardCustomField[];
  defaultItemType?: string | null;
  sprints: Sprint[];
  members: OrgMember[];
  teams: TeamWithMembers[];
  currentUserId: string;
  currentUserRole: OrgRole;
  defaultSprintId?: string | null;
  initialColumnId?: string;
  editingItem: Item | null;
  onClose: () => void;
  onSelectItem: (item: Item) => void;
  onSubmit: (values: ItemFormValues) => Promise<void>;
  onArchiveToggle?: (item: Item) => Promise<void>;
  onDeleteItem?: (item: Item) => Promise<void>;
  onMutated?: () => Promise<void>;
}

export function ItemModal({
  open,
  boardId,
  board,
  columns,
  boardItems,
  itemTypes,
  customFields,
  defaultItemType,
  sprints,
  members,
  teams,
  currentUserId,
  currentUserRole,
  defaultSprintId,
  initialColumnId,
  editingItem,
  onClose,
  onSelectItem,
  onSubmit,
  onArchiveToggle,
  onDeleteItem,
  onMutated,
}: ItemModalProps) {
  const [columnId, setColumnId] = useState(
    initialColumnId ?? columns[0]?.id ?? ''
  );
  const [sprintId, setSprintId] = useState<string>('');
  const [parentItemId, setParentItemId] = useState<string>('');
  const [assigneeUserId, setAssigneeUserId] = useState<string>('');
  const [assigneeTeamId, setAssigneeTeamId] = useState<string>('');
  const [itemType, setItemType] = useState<ItemType>('task');
  const [title, setTitle] = useState('');
  const [description, setDescription] = useState('');
  const [priority, setPriority] = useState<Priority>('medium');
  const [severity, setSeverity] = useState<Severity | ''>('');
  const [buildVersion, setBuildVersion] = useState('');
  const [storyPointsInput, setStoryPointsInput] = useState('');
  const [dealValueDollars, setDealValueDollars] = useState('');
  const [dealContact, setDealContact] = useState('');
  const [dueDate, setDueDate] = useState('');
  const [customValues, setCustomValues] = useState<Record<string, unknown>>({});

  const [saving, setSaving] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Card depth state (comments, watchers, attachments, linked feedback, and subtasks when editing)
  const [comments, setComments] = useState<ItemComment[]>([]);
  const [watchersData, setWatchersData] = useState<ItemWatchersResponse | null>(null);
  const [watchBusy, setWatchBusy] = useState(false);
  const [attachments, setAttachments] = useState<AttachmentRecord[]>([]);
  const [uploadingAttachment, setUploadingAttachment] = useState(false);
  const [dragOverFiles, setDragOverFiles] = useState(false);
  const [deletingAttId, setDeletingAttId] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  const [linkedFeedback, setLinkedFeedback] = useState<FeedbackEntry[]>([]);
  const [subtasksData, setSubtasksData] = useState<SubtasksResponse | null>(null);
  const [loadingExtras, setLoadingExtras] = useState(false);
  const [commentBody, setCommentBody] = useState('');
  const [postingComment, setPostingComment] = useState(false);
  const [editingCommentId, setEditingCommentId] = useState<string | null>(null);
  const [editingCommentBody, setEditingCommentBody] = useState('');
  const [savingCommentEdit, setSavingCommentEdit] = useState(false);

  // Inline quick-add & link-existing subtask state
  const [newSubTitle, setNewSubTitle] = useState('');
  const [newSubUserId, setNewSubUserId] = useState('');
  const [newSubTeamId, setNewSubTeamId] = useState('');
  const [linkSubItemId, setLinkSubItemId] = useState('');
  const [subtaskBusy, setSubtaskBusy] = useState(false);

  const canManageBoard = useMemo(
    () =>
      board
        ? canUserManageBoard(board, teams, currentUserId, currentUserRole)
        : currentUserRole === 'owner' || currentUserRole === 'admin',
    [board, teams, currentUserId, currentUserRole]
  );

  const typeMeta = useMemo(
    () => resolveItemTypeMeta(itemType, itemTypes),
    [itemType, itemTypes]
  );

  const loadItemExtras = useCallback(async (itemId: string) => {
    setLoadingExtras(true);
    try {
      const [commentList, fbList, subRes, watchRes, attList] = await Promise.all([
        api.listItemComments(itemId),
        api.listItemFeedback(itemId),
        api.listItemSubtasks(itemId),
        api.listItemWatchers(itemId),
        api.listItemAttachments(itemId),
      ]);
      setComments(commentList);
      setLinkedFeedback(fbList);
      setSubtasksData(subRes);
      setWatchersData(watchRes);
      setAttachments(attList);
    } catch {
      setComments([]);
      setLinkedFeedback([]);
      setSubtasksData(null);
      setWatchersData(null);
      setAttachments([]);
    } finally {
      setLoadingExtras(false);
    }
  }, []);

  useEffect(() => {
    if (!open) return;
    setError(null);
    setConfirmDelete(false);
    setCommentBody('');
    setEditingCommentId(null);
    setEditingCommentBody('');
    setNewSubTitle('');
    setNewSubUserId('');
    setNewSubTeamId('');
    setLinkSubItemId('');
    if (editingItem) {
      setColumnId(editingItem.column_id);
      setSprintId(editingItem.sprint_id ?? '');
      setParentItemId(editingItem.parent_item_id ?? '');
      setAssigneeUserId(editingItem.assignee_user_id ?? '');
      setAssigneeTeamId(editingItem.assignee_team_id ?? '');
      setItemType(editingItem.item_type);
      setTitle(editingItem.title);
      setDescription(editingItem.description ?? '');
      setPriority(editingItem.priority);
      setSeverity(editingItem.severity ?? '');
      setBuildVersion(editingItem.build_version ?? '');
      setStoryPointsInput(
        editingItem.story_points !== null ? String(editingItem.story_points) : ''
      );
      setDealValueDollars(
        editingItem.deal_value_cents !== null
          ? String(editingItem.deal_value_cents / 100)
          : ''
      );
      setDealContact(editingItem.deal_contact ?? '');
      setDueDate(editingItem.due_date ?? '');
      setCustomValues({ ...(editingItem.custom_fields ?? {}) });
      void loadItemExtras(editingItem.id);
    } else {
      const fallbackType =
        defaultItemType || itemTypes[0]?.slug || 'task';
      setColumnId(initialColumnId ?? columns[0]?.id ?? '');
      setSprintId(defaultSprintId ?? '');
      setParentItemId('');
      setAssigneeUserId('');
      setAssigneeTeamId('');
      setItemType(fallbackType);
      setTitle('');
      setDescription('');
      setPriority('medium');
      setSeverity('');
      setBuildVersion('');
      setStoryPointsInput('');
      setDealValueDollars('');
      setDealContact('');
      setDueDate('');
      setCustomValues({});
      setComments([]);
      setLinkedFeedback([]);
      setSubtasksData(null);
      setWatchersData(null);
      setAttachments([]);
    }
  }, [
    open,
    editingItem,
    initialColumnId,
    columns,
    defaultSprintId,
    defaultItemType,
    itemTypes,
    loadItemExtras,
  ]);

  const parentCandidates = useMemo(
    () =>
      boardItems.filter(
        (i) => !i.archived_at && (!editingItem || i.id !== editingItem.id)
      ),
    [boardItems, editingItem]
  );

  const linkableSubtaskCandidates = useMemo(() => {
    if (!editingItem) return [];
    const linkedIds = new Set(
      (subtasksData?.subtasks ?? []).map((s) => s.id)
    );
    return boardItems.filter(
      (i) =>
        !i.archived_at &&
        i.id !== editingItem.id &&
        i.id !== editingItem.parent_item_id &&
        !linkedIds.has(i.id)
    );
  }, [boardItems, editingItem, subtasksData]);

  const linkedParentItem = useMemo(
    () =>
      parentItemId
        ? boardItems.find((i) => i.id === parentItemId) ?? null
        : null,
    [boardItems, parentItemId]
  );

  if (!open) return null;

  function buildValidatedCustomFields(): Record<string, unknown> | null {
    const out: Record<string, unknown> = {};
    for (const cf of customFields) {
      const raw = customValues[cf.field_key];
      if (cf.field_type === 'checkbox') {
        if (raw === true || raw === false) {
          out[cf.field_key] = raw;
        } else if (cf.required) {
          out[cf.field_key] = false;
        } else {
          out[cf.field_key] = null;
        }
        continue;
      }
      if (raw === undefined || raw === null || raw === '') {
        if (cf.required) {
          setError(`Custom field "${cf.label}" is required`);
          return null;
        }
        if (editingItem) {
          out[cf.field_key] = null;
        }
        continue;
      }
      if (cf.field_type === 'number') {
        const n = Number(raw);
        if (!Number.isFinite(n)) {
          setError(`Custom field "${cf.label}" must be a valid number`);
          return null;
        }
        out[cf.field_key] = n;
      } else {
        out[cf.field_key] = String(raw);
      }
    }
    return out;
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!title.trim()) {
      setError('Title is required');
      return;
    }

    let parsedPoints: number | null = null;
    if (typeMeta.show_story_points && storyPointsInput.trim() !== '') {
      const n = Number(storyPointsInput.trim());
      if (!Number.isInteger(n) || n < 0) {
        setError('Story points must be a non-negative integer');
        return;
      }
      parsedPoints = n;
    }

    let parsedDealCents: number | null = null;
    if (typeMeta.show_deal_fields && dealValueDollars.trim() !== '') {
      const dollars = Number(dealValueDollars.trim());
      if (!Number.isFinite(dollars) || dollars < 0) {
        setError('Deal value must be a non-negative amount');
        return;
      }
      parsedDealCents = Math.round(dollars * 100);
    }

    const preparedCustomFields = buildValidatedCustomFields();
    if (preparedCustomFields === null) {
      return;
    }

    const showContact =
      typeMeta.show_deal_fields || Boolean(typeMeta.contact_field_label);

    setSaving(true);
    setError(null);
    try {
      await onSubmit({
        column_id: columnId,
        sprint_id: sprintId || null,
        parent_item_id: parentItemId || null,
        assignee_user_id: assigneeUserId || null,
        assignee_team_id: assigneeTeamId || null,
        item_type: itemType,
        title: title.trim(),
        description: description.trim(),
        priority,
        severity: typeMeta.show_bug_fields ? severity : '',
        build_version:
          typeMeta.show_bug_fields || typeMeta.show_story_points
            ? buildVersion.trim()
            : '',
        story_points: typeMeta.show_story_points ? parsedPoints : null,
        deal_value_cents: typeMeta.show_deal_fields ? parsedDealCents : null,
        deal_contact: showContact ? dealContact.trim() : '',
        due_date: typeMeta.show_due_date ? dueDate || null : null,
        custom_fields: preparedCustomFields,
      });
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save card');
    } finally {
      setSaving(false);
    }
  }

  async function handleQuickAddSubtask(e: React.FormEvent) {
    e.preventDefault();
    if (!editingItem || !newSubTitle.trim()) return;
    setSubtaskBusy(true);
    setError(null);
    try {
      const subType =
        itemTypes.some((t) => t.slug === 'task')
          ? 'task'
          : itemTypes[0]?.slug ?? editingItem.item_type;
      await api.createItem(boardId, {
        parent_item_id: editingItem.id,
        item_type: subType,
        title: newSubTitle.trim(),
        priority: 'medium',
        assignee_user_id: newSubUserId || null,
        assignee_team_id: newSubTeamId || null,
      });
      setNewSubTitle('');
      setNewSubUserId('');
      setNewSubTeamId('');
      await Promise.all([
        loadItemExtras(editingItem.id),
        onMutated ? onMutated() : Promise.resolve(),
      ]);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to create subtask'
      );
    } finally {
      setSubtaskBusy(false);
    }
  }

  async function handleLinkExistingSubtask() {
    if (!editingItem || !linkSubItemId) return;
    setSubtaskBusy(true);
    setError(null);
    try {
      await api.updateItem(linkSubItemId, { parent_item_id: editingItem.id });
      setLinkSubItemId('');
      await Promise.all([
        loadItemExtras(editingItem.id),
        onMutated ? onMutated() : Promise.resolve(),
      ]);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to link subtask'
      );
    } finally {
      setSubtaskBusy(false);
    }
  }

  async function handleUnlinkSubtask(subtaskId: string) {
    if (!editingItem) return;
    setSubtaskBusy(true);
    setError(null);
    try {
      await api.updateItem(subtaskId, { parent_item_id: null });
      await Promise.all([
        loadItemExtras(editingItem.id),
        onMutated ? onMutated() : Promise.resolve(),
      ]);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to unlink subtask'
      );
    } finally {
      setSubtaskBusy(false);
    }
  }

  async function handleToggleWatch() {
    if (!editingItem || watchBusy) return;
    setWatchBusy(true);
    setError(null);
    try {
      if (watchersData?.is_watching) {
        await api.unwatchItem(editingItem.id);
        const refreshed = await api.listItemWatchers(editingItem.id);
        setWatchersData(refreshed);
      } else {
        const updated = await api.watchItem(editingItem.id);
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

  async function handleUploadFiles(files: FileList | File[] | null) {
    if (!editingItem || !files) return;
    const list = Array.from(files);
    if (list.length === 0) return;
    setUploadingAttachment(true);
    setError(null);
    try {
      for (const file of list) {
        const uploaded = await api.uploadItemAttachment(editingItem.id, file);
        setAttachments((prev) => [...prev, uploaded]);
      }
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to upload attachment'
      );
    } finally {
      setUploadingAttachment(false);
    }
  }

  async function handleDeleteAttachment(attId: string) {
    setDeletingAttId(attId);
    setError(null);
    try {
      await api.deleteAttachment(attId);
      setAttachments((prev) => prev.filter((a) => a.id !== attId));
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete attachment'
      );
    } finally {
      setDeletingAttId(null);
    }
  }

  async function handlePostComment(e?: React.FormEvent) {
    e?.preventDefault();
    if (!editingItem || !commentBody.trim()) return;
    setPostingComment(true);
    setError(null);
    try {
      const mentions = resolveMentionsFromBody(commentBody, members, teams);
      const created = await api.createItemComment(editingItem.id, {
        body: commentBody.trim(),
        ...mentions,
      });
      setComments((prev) => [...prev, created]);
      setCommentBody('');
      // Refresh watchers too because commenting auto-subscribes the author.
      const refreshedWatchers = await api
        .listItemWatchers(editingItem.id)
        .catch(() => null);
      if (refreshedWatchers) {
        setWatchersData(refreshedWatchers);
      }
      if (onMutated) {
        await onMutated();
      }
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
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to edit comment'
      );
    } finally {
      setSavingCommentEdit(false);
    }
  }

  async function handleDeleteComment(commentId: string) {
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
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete comment'
      );
    }
  }

  async function handleArchiveClick() {
    if (!editingItem || !onArchiveToggle) return;
    setActionBusy(true);
    setError(null);
    try {
      await onArchiveToggle(editingItem);
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to update card');
    } finally {
      setActionBusy(false);
    }
  }

  async function handleDeleteClick() {
    if (!editingItem || !onDeleteItem) return;
    setActionBusy(true);
    setError(null);
    try {
      await onDeleteItem(editingItem);
      onClose();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to delete card');
    } finally {
      setActionBusy(false);
    }
  }

  const subtaskTotal = subtasksData?.subtask_total ?? 0;
  const subtaskDone = subtasksData?.subtask_done ?? 0;
  const subtaskPct =
    subtaskTotal === 0 ? 0 : Math.round((subtaskDone / subtaskTotal) * 100);
  const showContactInput =
    typeMeta.show_deal_fields || Boolean(typeMeta.contact_field_label);

  return (
    <div className="fixed inset-0 z-40 flex justify-end bg-black/55">
      <div className="flex h-full w-full max-w-2xl flex-col border-l border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-6 py-4">
          <div className="flex items-center gap-2 min-w-0">
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              {editingItem ? 'Card Details' : 'New Card'}
            </h2>
            {editingItem?.archived_at && (
              <span className="rounded-full bg-slate-200 dark:bg-slate-700 px-2 py-0.5 text-[10px] font-semibold text-slate-600 dark:text-slate-300">
                Archived
              </span>
            )}
          </div>
          <div className="flex items-center gap-2 shrink-0">
            {editingItem && (
              <button
                type="button"
                disabled={watchBusy}
                onClick={() => void handleToggleWatch()}
                title={
                  watchersData?.is_watching
                    ? 'Stop watching card comments'
                    : 'Watch card for comment notifications'
                }
                className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors disabled:opacity-50 ${
                  watchersData?.is_watching
                    ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37]'
                    : 'border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] text-slate-600 dark:text-slate-300 hover:border-[#C59B27]'
                }`}
              >
                {watchersData?.is_watching ? (
                  <>
                    <Bell className="h-3.5 w-3.5" />
                    <span>
                      Watching ({watchersData.watchers.length})
                    </span>
                  </>
                ) : (
                  <>
                    <BellOff className="h-3.5 w-3.5" />
                    <span>
                      Watch ({watchersData?.watchers.length ?? 0})
                    </span>
                  </>
                )}
              </button>
            )}
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 dark:hover:bg-[#1E242B] dark:hover:text-slate-200"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto px-6 py-5 space-y-6">
          <form id="card-detail-form" onSubmit={handleSubmit} className="space-y-4">
            <div>
              <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                Title
              </label>
              <input
                type="text"
                required
                autoFocus={!editingItem}
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                placeholder="Card title"
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              />
            </div>

            <div className="grid grid-cols-2 sm:grid-cols-3 gap-3">
              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Type
                </label>
                <select
                  value={itemType}
                  onChange={(e) => setItemType(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                >
                  {itemTypes.length > 0 ? (
                    itemTypes.map((t) => (
                      <option key={t.slug} value={t.slug}>
                        {t.label}
                      </option>
                    ))
                  ) : (
                    <>
                      <option value="task">Task</option>
                      <option value="bug">Bug</option>
                      <option value="deal">Deal</option>
                    </>
                  )}
                </select>
              </div>

              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Priority
                </label>
                <select
                  value={priority}
                  onChange={(e) => setPriority(e.target.value as Priority)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                >
                  <option value="low">Low</option>
                  <option value="medium">Medium</option>
                  <option value="high">High</option>
                  <option value="critical">Critical</option>
                </select>
              </div>

              {!editingItem ? (
                <div className="col-span-2 sm:col-span-1">
                  <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                    Column
                  </label>
                  <select
                    value={columnId}
                    onChange={(e) => setColumnId(e.target.value)}
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    {columns.map((col) => (
                      <option key={col.id} value={col.id}>
                        {col.name}
                      </option>
                    ))}
                  </select>
                </div>
              ) : (
                typeMeta.show_due_date && (
                  <div className="col-span-2 sm:col-span-1">
                    <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                      Due Date
                    </label>
                    <input
                      type="date"
                      value={dueDate}
                      onChange={(e) => setDueDate(e.target.value)}
                      className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                  </div>
                )
              )}
            </div>

            {!editingItem && typeMeta.show_due_date && (
              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Due Date (optional)
                </label>
                <input
                  type="date"
                  value={dueDate}
                  onChange={(e) => setDueDate(e.target.value)}
                  className="w-full sm:w-56 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                />
              </div>
            )}

            {/* Parent Card link */}
            {parentCandidates.length > 0 && (
              <div>
                <div className="flex items-center justify-between mb-1">
                  <label className="block text-xs font-medium text-slate-700 dark:text-slate-300">
                    Parent Card (optional — makes this card a linked subtask)
                  </label>
                  {linkedParentItem && (
                    <button
                      type="button"
                      onClick={() => onSelectItem(linkedParentItem)}
                      className="inline-flex items-center gap-0.5 text-[11px] font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                    >
                      Open Parent
                      <ArrowUpRight className="h-3 w-3" />
                    </button>
                  )}
                </div>
                <select
                  value={parentItemId}
                  onChange={(e) => setParentItemId(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                >
                  <option value="">None (top-level card)</option>
                  {parentCandidates.map((cand) => (
                    <option key={cand.id} value={cand.id}>
                      {cand.title}
                    </option>
                  ))}
                </select>
              </div>
            )}

            {/* Flexible Team & Individual Assignment */}
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Assigned Team
                </label>
                <select
                  value={assigneeTeamId}
                  onChange={(e) => setAssigneeTeamId(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                >
                  <option value="">No team</option>
                  {teams.map((t) => (
                    <option key={t.id} value={t.id}>
                      {t.name}
                    </option>
                  ))}
                </select>
              </div>

              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Assigned Individual
                </label>
                <select
                  value={assigneeUserId}
                  onChange={(e) => setAssigneeUserId(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                >
                  <option value="">Unassigned (Team Triage if team set)</option>
                  {members.map((m) => (
                    <option key={m.user_id} value={m.user_id}>
                      {m.display_name} ({m.email})
                    </option>
                  ))}
                </select>
              </div>
            </div>

            {sprints.length > 0 && (
              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Sprint
                </label>
                <select
                  value={sprintId}
                  onChange={(e) => setSprintId(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                >
                  <option value="">No sprint (Backlog)</option>
                  {sprints.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name} ({s.status})
                    </option>
                  ))}
                </select>
              </div>
            )}

            {/* Dynamic Deal / Contact fields */}
            {showContactInput && (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                {typeMeta.show_deal_fields && (
                  <div>
                    <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                      Value / Comp (USD)
                    </label>
                    <input
                      type="number"
                      min={0}
                      step="0.01"
                      value={dealValueDollars}
                      onChange={(e) => setDealValueDollars(e.target.value)}
                      placeholder="25000"
                      className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                  </div>
                )}

                <div className={typeMeta.show_deal_fields ? '' : 'sm:col-span-2'}>
                  <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                    {typeMeta.contact_field_label ?? 'Contact'}
                  </label>
                  <input
                    type="text"
                    value={dealContact}
                    onChange={(e) => setDealContact(e.target.value)}
                    placeholder="name@example.org"
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  />
                </div>
              </div>
            )}

            {/* Dynamic Engineering / Bug fields */}
            {(typeMeta.show_story_points || typeMeta.show_bug_fields) && (
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                {typeMeta.show_story_points && (
                  <div>
                    <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                      Story Points
                    </label>
                    <input
                      type="number"
                      min={0}
                      step={1}
                      value={storyPointsInput}
                      onChange={(e) => setStoryPointsInput(e.target.value)}
                      placeholder="3"
                      className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                  </div>
                )}

                {typeMeta.show_bug_fields && (
                  <div>
                    <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                      Severity
                    </label>
                    <select
                      value={severity}
                      onChange={(e) =>
                        setSeverity(e.target.value as Severity | '')
                      }
                      className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    >
                      <option value="">None</option>
                      <option value="cosmetic">Cosmetic</option>
                      <option value="minor">Minor</option>
                      <option value="major">Major</option>
                      <option value="blocker">Blocker</option>
                    </select>
                  </div>
                )}

                <div
                  className={
                    typeMeta.show_bug_fields && typeMeta.show_story_points
                      ? ''
                      : 'sm:col-span-2'
                  }
                >
                  <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                    Build / Release tag
                  </label>
                  <input
                    type="text"
                    value={buildVersion}
                    onChange={(e) => setBuildVersion(e.target.value)}
                    placeholder="v0.4.2-alpha"
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  />
                </div>
              </div>
            )}

            {/* Per-Board Custom Fields */}
            {customFields.length > 0 && (
              <div className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-3">
                <p className="text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  Board Fields
                </p>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  {customFields.map((cf) => {
                    const val = customValues[cf.field_key];
                    return (
                      <div key={cf.id}>
                        <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                          {cf.label}
                          {cf.required && (
                            <span className="ml-0.5 text-rose-500">*</span>
                          )}
                        </label>
                        {cf.field_type === 'select' ? (
                          <select
                            required={cf.required}
                            value={typeof val === 'string' ? val : ''}
                            onChange={(e) =>
                              setCustomValues((prev) => ({
                                ...prev,
                                [cf.field_key]: e.target.value,
                              }))
                            }
                            className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                          >
                            <option value="">—</option>
                            {cf.options.map((opt) => (
                              <option key={opt} value={opt}>
                                {opt}
                              </option>
                            ))}
                          </select>
                        ) : cf.field_type === 'checkbox' ? (
                          <label className="inline-flex items-center gap-2 text-xs text-slate-700 dark:text-slate-200 py-1 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={val === true}
                              onChange={(e) =>
                                setCustomValues((prev) => ({
                                  ...prev,
                                  [cf.field_key]: e.target.checked,
                                }))
                              }
                              className="h-4 w-4 rounded accent-[#C59B27]"
                            />
                            <span>{val === true ? 'Yes' : 'No'}</span>
                          </label>
                        ) : cf.field_type === 'date' ? (
                          <input
                            type="date"
                            required={cf.required}
                            value={typeof val === 'string' ? val : ''}
                            onChange={(e) =>
                              setCustomValues((prev) => ({
                                ...prev,
                                [cf.field_key]: e.target.value,
                              }))
                            }
                            className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                          />
                        ) : cf.field_type === 'number' ? (
                          <input
                            type="number"
                            step="any"
                            required={cf.required}
                            value={
                              val !== undefined && val !== null ? String(val) : ''
                            }
                            onChange={(e) =>
                              setCustomValues((prev) => ({
                                ...prev,
                                [cf.field_key]: e.target.value,
                              }))
                            }
                            className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                          />
                        ) : (
                          <input
                            type="text"
                            maxLength={500}
                            required={cf.required}
                            value={typeof val === 'string' ? val : ''}
                            onChange={(e) =>
                              setCustomValues((prev) => ({
                                ...prev,
                                [cf.field_key]: e.target.value,
                              }))
                            }
                            className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                          />
                        )}
                      </div>
                    );
                  })}
                </div>
              </div>
            )}

            <div>
              <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                Description
              </label>
              <textarea
                rows={3}
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder="Notes, steps to reproduce, or checklist details…"
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              />
            </div>

            {error && (
              <p className="rounded-lg bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300">
                {error}
              </p>
            )}
          </form>

          {/* Linked Subtasks Section */}
          {editingItem && (
            <div className="border-t border-slate-200 dark:border-slate-700 pt-5 space-y-3">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5">
                  <ListChecks className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    Subtasks ({subtaskDone}/{subtaskTotal} done)
                  </h3>
                </div>
                {subtaskTotal > 0 && (
                  <span className="text-[11px] font-mono text-slate-500 dark:text-slate-400">
                    {subtaskPct}%
                  </span>
                )}
              </div>

              {subtaskTotal > 0 && (
                <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700/80">
                  <div
                    className="h-full rounded-full bg-emerald-500 transition-all duration-300"
                    style={{ width: `${subtaskPct}%` }}
                  />
                </div>
              )}

              {loadingExtras ? (
                <p className="text-xs text-slate-400">Loading subtasks…</p>
              ) : (subtasksData?.subtasks ?? []).length === 0 ? (
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  No linked subtasks yet. Add one below or link an existing card on this board.
                </p>
              ) : (
                <div className="space-y-1.5">
                  {subtasksData!.subtasks.map((sub) => {
                    const targetItem = boardItems.find((i) => i.id === sub.id);
                    return (
                      <div
                        key={sub.id}
                        className="flex items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                      >
                        <div className="flex items-center gap-2 min-w-0">
                          {sub.is_done_column ? (
                            <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
                          ) : (
                            <Circle className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                          )}
                          <div className="min-w-0">
                            <button
                              type="button"
                              onClick={() => {
                                if (targetItem) onSelectItem(targetItem);
                              }}
                              className={`text-left text-xs font-medium hover:underline truncate block ${
                                sub.is_done_column
                                  ? 'line-through text-slate-500 dark:text-slate-400'
                                  : 'text-slate-900 dark:text-slate-100'
                              }`}
                            >
                              {sub.title}
                            </button>
                            <div className="flex flex-wrap items-center gap-1.5 text-[10px] text-slate-500 dark:text-slate-400">
                              <span className="rounded bg-slate-200/80 dark:bg-[#2A323D] px-1.5 py-0.5 font-medium">
                                {sub.column_name}
                              </span>
                              {sub.assignee_team_name && (
                                <span>{sub.assignee_team_name}</span>
                              )}
                              {sub.assignee_display_name ? (
                                <span>· {sub.assignee_display_name}</span>
                              ) : (
                                sub.assignee_team_name && (
                                  <span className="text-[#8c6b12] dark:text-[#D4AF37] font-medium">
                                    · Needs Assignee
                                  </span>
                                )
                              )}
                              {sub.due_date && (
                                <span className="font-mono">
                                  · {sub.due_date}
                                </span>
                              )}
                            </div>
                          </div>
                        </div>

                        <button
                          type="button"
                          disabled={subtaskBusy}
                          title="Unlink from parent"
                          onClick={() => void handleUnlinkSubtask(sub.id)}
                          className="rounded p-1 text-slate-400 hover:text-red-500 shrink-0"
                        >
                          <Unlink className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}

              {/* Quick-add subtask */}
              <form
                onSubmit={handleQuickAddSubtask}
                className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-2.5 space-y-2"
              >
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={newSubTitle}
                    onChange={(e) => setNewSubTitle(e.target.value)}
                    placeholder="Quick-add a linked subtask…"
                    className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  />
                  <button
                    type="submit"
                    disabled={subtaskBusy || !newSubTitle.trim()}
                    className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-2.5 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-50"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    Add
                  </button>
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                  <select
                    value={newSubTeamId}
                    onChange={(e) => setNewSubTeamId(e.target.value)}
                    className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    <option value="">Subtask team (optional)</option>
                    {teams.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.name}
                      </option>
                    ))}
                  </select>
                  <select
                    value={newSubUserId}
                    onChange={(e) => setNewSubUserId(e.target.value)}
                    className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    <option value="">Subtask assignee (optional)</option>
                    {members.map((m) => (
                      <option key={m.user_id} value={m.user_id}>
                        {m.display_name}
                      </option>
                    ))}
                  </select>
                </div>
              </form>

              {/* Link existing board card as subtask */}
              {linkableSubtaskCandidates.length > 0 && (
                <div className="flex items-center gap-2">
                  <select
                    value={linkSubItemId}
                    onChange={(e) => setLinkSubItemId(e.target.value)}
                    className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    <option value="">Link existing board card as subtask…</option>
                    {linkableSubtaskCandidates.map((cand) => (
                      <option key={cand.id} value={cand.id}>
                        {cand.title}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    disabled={subtaskBusy || !linkSubItemId}
                    onClick={() => void handleLinkExistingSubtask()}
                    className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] hover:border-[#C59B27] px-2.5 py-1.5 text-[11px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
                  >
                    <Link2 className="h-3 w-3" />
                    Link
                  </button>
                </div>
              )}
            </div>
          )}

          {/* Linked Feedback Reports */}
          {editingItem && (
            <div className="border-t border-slate-200 dark:border-slate-700 pt-5 space-y-2.5">
              <div className="flex items-center gap-1.5">
                <Inbox className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  Linked Feedback Reports ({linkedFeedback.length})
                </h3>
              </div>

              {loadingExtras ? (
                <p className="text-xs text-slate-400">Loading feedback…</p>
              ) : linkedFeedback.length === 0 ? (
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  No player or customer feedback entries linked to this card yet.
                </p>
              ) : (
                <div className="space-y-2">
                  {linkedFeedback.map((fb) => (
                    <div
                      key={fb.id}
                      className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                    >
                      <div className="flex items-center justify-between gap-2 text-[10px] text-slate-500 dark:text-slate-400 mb-0.5">
                        <span className="font-semibold uppercase">
                          {fb.source}
                          {fb.reporter_label ? ` · ${fb.reporter_label}` : ''}
                        </span>
                        <span>{new Date(fb.created_at).toLocaleDateString()}</span>
                      </div>
                      <p className="text-xs font-medium text-slate-900 dark:text-slate-100">
                        {fb.summary}
                      </p>
                      {fb.details && (
                        <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
                          {fb.details}
                        </p>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* Self-Hosted Attachments */}
          {editingItem && (
            <div className="border-t border-slate-200 dark:border-slate-700 pt-5 space-y-3">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5">
                  <Paperclip className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    Attachments ({attachments.length})
                  </h3>
                </div>
                <input
                  ref={fileInputRef}
                  type="file"
                  multiple
                  accept="image/png,image/jpeg,image/webp,image/gif,application/pdf,text/plain,text/csv,application/json,application/zip,.png,.jpg,.jpeg,.webp,.gif,.pdf,.txt,.csv,.json,.zip"
                  className="hidden"
                  onChange={(e) => {
                    void handleUploadFiles(e.target.files);
                    e.target.value = '';
                  }}
                />
                <button
                  type="button"
                  disabled={uploadingAttachment}
                  onClick={() => fileInputRef.current?.click()}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] hover:border-[#C59B27] px-2.5 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
                >
                  <Upload className="h-3 w-3" />
                  {uploadingAttachment ? 'Uploading…' : 'Upload File'}
                </button>
              </div>

              <div
                onDragOver={(e) => {
                  e.preventDefault();
                  setDragOverFiles(true);
                }}
                onDragLeave={() => setDragOverFiles(false)}
                onDrop={(e) => {
                  e.preventDefault();
                  setDragOverFiles(false);
                  void handleUploadFiles(e.dataTransfer.files);
                }}
                className={`rounded-lg border border-dashed px-3 py-2.5 text-center text-[11px] transition-colors ${
                  dragOverFiles
                    ? 'border-[#C59B27] bg-[#C59B27]/10 text-[#8c6b12] dark:text-[#D4AF37]'
                    : 'border-slate-300 dark:border-slate-700 text-slate-500 dark:text-slate-400'
                }`}
              >
                Drop screenshots, PDFs, or logs here (PNG, JPG, WebP, GIF, PDF, TXT, CSV, JSON, ZIP)
              </div>

              {attachments.length > 0 && (
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                  {attachments.map((att) => {
                    const isImg = isImageContentType(att.content_type);
                    const dlUrl = api.attachmentDownloadUrl(att.id);
                    const canDeleteAtt =
                      canManageBoard || att.uploaded_by === currentUserId;
                    return (
                      <div
                        key={att.id}
                        className="flex items-center gap-2.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-2"
                      >
                        {isImg ? (
                          <a
                            href={dlUrl}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="block h-11 w-11 shrink-0 overflow-hidden rounded border border-slate-200 dark:border-slate-700"
                          >
                            <img
                              src={dlUrl}
                              alt={att.original_filename}
                              className="h-full w-full object-cover"
                            />
                          </a>
                        ) : (
                          <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded bg-slate-200/80 dark:bg-[#2A323D] text-slate-600 dark:text-slate-300">
                            <FileText className="h-4 w-4" />
                          </span>
                        )}

                        <div className="min-w-0 flex-1">
                          <a
                            href={dlUrl}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="block truncate text-xs font-medium text-slate-800 dark:text-slate-100 hover:underline"
                          >
                            {att.original_filename}
                          </a>
                          <p className="text-[10px] text-slate-400 truncate">
                            {formatBytes(att.size_bytes)}
                            {att.uploaded_by_display_name
                              ? ` · ${att.uploaded_by_display_name}`
                              : ''}
                          </p>
                        </div>

                        <div className="flex items-center gap-1 shrink-0">
                          <a
                            href={dlUrl}
                            download={att.original_filename}
                            title="Download"
                            className="rounded p-1 text-slate-400 hover:text-[#8c6b12] dark:hover:text-[#D4AF37]"
                          >
                            <Download className="h-3.5 w-3.5" />
                          </a>
                          {canDeleteAtt && (
                            <button
                              type="button"
                              disabled={deletingAttId === att.id}
                              onClick={() => void handleDeleteAttachment(att.id)}
                              title="Remove attachment"
                              className="rounded p-1 text-slate-400 hover:text-red-500 disabled:opacity-40"
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </button>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          {/* Comments Thread */}
          {editingItem && (
            <div className="border-t border-slate-200 dark:border-slate-700 pt-5 space-y-3">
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
                    const canDelete =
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
                                className="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                              >
                                <Pencil className="h-3 w-3" />
                              </button>
                            )}
                            {canDelete && !isEditingThis && (
                              <button
                                type="button"
                                onClick={() => void handleDeleteComment(c.id)}
                                title="Delete comment"
                                className="text-slate-400 hover:text-red-500"
                              >
                                <Trash2 className="h-3 w-3" />
                              </button>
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
                                  savingCommentEdit ||
                                  !editingCommentBody.trim()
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

              <form onSubmit={(e) => void handlePostComment(e)} className="space-y-2">
                <MentionTextarea
                  value={commentBody}
                  onChange={setCommentBody}
                  onSubmit={() => void handlePostComment()}
                  board={board}
                  members={members}
                  teams={teams}
                  rows={2}
                  disabled={postingComment}
                  placeholder="Write a comment… type @ to mention a teammate or team"
                />
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[10px] text-slate-400">
                    Markdown &amp; @mentions supported · Enter to post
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
          )}
        </div>

        {/* Sticky Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#232A33] px-6 py-3.5">
          <div className="flex items-center gap-2">
            {editingItem && onArchiveToggle && (
              <button
                type="button"
                disabled={actionBusy}
                onClick={() => void handleArchiveClick()}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-600 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-[#1E242B] disabled:opacity-50"
              >
                {editingItem.archived_at ? (
                  <>
                    <ArchiveRestore className="h-3.5 w-3.5" />
                    Restore
                  </>
                ) : (
                  <>
                    <Archive className="h-3.5 w-3.5" />
                    Archive
                  </>
                )}
              </button>
            )}

            {editingItem && onDeleteItem && !confirmDelete && (
              <button
                type="button"
                disabled={actionBusy}
                onClick={() => setConfirmDelete(true)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-red-300 dark:border-red-800/80 px-3 py-1.5 text-xs font-medium text-red-700 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50"
              >
                <Trash2 className="h-3.5 w-3.5" />
                Delete
              </button>
            )}

            {editingItem && onDeleteItem && confirmDelete && (
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  disabled={actionBusy}
                  onClick={() => void handleDeleteClick()}
                  className="rounded-lg bg-red-600 hover:bg-red-700 px-3 py-1.5 text-xs font-semibold text-white disabled:opacity-50"
                >
                  Confirm Delete
                </button>
                <button
                  type="button"
                  onClick={() => setConfirmDelete(false)}
                  className="rounded-lg px-2 py-1.5 text-xs text-slate-500 hover:text-slate-800 dark:text-slate-400"
                >
                  Cancel
                </button>
              </div>
            )}
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg px-3.5 py-2 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-[#1E242B]"
            >
              Cancel
            </button>
            <button
              type="submit"
              form="card-detail-form"
              disabled={saving}
              className="rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-4 py-2 text-xs font-semibold text-slate-950 disabled:opacity-60"
            >
              {saving ? 'Saving…' : editingItem ? 'Save changes' : 'Create card'}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
