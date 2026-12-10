import { useCallback, useEffect, useState } from 'react';
import {
  Archive,
  ArchiveRestore,
  Inbox,
  MessageSquare,
  Send,
  Trash2,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  Column,
  FeedbackEntry,
  Item,
  ItemComment,
  ItemType,
  OrgMember,
  OrgRole,
  Priority,
  Severity,
  Sprint,
  TeamWithMembers,
} from '../types';

export interface ItemFormValues {
  column_id: string;
  sprint_id: string | null;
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
}

interface ItemModalProps {
  open: boolean;
  columns: Column[];
  sprints: Sprint[];
  members: OrgMember[];
  teams: TeamWithMembers[];
  currentUserId: string;
  currentUserRole: OrgRole;
  defaultSprintId?: string | null;
  initialColumnId?: string;
  editingItem: Item | null;
  onClose: () => void;
  onSubmit: (values: ItemFormValues) => Promise<void>;
  onArchiveToggle?: (item: Item) => Promise<void>;
  onDeleteItem?: (item: Item) => Promise<void>;
  onCommentMutated?: () => Promise<void>;
}

export function ItemModal({
  open,
  columns,
  sprints,
  members,
  teams,
  currentUserId,
  currentUserRole,
  defaultSprintId,
  initialColumnId,
  editingItem,
  onClose,
  onSubmit,
  onArchiveToggle,
  onDeleteItem,
  onCommentMutated,
}: ItemModalProps) {
  const [columnId, setColumnId] = useState(
    initialColumnId ?? columns[0]?.id ?? ''
  );
  const [sprintId, setSprintId] = useState<string>('');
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
  const [saving, setSaving] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Card depth state (comments + linked feedback when editing)
  const [comments, setComments] = useState<ItemComment[]>([]);
  const [linkedFeedback, setLinkedFeedback] = useState<FeedbackEntry[]>([]);
  const [loadingExtras, setLoadingExtras] = useState(false);
  const [commentBody, setCommentBody] = useState('');
  const [postingComment, setPostingComment] = useState(false);

  const isOrgAdmin =
    currentUserRole === 'owner' || currentUserRole === 'admin';

  const loadItemExtras = useCallback(async (itemId: string) => {
    setLoadingExtras(true);
    try {
      const [commentList, fbList] = await Promise.all([
        api.listItemComments(itemId),
        api.listItemFeedback(itemId),
      ]);
      setComments(commentList);
      setLinkedFeedback(fbList);
    } catch {
      setComments([]);
      setLinkedFeedback([]);
    } finally {
      setLoadingExtras(false);
    }
  }, []);

  useEffect(() => {
    if (!open) return;
    setError(null);
    setConfirmDelete(false);
    setCommentBody('');
    if (editingItem) {
      setColumnId(editingItem.column_id);
      setSprintId(editingItem.sprint_id ?? '');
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
      void loadItemExtras(editingItem.id);
    } else {
      setColumnId(initialColumnId ?? columns[0]?.id ?? '');
      setSprintId(defaultSprintId ?? '');
      setAssigneeUserId('');
      setAssigneeTeamId('');
      setItemType('task');
      setTitle('');
      setDescription('');
      setPriority('medium');
      setSeverity('');
      setBuildVersion('');
      setStoryPointsInput('');
      setDealValueDollars('');
      setDealContact('');
      setComments([]);
      setLinkedFeedback([]);
    }
  }, [
    open,
    editingItem,
    initialColumnId,
    columns,
    defaultSprintId,
    loadItemExtras,
  ]);

  if (!open) return null;

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!title.trim()) {
      setError('Title is required');
      return;
    }

    let parsedPoints: number | null = null;
    if (itemType !== 'deal' && storyPointsInput.trim() !== '') {
      const n = Number(storyPointsInput.trim());
      if (!Number.isInteger(n) || n < 0) {
        setError('Story points must be a non-negative integer');
        return;
      }
      parsedPoints = n;
    }

    let parsedDealCents: number | null = null;
    if (itemType === 'deal' && dealValueDollars.trim() !== '') {
      const dollars = Number(dealValueDollars.trim());
      if (!Number.isFinite(dollars) || dollars < 0) {
        setError('Deal value must be a non-negative amount');
        return;
      }
      parsedDealCents = Math.round(dollars * 100);
    }

    setSaving(true);
    setError(null);
    try {
      await onSubmit({
        column_id: columnId,
        sprint_id: sprintId || null,
        assignee_user_id: assigneeUserId || null,
        assignee_team_id: assigneeTeamId || null,
        item_type: itemType,
        title: title.trim(),
        description: description.trim(),
        priority,
        severity: itemType === 'bug' ? severity : '',
        build_version: itemType === 'deal' ? '' : buildVersion.trim(),
        story_points: itemType === 'deal' ? null : parsedPoints,
        deal_value_cents: itemType === 'deal' ? parsedDealCents : null,
        deal_contact: itemType === 'deal' ? dealContact.trim() : '',
      });
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save card');
    } finally {
      setSaving(false);
    }
  }

  async function handlePostComment(e: React.FormEvent) {
    e.preventDefault();
    if (!editingItem || !commentBody.trim()) return;
    setPostingComment(true);
    setError(null);
    try {
      const created = await api.createItemComment(
        editingItem.id,
        commentBody.trim()
      );
      setComments((prev) => [...prev, created]);
      setCommentBody('');
      if (onCommentMutated) {
        await onCommentMutated();
      }
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to add comment');
    } finally {
      setPostingComment(false);
    }
  }

  async function handleDeleteComment(commentId: string) {
    setError(null);
    try {
      await api.deleteComment(commentId);
      setComments((prev) => prev.filter((c) => c.id !== commentId));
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

  return (
    <div className="fixed inset-0 z-40 flex justify-end bg-black/55">
      <div className="flex h-full w-full max-w-2xl flex-col border-l border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-6 py-4">
          <div className="flex items-center gap-2">
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              {editingItem ? 'Card Details' : 'New Card'}
            </h2>
            {editingItem?.archived_at && (
              <span className="rounded-full bg-slate-200 dark:bg-slate-700 px-2 py-0.5 text-[10px] font-semibold text-slate-600 dark:text-slate-300">
                Archived
              </span>
            )}
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 dark:hover:bg-[#1E242B] dark:hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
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
                placeholder="Fix crash when loading saved game"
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
                  onChange={(e) => setItemType(e.target.value as ItemType)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                >
                  <option value="task">Task</option>
                  <option value="bug">Bug</option>
                  <option value="deal">Deal</option>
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

              {!editingItem && (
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
              )}
            </div>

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

            {itemType === 'deal' ? (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div>
                  <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                    Deal Value (USD)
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

                <div>
                  <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                    Deal Contact
                  </label>
                  <input
                    type="text"
                    value={dealContact}
                    onChange={(e) => setDealContact(e.target.value)}
                    placeholder="claire.cho@lanternlight.example"
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  />
                </div>
              </div>
            ) : (
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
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

                {itemType === 'bug' && (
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

                <div className={itemType === 'bug' ? '' : 'sm:col-span-2'}>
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

            <div>
              <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                Description
              </label>
              <textarea
                rows={3}
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder="Steps to reproduce or acceptance criteria…"
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              />
            </div>

            {error && (
              <p className="rounded-lg bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300">
                {error}
              </p>
            )}
          </form>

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
                    const canDelete =
                      isOrgAdmin || c.author_id === currentUserId;
                    return (
                      <div
                        key={c.id}
                        className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                      >
                        <div className="flex items-center justify-between gap-2 mb-1">
                          <span className="text-[11px] font-semibold text-slate-800 dark:text-slate-200">
                            {c.author_display_name ?? 'Former member'}
                          </span>
                          <div className="flex items-center gap-2">
                            <span className="text-[10px] text-slate-400">
                              {new Date(c.created_at).toLocaleString()}
                            </span>
                            {canDelete && (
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
                        <p className="text-xs text-slate-700 dark:text-slate-300 whitespace-pre-wrap">
                          {c.body}
                        </p>
                      </div>
                    );
                  })
                )}
              </div>

              <form onSubmit={handlePostComment} className="flex gap-2">
                <input
                  type="text"
                  maxLength={4000}
                  value={commentBody}
                  onChange={(e) => setCommentBody(e.target.value)}
                  placeholder="Write a comment…"
                  className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                />
                <button
                  type="submit"
                  disabled={postingComment || !commentBody.trim()}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] hover:border-[#C59B27] px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
                >
                  <Send className="h-3.5 w-3.5" />
                  Post
                </button>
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
