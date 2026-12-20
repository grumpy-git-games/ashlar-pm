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
  Eye,
  FileText,
  Inbox,
  Link2,
  ListChecks,
  MessageSquare,
  Paperclip,
  Pencil,
  Plus,
  RefreshCw,
  Send,
  Trash2,
  Unlink,
  Upload,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  AccentColor,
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
import {
  canUserDeleteItem,
  canUserManageBoard,
  resolveItemTypeMeta,
} from '../utils/itemMeta';
import {
  formatBytes,
  isImageContentType,
  SafeMarkdown,
} from '../utils/safeMarkdown';
import { AccentColorPicker } from './AccentColorPicker';
import { ConfirmAction } from './ConfirmAction';
import { ItemDependenciesPanel } from './ItemDependenciesPanel';
import {
  filterBoardMentionAudience,
  MentionTextarea,
  resolveMentionsFromBody,
} from './MentionTextarea';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { useToast } from './ToastProvider';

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
  color: AccentColor | null;
  custom_fields: Record<string, unknown>;
}

export type ItemModalTab = 'details' | 'subtasks' | 'discussion';

type PendingNavAction =
  | { kind: 'close' }
  | { kind: 'select'; item: Item };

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
  initialDueDate?: string;
  initialTab?: ItemModalTab;
  editingItem: Item | null;
  onClose: () => void;
  onSelectItem: (item: Item) => void;
  onSubmit: (values: ItemFormValues) => Promise<void>;
  onArchiveToggle?: (item: Item) => Promise<void>;
  onDeleteItem?: (item: Item) => Promise<void>;
  onMutated?: () => Promise<void>;
}

function serializeFormSnapshot(input: {
  columnId: string;
  sprintId: string;
  parentItemId: string;
  assigneeUserId: string;
  assigneeTeamId: string;
  itemType: string;
  title: string;
  description: string;
  priority: string;
  severity: string;
  buildVersion: string;
  storyPointsInput: string;
  dealValueDollars: string;
  dealContact: string;
  dueDate: string;
  color: AccentColor | null;
  customValues: Record<string, unknown>;
}): string {
  const sortedCustom: Record<string, unknown> = {};
  for (const k of Object.keys(input.customValues).sort()) {
    const v = input.customValues[k];
    if (v !== undefined && v !== null && v !== '') {
      sortedCustom[k] = v;
    }
  }
  return JSON.stringify({ ...input, customValues: sortedCustom });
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
  initialDueDate,
  initialTab,
  editingItem,
  onClose,
  onSelectItem,
  onSubmit,
  onArchiveToggle,
  onDeleteItem,
  onMutated,
}: ItemModalProps) {
  const { pushToast } = useToast();

  const [activeTab, setActiveTab] = useState<ItemModalTab>('details');
  const [descriptionPreview, setDescriptionPreview] = useState(false);
  const [pendingNav, setPendingNav] = useState<PendingNavAction | null>(null);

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
  const [color, setColor] = useState<AccentColor | null>(null);
  const [customValues, setCustomValues] = useState<Record<string, unknown>>({});
  const [initialSnapshot, setInitialSnapshot] = useState<string>('');

  const [saving, setSaving] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Card depth state (comments, watchers, attachments, linked feedback, and subtasks when editing)
  const [comments, setComments] = useState<ItemComment[]>([]);
  const [watchersData, setWatchersData] = useState<ItemWatchersResponse | null>(
    null
  );
  const [watchBusy, setWatchBusy] = useState(false);
  const [attachments, setAttachments] = useState<AttachmentRecord[]>([]);
  const [uploadingAttachment, setUploadingAttachment] = useState(false);
  const [dragOverFiles, setDragOverFiles] = useState(false);
  const [deletingAttId, setDeletingAttId] = useState<string | null>(null);
  const [deletingCommentId, setDeletingCommentId] = useState<string | null>(
    null
  );
  const [lightboxAtt, setLightboxAtt] = useState<AttachmentRecord | null>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  const [linkedFeedback, setLinkedFeedback] = useState<FeedbackEntry[]>([]);
  const [subtasksData, setSubtasksData] = useState<SubtasksResponse | null>(
    null
  );
  const [loadingExtras, setLoadingExtras] = useState(false);
  const [extrasError, setExtrasError] = useState<string | null>(null);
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

  // Refs so form hydration depends strictly on [open, editingItem?.id]
  const editingItemRef = useRef(editingItem);
  editingItemRef.current = editingItem;
  const columnsRef = useRef(columns);
  columnsRef.current = columns;
  const itemTypesRef = useRef(itemTypes);
  itemTypesRef.current = itemTypes;
  const defaultItemTypeRef = useRef(defaultItemType);
  defaultItemTypeRef.current = defaultItemType;
  const defaultSprintIdRef = useRef(defaultSprintId);
  defaultSprintIdRef.current = defaultSprintId;
  const initialColumnIdRef = useRef(initialColumnId);
  initialColumnIdRef.current = initialColumnId;
  const initialDueDateRef = useRef(initialDueDate);
  initialDueDateRef.current = initialDueDate;
  const initialTabRef = useRef(initialTab);
  initialTabRef.current = initialTab;

  const canManageBoard = useMemo(
    () =>
      board
        ? canUserManageBoard(board, teams, currentUserId, currentUserRole)
        : currentUserRole === 'owner' || currentUserRole === 'admin',
    [board, teams, currentUserId, currentUserRole]
  );

  // Filter assignee teams/users on confidential restricted boards
  const authorizedAudience = useMemo(
    () => filterBoardMentionAudience(board, members, teams),
    [board, members, teams]
  );

  const selectableTeams = useMemo(() => {
    const list = [...authorizedAudience.teams];
    if (assigneeTeamId && !list.some((t) => t.id === assigneeTeamId)) {
      const existing = teams.find((t) => t.id === assigneeTeamId);
      if (existing) list.push(existing);
    }
    return list;
  }, [authorizedAudience.teams, teams, assigneeTeamId]);

  const selectableMembers = useMemo(() => {
    const list = [...authorizedAudience.members];
    if (assigneeUserId && !list.some((m) => m.user_id === assigneeUserId)) {
      const existing = members.find((m) => m.user_id === assigneeUserId);
      if (existing) list.push(existing);
    }
    return list;
  }, [authorizedAudience.members, members, assigneeUserId]);

  const typeMeta = useMemo(
    () => resolveItemTypeMeta(itemType, itemTypes),
    [itemType, itemTypes]
  );

  const extrasSeqRef = useRef(0);
  const loadItemExtras = useCallback(async (itemId: string) => {
    const seq = ++extrasSeqRef.current;
    setLoadingExtras(true);
    setExtrasError(null);
    try {
      const results = await Promise.allSettled([
        api.listItemComments(itemId),
        api.listItemFeedback(itemId),
        api.listItemSubtasks(itemId),
        api.listItemWatchers(itemId),
        api.listItemAttachments(itemId),
      ]);
      if (extrasSeqRef.current !== seq) return;

      const [cRes, fbRes, subRes, watchRes, attRes] = results;
      const failedLabels: string[] = [];

      if (cRes.status === 'fulfilled') setComments(cRes.value);
      else failedLabels.push('comments');

      if (fbRes.status === 'fulfilled') setLinkedFeedback(fbRes.value);
      else failedLabels.push('linked feedback');

      if (subRes.status === 'fulfilled') setSubtasksData(subRes.value);
      else failedLabels.push('subtasks');

      if (watchRes.status === 'fulfilled') setWatchersData(watchRes.value);
      else failedLabels.push('watchers');

      if (attRes.status === 'fulfilled') setAttachments(attRes.value);
      else failedLabels.push('attachments');

      if (failedLabels.length > 0) {
        setExtrasError(
          `Could not load ${failedLabels.join(', ')}. Some sections may be incomplete.`
        );
      }
    } finally {
      if (extrasSeqRef.current === seq) {
        setLoadingExtras(false);
      }
    }
  }, []);

  const editingItemId = editingItem?.id ?? null;

  // Hydrate form ONLY when modal opens or the target card ID changes —
  // never when parent refreshes columns/itemTypes after a comment or subtask mutation.
  useEffect(() => {
    if (!open) return;
    const item = editingItemRef.current;
    setActiveTab(item ? (initialTabRef.current ?? 'details') : 'details');
    setDescriptionPreview(false);
    setPendingNav(null);
    setLightboxAtt(null);
    setError(null);
    setExtrasError(null);
    setCommentBody('');
    setEditingCommentId(null);
    setEditingCommentBody('');
    setNewSubTitle('');
    setNewSubUserId('');
    setNewSubTeamId('');
    setLinkSubItemId('');

    if (item) {
      const nextVals = {
        columnId: item.column_id,
        sprintId: item.sprint_id ?? '',
        parentItemId: item.parent_item_id ?? '',
        assigneeUserId: item.assignee_user_id ?? '',
        assigneeTeamId: item.assignee_team_id ?? '',
        itemType: item.item_type,
        title: item.title,
        description: item.description ?? '',
        priority: item.priority,
        severity: item.severity ?? '',
        buildVersion: item.build_version ?? '',
        storyPointsInput:
          item.story_points !== null ? String(item.story_points) : '',
        dealValueDollars:
          item.deal_value_cents !== null
            ? String(item.deal_value_cents / 100)
            : '',
        dealContact: item.deal_contact ?? '',
        dueDate: item.due_date ?? '',
        color: item.color ?? null,
        customValues: { ...(item.custom_fields ?? {}) },
      };
      setColumnId(nextVals.columnId);
      setSprintId(nextVals.sprintId);
      setParentItemId(nextVals.parentItemId);
      setAssigneeUserId(nextVals.assigneeUserId);
      setAssigneeTeamId(nextVals.assigneeTeamId);
      setItemType(nextVals.itemType);
      setTitle(nextVals.title);
      setDescription(nextVals.description);
      setPriority(nextVals.priority);
      setSeverity(nextVals.severity as Severity | '');
      setBuildVersion(nextVals.buildVersion);
      setStoryPointsInput(nextVals.storyPointsInput);
      setDealValueDollars(nextVals.dealValueDollars);
      setDealContact(nextVals.dealContact);
      setDueDate(nextVals.dueDate);
      setColor(nextVals.color);
      setCustomValues(nextVals.customValues);
      setInitialSnapshot(serializeFormSnapshot(nextVals));
      void loadItemExtras(item.id);
    } else {
      const fallbackType =
        defaultItemTypeRef.current || itemTypesRef.current[0]?.slug || 'task';
      const nextVals = {
        columnId: initialColumnIdRef.current ?? columnsRef.current[0]?.id ?? '',
        sprintId: defaultSprintIdRef.current ?? '',
        parentItemId: '',
        assigneeUserId: '',
        assigneeTeamId: '',
        itemType: fallbackType,
        title: '',
        description: '',
        priority: 'medium' as Priority,
        severity: '' as Severity | '',
        buildVersion: '',
        storyPointsInput: '',
        dealValueDollars: '',
        dealContact: '',
        dueDate: initialDueDateRef.current ?? '',
        color: null,
        customValues: {},
      };
      setColumnId(nextVals.columnId);
      setSprintId(nextVals.sprintId);
      setParentItemId(nextVals.parentItemId);
      setAssigneeUserId(nextVals.assigneeUserId);
      setAssigneeTeamId(nextVals.assigneeTeamId);
      setItemType(nextVals.itemType);
      setTitle(nextVals.title);
      setDescription(nextVals.description);
      setPriority(nextVals.priority);
      setSeverity(nextVals.severity);
      setBuildVersion(nextVals.buildVersion);
      setStoryPointsInput(nextVals.storyPointsInput);
      setDealValueDollars(nextVals.dealValueDollars);
      setDealContact(nextVals.dealContact);
      setDueDate(nextVals.dueDate);
      setColor(nextVals.color);
      setCustomValues(nextVals.customValues);
      setInitialSnapshot(serializeFormSnapshot(nextVals));
      setComments([]);
      setLinkedFeedback([]);
      setSubtasksData(null);
      setWatchersData(null);
      setAttachments([]);
    }
  }, [open, editingItemId, loadItemExtras]);

  const currentSnapshot = useMemo(
    () =>
      serializeFormSnapshot({
        columnId,
        sprintId,
        parentItemId,
        assigneeUserId,
        assigneeTeamId,
        itemType,
        title,
        description,
        priority,
        severity,
        buildVersion,
        storyPointsInput,
        dealValueDollars,
        dealContact,
        dueDate,
        color,
        customValues,
      }),
    [
      columnId,
      sprintId,
      parentItemId,
      assigneeUserId,
      assigneeTeamId,
      itemType,
      title,
      description,
      priority,
      severity,
      buildVersion,
      storyPointsInput,
      dealValueDollars,
      dealContact,
      dueDate,
      color,
      customValues,
    ]
  );

  const isDirty = Boolean(initialSnapshot) && currentSnapshot !== initialSnapshot;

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

  const requestClose = useCallback(() => {
    if (isDirty) {
      setPendingNav({ kind: 'close' });
      return;
    }
    onClose();
  }, [isDirty, onClose]);

  const requestSelectItem = useCallback(
    (target: Item) => {
      if (isDirty) {
        setPendingNav({ kind: 'select', item: target });
        return;
      }
      onSelectItem(target);
    },
    [isDirty, onSelectItem]
  );

  function confirmDiscardAndProceed() {
    const action = pendingNav;
    setPendingNav(null);
    if (!action) return;
    if (action.kind === 'close') {
      onClose();
    } else {
      onSelectItem(action.item);
    }
  }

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

  async function saveDetails() {
    if (!title.trim()) {
      setActiveTab('details');
      setError('Title is required');
      return;
    }

    let parsedPoints: number | null = null;
    if (typeMeta.show_story_points && storyPointsInput.trim() !== '') {
      const n = Number(storyPointsInput.trim());
      if (!Number.isInteger(n) || n < 0) {
        setActiveTab('details');
        setError('Story points must be a non-negative integer');
        return;
      }
      parsedPoints = n;
    }

    let parsedDealCents: number | null = null;
    if (typeMeta.show_deal_fields && dealValueDollars.trim() !== '') {
      const dollars = Number(dealValueDollars.trim());
      if (!Number.isFinite(dollars) || dollars < 0) {
        setActiveTab('details');
        setError('Deal value must be a non-negative amount');
        return;
      }
      parsedDealCents = Math.round(dollars * 100);
    }

    const preparedCustomFields = buildValidatedCustomFields();
    if (preparedCustomFields === null) {
      setActiveTab('details');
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
        color,
        custom_fields: preparedCustomFields,
      });
      setPendingNav(null);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save card');
    } finally {
      setSaving(false);
    }
  }

  function handleFormSubmit(e: React.FormEvent) {
    e.preventDefault();
    void saveDetails();
  }

  async function handleQuickAddSubtask(e: React.FormEvent) {
    e.preventDefault();
    if (!editingItem || !newSubTitle.trim()) return;
    setSubtaskBusy(true);
    setError(null);
    try {
      const subType = itemTypes.some((t) => t.slug === 'task')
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
      pushToast({ title: 'Subtask added', tone: 'success' });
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
      pushToast({ title: 'Subtask linked', tone: 'success' });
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
      pushToast({ title: 'Subtask unlinked', tone: 'info' });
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
      pushToast({
        title:
          list.length === 1
            ? 'Attachment uploaded'
            : `${list.length} attachments uploaded`,
        tone: 'success',
      });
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
      pushToast({ title: 'Attachment removed', tone: 'info' });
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
      const mentions = resolveMentionsFromBody(
        commentBody,
        authorizedAudience.members,
        authorizedAudience.teams
      );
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

  const subtasksLinksCount = subtaskTotal + linkedFeedback.length;
  const discussionFilesCount = attachments.length + comments.length;

  return (
    <>
      <ModalShell
        open={open}
        onRequestClose={requestClose}
        variant="drawer"
        labelledBy="item-modal-title"
        panelClassName="flex h-full w-full max-w-2xl flex-col border-l border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl outline-none"
      >
        {/* Pinned Header */}
        <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-5 sm:px-6 py-3.5">
          <div className="flex items-center gap-2 min-w-0">
            <h2
              id="item-modal-title"
              className="text-base font-semibold text-slate-900 dark:text-slate-100 truncate"
            >
              {editingItem ? 'Card Details' : 'New Card'}
            </h2>
            {editingItem?.archived_at && (
              <span className="rounded-full bg-slate-200 dark:bg-slate-700 px-2 py-0.5 text-[10px] font-semibold text-slate-600 dark:text-slate-300 shrink-0">
                Archived
              </span>
            )}
            {editingItem && isDirty && (
              <span className="rounded-full bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 px-2 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37] shrink-0">
                Unsaved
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
                    <span>Watching ({watchersData.watchers.length})</span>
                  </>
                ) : (
                  <>
                    <BellOff className="h-3.5 w-3.5" />
                    <span>Watch ({watchersData?.watchers.length ?? 0})</span>
                  </>
                )}
              </button>
            )}
            <ModalCloseButton onClick={requestClose} />
          </div>
        </div>

        {/* 3-Tab Bar for Existing Cards */}
        {editingItem && (
          <div className="border-b border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#232A33] px-5 sm:px-6 pt-2">
            <div className="flex items-center gap-1" role="tablist">
              {(
                [
                  { id: 'details', label: 'Details', count: null },
                  {
                    id: 'subtasks',
                    label: 'Subtasks & Links',
                    count: subtasksLinksCount,
                  },
                  {
                    id: 'discussion',
                    label: 'Discussion & Files',
                    count: discussionFilesCount,
                  },
                ] as const
              ).map((tab) => {
                const active = activeTab === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    onClick={() => setActiveTab(tab.id)}
                    className={`relative inline-flex items-center gap-1.5 rounded-t-lg px-3 py-2 text-xs font-medium transition-colors border-b-2 ${
                      active
                        ? 'border-[#C59B27] dark:border-[#D4AF37] text-slate-900 dark:text-slate-100 bg-white dark:bg-[#2A323D]'
                        : 'border-transparent text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'
                    }`}
                  >
                    <span>{tab.label}</span>
                    {tab.id === 'details' && isDirty && (
                      <span
                        className="h-1.5 w-1.5 rounded-full bg-[#C59B27] dark:bg-[#D4AF37]"
                        title="Unsaved changes"
                      />
                    )}
                    {tab.count !== null && (
                      <span className="rounded-full bg-slate-200/80 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-semibold text-slate-600 dark:text-slate-300">
                        {tab.count}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        )}

        {/* Pinned Unsaved Changes Guard */}
        {pendingNav && (
          <div
            role="alert"
            className="flex flex-wrap items-center justify-between gap-2 border-b border-amber-300 dark:border-amber-700/70 bg-amber-50 dark:bg-amber-950/40 px-5 sm:px-6 py-2.5 text-xs text-amber-900 dark:text-amber-200"
          >
            <span className="font-medium">
              You have unsaved edits in Details. Discard them?
            </span>
            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onClick={() => setPendingNav(null)}
                className="rounded-md border border-amber-400/70 bg-white dark:bg-[#1E242B] px-2.5 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200"
              >
                Keep editing
              </button>
              <button
                type="button"
                onClick={confirmDiscardAndProceed}
                className="rounded-md bg-red-600 hover:bg-red-700 px-2.5 py-1 text-[11px] font-semibold text-white"
              >
                Discard changes
              </button>
            </div>
          </div>
        )}

        {/* Pinned Error Banner */}
        {error && (
          <div
            role="alert"
            className="flex items-center justify-between gap-2 border-b border-red-200 dark:border-red-800/80 bg-red-50 dark:bg-red-950/40 px-5 sm:px-6 py-2 text-xs text-red-700 dark:text-red-300"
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

        {/* Pinned Partial Extras Load Failure Banner */}
        {editingItem && extrasError && (
          <div
            role="alert"
            className="flex items-center justify-between gap-2 border-b border-amber-200 dark:border-amber-800/70 bg-amber-50/90 dark:bg-amber-950/30 px-5 sm:px-6 py-2 text-xs text-amber-800 dark:text-amber-200"
          >
            <span>{extrasError}</span>
            <button
              type="button"
              disabled={loadingExtras}
              onClick={() => void loadItemExtras(editingItem.id)}
              className="inline-flex items-center gap-1 rounded-md border border-amber-400/70 px-2 py-0.5 text-[11px] font-semibold hover:bg-amber-100 dark:hover:bg-amber-900/40 disabled:opacity-50"
            >
              <RefreshCw
                className={`h-3 w-3 ${loadingExtras ? 'animate-spin' : ''}`}
              />
              Retry
            </button>
          </div>
        )}

        {/* Scrollable Content */}
        <div className="flex-1 overflow-y-auto px-5 sm:px-6 py-5 space-y-5">
          {(!editingItem || activeTab === 'details') && (
            <form
              id="card-detail-form"
              onSubmit={handleFormSubmit}
              className="space-y-4"
            >
              <div>
                <label
                  htmlFor="item-title"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Title
                </label>
                <input
                  id="item-title"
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
                  <label
                    htmlFor="item-type"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Type
                  </label>
                  <select
                    id="item-type"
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
                  <label
                    htmlFor="item-priority"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Priority
                  </label>
                  <select
                    id="item-priority"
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

                <div className="col-span-2 sm:col-span-1">
                  <label
                    htmlFor="item-column"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Column / Status
                  </label>
                  <select
                    id="item-column"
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
                  {editingItem &&
                    editingItem.open_blocker_count > 0 &&
                    columns.find((c) => c.id === columnId)?.is_done_column && (
                      <p className="mt-1 rounded border border-amber-300 bg-amber-50 px-2 py-1 text-[11px] font-medium text-amber-800 dark:border-amber-700/70 dark:bg-amber-950/40 dark:text-amber-200">
                        Warning: This card has {editingItem.open_blocker_count}{' '}
                        open blocker
                        {editingItem.open_blocker_count === 1 ? '' : 's'}. You
                        can still mark it Done if resolved externally.
                      </p>
                    )}
                </div>
              </div>

              <AccentColorPicker
                label="Card Accent Colour (optional)"
                value={color}
                onChange={setColor}
                allowClear
                size="sm"
              />

              {editingItem && (
                <div className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3">
                  <ItemDependenciesPanel
                    itemId={editingItem.id}
                    boardItems={boardItems}
                    compact
                    onNavigateItem={(targetId) => {
                      const found = boardItems.find((i) => i.id === targetId);
                      if (found && onSelectItem) {
                        onSelectItem(found);
                      }
                    }}
                    onDependenciesChanged={() => {
                      void onMutated?.();
                    }}
                  />
                </div>
              )}

              {typeMeta.show_due_date && (
                <div>
                  <label
                    htmlFor="item-due-date"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Due Date (optional)
                  </label>
                  <input
                    id="item-due-date"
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
                    <label
                      htmlFor="item-parent"
                      className="block text-xs font-medium text-slate-700 dark:text-slate-300"
                    >
                      Parent Card (optional — makes this card a linked subtask)
                    </label>
                    {linkedParentItem && (
                      <button
                        type="button"
                        onClick={() => requestSelectItem(linkedParentItem)}
                        className="inline-flex items-center gap-0.5 text-[11px] font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                      >
                        Open Parent
                        <ArrowUpRight className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                  <select
                    id="item-parent"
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

              {/* Flexible Team & Individual Assignment (filtered on restricted boards) */}
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div>
                  <label
                    htmlFor="item-team"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Assigned Team
                  </label>
                  <select
                    id="item-team"
                    value={assigneeTeamId}
                    onChange={(e) => setAssigneeTeamId(e.target.value)}
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    <option value="">No team</option>
                    {selectableTeams.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.name}
                      </option>
                    ))}
                  </select>
                </div>

                <div>
                  <label
                    htmlFor="item-assignee"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Assigned Individual
                  </label>
                  <select
                    id="item-assignee"
                    value={assigneeUserId}
                    onChange={(e) => setAssigneeUserId(e.target.value)}
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    <option value="">
                      Unassigned (Team Triage if team set)
                    </option>
                    {selectableMembers.map((m) => (
                      <option key={m.user_id} value={m.user_id}>
                        {m.display_name} ({m.email})
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              {sprints.length > 0 && (
                <div>
                  <label
                    htmlFor="item-sprint"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Sprint
                  </label>
                  <select
                    id="item-sprint"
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
                      <label
                        htmlFor="item-deal-value"
                        className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                      >
                        Value / Comp (USD)
                      </label>
                      <input
                        id="item-deal-value"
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

                  <div
                    className={
                      typeMeta.show_deal_fields ? '' : 'sm:col-span-2'
                    }
                  >
                    <label
                      htmlFor="item-deal-contact"
                      className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                    >
                      {typeMeta.contact_field_label ?? 'Contact'}
                    </label>
                    <input
                      id="item-deal-contact"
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
                      <label
                        htmlFor="item-story-points"
                        className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                      >
                        Story Points
                      </label>
                      <input
                        id="item-story-points"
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
                      <label
                        htmlFor="item-severity"
                        className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                      >
                        Severity
                      </label>
                      <select
                        id="item-severity"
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
                    <label
                      htmlFor="item-build-version"
                      className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                    >
                      Build / Release tag
                    </label>
                    <input
                      id="item-build-version"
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
                                val !== undefined && val !== null
                                  ? String(val)
                                  : ''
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

              {/* Description with Edit / Safe-Markdown Preview toggle */}
              <div>
                <div className="flex items-center justify-between mb-1">
                  <label
                    htmlFor="item-description"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300"
                  >
                    Description
                  </label>
                  <button
                    type="button"
                    onClick={() => setDescriptionPreview((p) => !p)}
                    className="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-800 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-slate-200"
                  >
                    <Eye className="h-3 w-3" />
                    {descriptionPreview ? 'Edit' : 'Preview'}
                  </button>
                </div>
                {descriptionPreview ? (
                  <div className="min-h-[84px] rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2">
                    {description.trim() ? (
                      <SafeMarkdown
                        text={description}
                        members={members}
                        teams={teams}
                      />
                    ) : (
                      <p className="text-xs italic text-slate-400">
                        Nothing to preview.
                      </p>
                    )}
                  </div>
                ) : (
                  <textarea
                    id="item-description"
                    rows={4}
                    value={description}
                    onChange={(e) => setDescription(e.target.value)}
                    placeholder="Notes, steps to reproduce, or checklist details (Markdown supported)…"
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  />
                )}
              </div>
            </form>
          )}

          {/* Tab 2: Subtasks & Linked Feedback */}
          {editingItem && activeTab === 'subtasks' && (
            <div className="space-y-6">
              <p className="text-[11px] text-slate-500 dark:text-slate-400">
                Subtask additions and unlinks save immediately.
              </p>

              {/* Linked Subtasks Section */}
              <div className="space-y-3">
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
                    No linked subtasks yet. Add one below or link an existing
                    card on this board.
                  </p>
                ) : (
                  <div className="space-y-1.5">
                    {subtasksData!.subtasks.map((sub) => {
                      const targetItem = boardItems.find(
                        (i) => i.id === sub.id
                      );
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
                                  if (targetItem) requestSelectItem(targetItem);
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
                            aria-label={`Unlink subtask ${sub.title}`}
                            onClick={() => void handleUnlinkSubtask(sub.id)}
                            className="rounded p-1 text-slate-400 hover:text-red-500 shrink-0 disabled:opacity-50"
                          >
                            <Unlink className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      );
                    })}
                  </div>
                )}

                {/* Quick-add subtask (filtered to authorized board audience) */}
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
                      aria-label="Subtask team"
                      value={newSubTeamId}
                      onChange={(e) => setNewSubTeamId(e.target.value)}
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    >
                      <option value="">Subtask team (optional)</option>
                      {authorizedAudience.teams.map((t) => (
                        <option key={t.id} value={t.id}>
                          {t.name}
                        </option>
                      ))}
                    </select>
                    <select
                      aria-label="Subtask assignee"
                      value={newSubUserId}
                      onChange={(e) => setNewSubUserId(e.target.value)}
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    >
                      <option value="">Subtask assignee (optional)</option>
                      {authorizedAudience.members.map((m) => (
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
                      aria-label="Link existing card as subtask"
                      value={linkSubItemId}
                      onChange={(e) => setLinkSubItemId(e.target.value)}
                      className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    >
                      <option value="">
                        Link existing board card as subtask…
                      </option>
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

              {/* Linked Feedback Reports */}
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
                    No player or customer feedback entries linked to this card
                    yet.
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
                            {fb.reporter_label
                              ? ` · ${fb.reporter_label}`
                              : ''}
                          </span>
                          <span>
                            {new Date(fb.created_at).toLocaleDateString()}
                          </span>
                        </div>
                        <p className="text-xs font-medium text-slate-900 dark:text-slate-100">
                          {fb.summary}
                        </p>
                        {fb.details && (
                          <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5 whitespace-pre-wrap">
                            {fb.details}
                          </p>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}

          {/* Tab 3: Discussion & Files */}
          {editingItem && activeTab === 'discussion' && (
            <div className="space-y-6">
              <p className="text-[11px] text-slate-500 dark:text-slate-400">
                File uploads and comments save immediately.
              </p>

              {/* Self-Hosted Attachments */}
              <div className="space-y-3">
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
                  Drop screenshots, PDFs, or logs here (PNG, JPG, WebP, GIF,
                  PDF, TXT, CSV, JSON, ZIP)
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
                            <button
                              type="button"
                              onClick={() => setLightboxAtt(att)}
                              title={`Preview ${att.original_filename}`}
                              className="block h-11 w-11 shrink-0 overflow-hidden rounded border border-slate-200 dark:border-slate-700 hover:ring-2 hover:ring-[#C59B27]"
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
                              aria-label={`Download ${att.original_filename}`}
                              className="rounded p-1 text-slate-400 hover:text-[#8c6b12] dark:hover:text-[#D4AF37]"
                            >
                              <Download className="h-3.5 w-3.5" />
                            </a>
                            {canDeleteAtt && (
                              <ConfirmAction
                                compact
                                busy={deletingAttId === att.id}
                                confirmLabel="Remove"
                                onConfirm={() => handleDeleteAttachment(att.id)}
                                triggerTitle="Remove attachment"
                                triggerAriaLabel={`Remove attachment ${att.original_filename}`}
                                triggerClassName="rounded p-1 text-slate-400 hover:text-red-500 disabled:opacity-40"
                                triggerLabel={<Trash2 className="h-3.5 w-3.5" />}
                              />
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>

              {/* Comments Thread */}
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
                                  aria-label="Edit comment"
                                  className="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                                >
                                  <Pencil className="h-3 w-3" />
                                </button>
                              )}
                              {canDelete && !isEditingThis && (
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
                                    savingCommentEdit ||
                                    !editingCommentBody.trim()
                                  }
                                  onClick={() =>
                                    void handleSaveCommentEdit(c.id)
                                  }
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
          )}
        </div>

        {/* Sticky Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#232A33] px-5 sm:px-6 py-3.5">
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

            {editingItem &&
              onDeleteItem &&
              canUserDeleteItem(
                editingItem,
                teams,
                currentUserId,
                currentUserRole
              ) && (
                <ConfirmAction
                  busy={actionBusy}
                  confirmLabel="Confirm Delete"
                  onConfirm={handleDeleteClick}
                  triggerClassName="inline-flex items-center gap-1.5 rounded-lg border border-red-300 dark:border-red-800/80 px-3 py-1.5 text-xs font-medium text-red-700 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50"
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
              onClick={requestClose}
              className="rounded-lg px-3.5 py-2 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-[#1E242B]"
            >
              {editingItem && !isDirty ? 'Close' : 'Cancel'}
            </button>
            <button
              type="button"
              disabled={saving || (Boolean(editingItem) && !isDirty)}
              onClick={() => void saveDetails()}
              className={`rounded-lg px-4 py-2 text-xs font-semibold transition-colors disabled:opacity-50 ${
                !editingItem || isDirty
                  ? 'bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] text-slate-950'
                  : 'border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] text-slate-500 dark:text-slate-400'
              }`}
            >
              {saving
                ? 'Saving…'
                : editingItem
                  ? isDirty
                    ? 'Save changes'
                    : 'Saved'
                  : 'Create card'}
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
