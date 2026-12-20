import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  Check,
  Columns3,
  Copy,
  Download,
  KeyRound,
  Lock,
  Plus,
  RefreshCw,
  Search,
  Settings,
  ShieldCheck,
  SlidersHorizontal,
  Tag,
  Trash2,
  Webhook,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  Board,
  BoardCategory,
  BoardCustomField,
  BoardIntakeToken,
  BoardVisibility,
  Column,
  CommunicationAuditResponse,
  CustomFieldType,
  Item,
  OrganizationItemType,
  OrgMember,
  OrgRole,
  TeamWithMembers,
} from '../types';
import { canUserManageBoard } from '../utils/itemMeta';
import { formatBytes } from '../utils/safeMarkdown';
import { ConfirmAction } from './ConfirmAction';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { BoardAutomationPanel } from './BoardAutomationPanel';
import { OutboundWebhooksPanel } from './OutboundWebhooksPanel';
import { useToast } from './ToastProvider';

const AUDIT_PAGE_SIZE = 50;

interface BoardSettingsModalProps {
  open: boolean;
  board: Board;
  columns: Column[];
  boardItems?: Item[];
  customFields: BoardCustomField[];
  categories: BoardCategory[];
  orgItemTypes: OrganizationItemType[];
  teams: TeamWithMembers[];
  members: OrgMember[];
  currentUserId: string;
  userRole: OrgRole;
  togglingGamification: boolean;
  onToggleGamification: (enabled: boolean) => Promise<void>;
  onBoardUpdated: () => Promise<void>;
  onSelfLockout?: () => Promise<void>;
  onClose: () => void;
  onTemplatesChanged?: () => void;
}

export function BoardSettingsModal({
  open,
  board,
  columns,
  boardItems = [],
  customFields,
  categories,
  orgItemTypes,
  teams,
  members,
  currentUserId,
  userRole,
  togglingGamification,
  onToggleGamification,
  onBoardUpdated,
  onSelfLockout,
  onClose,
  onTemplatesChanged,
}: BoardSettingsModalProps) {
  const { pushToast } = useToast();
  const isOrgAdmin = userRole === 'owner' || userRole === 'admin';
  const canManageBoard = useMemo(
    () => canUserManageBoard(board, teams, currentUserId, userRole),
    [board, teams, currentUserId, userRole]
  );

  // Intake tokens state
  const [tokens, setTokens] = useState<BoardIntakeToken[]>([]);
  const [loadingTokens, setLoadingTokens] = useState(false);
  const [label, setLabel] = useState('');
  const [creating, setCreating] = useState(false);
  const [revokingId, setRevokingId] = useState<string | null>(null);
  const [newPlaintextToken, setNewPlaintextToken] = useState<string | null>(
    null
  );
  const [copied, setCopied] = useState(false);

  // Custom columns state
  const [newColumnName, setNewColumnName] = useState('');
  const [newColumnDone, setNewColumnDone] = useState(false);
  const [columnNameDrafts, setColumnNameDrafts] = useState<
    Record<string, string>
  >({});
  const [columnBusy, setColumnBusy] = useState(false);

  // Board settings / visibility / item types busy state
  const [settingsBusy, setSettingsBusy] = useState(false);
  const [memberSearch, setMemberSearch] = useState('');
  const [pendingSelfLockout, setPendingSelfLockout] = useState<{
    description: string;
    patch: Parameters<typeof api.updateBoard>[1];
  } | null>(null);

  // Per-board custom fields state
  const [newFieldKey, setNewFieldKey] = useState('');
  const [newFieldLabel, setNewFieldLabel] = useState('');
  const [newFieldType, setNewFieldType] = useState<CustomFieldType>('text');
  const [newFieldOptions, setNewFieldOptions] = useState('');
  const [newFieldRequired, setNewFieldRequired] = useState(false);
  const [newFieldShowOnCard, setNewFieldShowOnCard] = useState(true);
  const [fieldBusy, setFieldBusy] = useState(false);

  const [error, setError] = useState<string | null>(null);

  // Settings tab + Communication Audit Log state
  const [activeTab, setActiveTab] = useState<
    'general' | 'automation' | 'webhooks' | 'audit'
  >(
    'general'
  );
  const [auditFilter, setAuditFilter] = useState<
    'all' | 'item_comment' | 'board_message'
  >('all');
  const [auditActorId, setAuditActorId] = useState<string>('');
  const [auditSearch, setAuditSearch] = useState<string>('');
  const [auditData, setAuditData] = useState<CommunicationAuditResponse | null>(
    null
  );
  const [hasMoreAudit, setHasMoreAudit] = useState(false);
  const [loadingAudit, setLoadingAudit] = useState(false);
  const [loadingMoreAudit, setLoadingMoreAudit] = useState(false);
  const [exportIncludeArchived, setExportIncludeArchived] = useState(false);

  const itemTitleById = useMemo(
    () => new Map(boardItems.map((i) => [i.id, i.title])),
    [boardItems]
  );

  const currentUserTeamIds = useMemo(() => {
    const ids = new Set<string>();
    for (const t of teams) {
      if (t.members.some((m) => m.user_id === currentUserId)) {
        ids.add(t.id);
      }
    }
    return ids;
  }, [teams, currentUserId]);

  const wouldSelfLockOut = useCallback(
    (nextTeamIds: string[], nextUserIds: string[]): boolean => {
      // Org owner always retains break-glass recovery access.
      if (userRole !== 'admin') return false;
      if (nextUserIds.includes(currentUserId)) return false;
      if (nextTeamIds.some((tid) => currentUserTeamIds.has(tid))) return false;
      return true;
    },
    [userRole, currentUserId, currentUserTeamIds]
  );

  const loadAuditLog = useCallback(
    async (
      filter: 'all' | 'item_comment' | 'board_message',
      actorUserId: string,
      beforeSeq?: number
    ) => {
      if (!canManageBoard) return;
      const isLoadMore = beforeSeq !== undefined;
      if (isLoadMore) setLoadingMoreAudit(true);
      else setLoadingAudit(true);
      setError(null);
      try {
        const res = await api.getBoardCommunicationAudit(board.id, {
          entity_type: filter === 'all' ? undefined : filter,
          actor_user_id: actorUserId || undefined,
          before_seq: beforeSeq,
          limit: AUDIT_PAGE_SIZE,
        });
        if (isLoadMore) {
          setAuditData((prev) => {
            if (!prev) return res;
            const seen = new Set(prev.revisions.map((r) => r.id));
            const appended = res.revisions.filter((r) => !seen.has(r.id));
            return {
              ...res,
              revisions: [...prev.revisions, ...appended],
              deleted_attachments:
                res.deleted_attachments.length > 0
                  ? res.deleted_attachments
                  : prev.deleted_attachments,
            };
          });
        } else {
          setAuditData(res);
        }
        setHasMoreAudit(res.revisions.length >= AUDIT_PAGE_SIZE);
      } catch (err) {
        setError(
          err instanceof ApiError
            ? err.message
            : 'Failed to load communication audit log'
        );
      } finally {
        if (isLoadMore) setLoadingMoreAudit(false);
        else setLoadingAudit(false);
      }
    },
    [board.id, canManageBoard]
  );

  const loadTokens = useCallback(async () => {
    if (!isOrgAdmin) return;
    setLoadingTokens(true);
    setError(null);
    try {
      const list = await api.listIntakeTokens(board.id);
      setTokens(list);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to load intake tokens'
      );
    } finally {
      setLoadingTokens(false);
    }
  }, [board.id, isOrgAdmin]);

  const loadTokensRef = useRef(loadTokens);
  loadTokensRef.current = loadTokens;

  // Initialize modal state strictly on [open, board.id] so toggling board settings
  // or editing columns NEVER resets activeTab or wipes an uncopied one-time token!
  useEffect(() => {
    if (!open) return;
    setActiveTab('general');
    setAuditFilter('all');
    setAuditActorId('');
    setAuditSearch('');
    setAuditData(null);
    setHasMoreAudit(false);
    setNewPlaintextToken(null);
    setCopied(false);
    setMemberSearch('');
    setPendingSelfLockout(null);
    setError(null);
    void loadTokensRef.current();
  }, [open, board.id]);

  // Keep column name drafts synchronized cleanly when columns change
  useEffect(() => {
    const drafts: Record<string, string> = {};
    for (const c of columns) {
      drafts[c.id] = c.name;
    }
    setColumnNameDrafts(drafts);
  }, [columns]);

  useEffect(() => {
    if (!open || activeTab !== 'audit' || !canManageBoard) return;
    void loadAuditLog(auditFilter, auditActorId);
  }, [open, activeTab, auditFilter, auditActorId, canManageBoard, loadAuditLog]);

  const filteredMembersForAccess = useMemo(() => {
    const q = memberSearch.trim().toLowerCase();
    if (!q) return members;
    return members.filter(
      (m) =>
        m.display_name.toLowerCase().includes(q) ||
        m.email.toLowerCase().includes(q)
    );
  }, [members, memberSearch]);

  const filteredAuditRevisions = useMemo(() => {
    if (!auditData) return [];
    const q = auditSearch.trim().toLowerCase();
    if (!q) return auditData.revisions;
    return auditData.revisions.filter((rev) => {
      const cardTitle = rev.item_id ? itemTitleById.get(rev.item_id) ?? '' : '';
      const hay =
        `${rev.actor_display_name ?? ''} ${rev.actor_email ?? ''} ${rev.previous_body ?? ''} ${rev.new_body ?? ''} ${rev.reason ?? ''} ${cardTitle}`.toLowerCase();
      return hay.includes(q);
    });
  }, [auditData, auditSearch, itemTitleById]);

  async function runBoardPatch(
    patch: Parameters<typeof api.updateBoard>[1],
    toastTitle?: string,
    causesSelfLockout = false
  ): Promise<void> {
    setSettingsBusy(true);
    setError(null);
    try {
      await api.updateBoard(board.id, patch);
      if (causesSelfLockout && onSelfLockout) {
        onClose();
        await onSelfLockout();
        pushToast({
          title: toastTitle ?? 'Board access updated',
          description: 'You no longer have access to that restricted board.',
          tone: 'info',
        });
        return;
      }
      await onBoardUpdated();
      if (toastTitle) {
        pushToast({ title: toastTitle, tone: 'success' });
      }
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to update board settings'
      );
    } finally {
      setSettingsBusy(false);
    }
  }

  async function handleVisibilityChange(
    nextVisibility: BoardVisibility,
    causesSelfLockout = false
  ) {
    if (nextVisibility === board.visibility) return;
    setPendingSelfLockout(null);
    await runBoardPatch(
      { visibility: nextVisibility },
      nextVisibility === 'restricted'
        ? 'Board switched to Restricted'
        : 'Board switched to Org-wide',
      causesSelfLockout
    );
  }

  async function handleToggleAllowedTeam(teamId: string) {
    const current = new Set(board.allowed_team_ids ?? []);
    const removing = current.has(teamId);
    if (removing) {
      current.delete(teamId);
    } else {
      current.add(teamId);
    }
    const nextTeamIds = Array.from(current);
    const patch = {
      visibility: 'restricted' as BoardVisibility,
      allowed_team_ids: nextTeamIds,
    };
    if (
      removing &&
      wouldSelfLockOut(nextTeamIds, board.allowed_user_ids ?? [])
    ) {
      setPendingSelfLockout({
        description:
          'Removing this team will revoke your own access to this restricted board. Only the Organization Owner can restore access.',
        patch,
      });
      return;
    }
    setPendingSelfLockout(null);
    await runBoardPatch(patch);
  }

  async function handleToggleAllowedUser(userId: string) {
    const current = new Set(board.allowed_user_ids ?? []);
    const removing = current.has(userId);
    if (removing) {
      current.delete(userId);
    } else {
      current.add(userId);
    }
    const nextUserIds = Array.from(current);
    const patch = {
      visibility: 'restricted' as BoardVisibility,
      allowed_user_ids: nextUserIds,
    };
    if (
      removing &&
      wouldSelfLockOut(board.allowed_team_ids ?? [], nextUserIds)
    ) {
      setPendingSelfLockout({
        description:
          'Removing yourself from named collaborators will immediately lock you out of this restricted board. Only the Organization Owner can restore access.',
        patch,
      });
      return;
    }
    setPendingSelfLockout(null);
    await runBoardPatch(patch);
  }

  async function handleToggleAllowedItemType(slug: string) {
    const current = new Set(board.allowed_item_types ?? []);
    if (current.has(slug)) {
      current.delete(slug);
    } else {
      current.add(slug);
    }
    await runBoardPatch({ allowed_item_types: Array.from(current) });
  }

  async function handleCreateCustomField(e: React.FormEvent) {
    e.preventDefault();
    const cleanedLabel = newFieldLabel.trim();
    const cleanedKey = (
      newFieldKey.trim() ||
      cleanedLabel
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '_')
        .replace(/^[^a-z]+/, '')
        .replace(/_+$/, '')
    ).slice(0, 40);
    if (!cleanedLabel || !cleanedKey) {
      setError(
        'Field label and valid lowercase key (e.g. role_level) are required'
      );
      return;
    }
    const opts =
      newFieldType === 'select'
        ? newFieldOptions
            .split(',')
            .map((s) => s.trim())
            .filter(Boolean)
        : undefined;
    setFieldBusy(true);
    setError(null);
    try {
      await api.createBoardCustomField(board.id, {
        field_key: cleanedKey,
        label: cleanedLabel,
        field_type: newFieldType,
        options: opts,
        required: newFieldRequired,
        show_on_card: newFieldShowOnCard,
      });
      setNewFieldKey('');
      setNewFieldLabel('');
      setNewFieldType('text');
      setNewFieldOptions('');
      setNewFieldRequired(false);
      setNewFieldShowOnCard(true);
      await onBoardUpdated();
      pushToast({ title: `Added field "${cleanedLabel}"`, tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to create custom field'
      );
    } finally {
      setFieldBusy(false);
    }
  }

  async function handleToggleFieldFlag(
    field: BoardCustomField,
    flag: 'required' | 'show_on_card'
  ) {
    setFieldBusy(true);
    setError(null);
    try {
      await api.updateCustomField(field.id, { [flag]: !field[flag] });
      await onBoardUpdated();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update custom field'
      );
    } finally {
      setFieldBusy(false);
    }
  }

  async function handleDeleteCustomField(field: BoardCustomField) {
    setFieldBusy(true);
    setError(null);
    try {
      await api.deleteCustomField(field.id);
      await onBoardUpdated();
      pushToast({ title: `Deleted field "${field.label}"`, tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete custom field'
      );
    } finally {
      setFieldBusy(false);
    }
  }

  async function handleAddColumn(e: React.FormEvent) {
    e.preventDefault();
    if (!newColumnName.trim()) return;
    setColumnBusy(true);
    setError(null);
    try {
      const colName = newColumnName.trim();
      await api.createColumn(board.id, {
        name: colName,
        is_done_column: newColumnDone,
      });
      setNewColumnName('');
      setNewColumnDone(false);
      await onBoardUpdated();
      pushToast({ title: `Added column "${colName}"`, tone: 'success' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to add column');
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleSaveColumnName(col: Column) {
    const draft = (columnNameDrafts[col.id] ?? col.name).trim();
    if (!draft || draft === col.name) return;
    setColumnBusy(true);
    setError(null);
    try {
      await api.updateColumn(col.id, { name: draft });
      await onBoardUpdated();
      pushToast({ title: `Renamed column to "${draft}"`, tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to rename column'
      );
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleToggleColumnDone(col: Column) {
    setColumnBusy(true);
    setError(null);
    try {
      await api.updateColumn(col.id, { is_done_column: !col.is_done_column });
      await onBoardUpdated();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update column'
      );
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleMoveColumn(col: Column, delta: number) {
    const target = Math.max(
      0,
      Math.min(columns.length - 1, col.position + delta)
    );
    if (target === col.position) return;
    setColumnBusy(true);
    setError(null);
    try {
      await api.moveColumn(col.id, target);
      await onBoardUpdated();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to move column');
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleDeleteColumn(col: Column) {
    setColumnBusy(true);
    setError(null);
    try {
      await api.deleteColumn(col.id);
      await onBoardUpdated();
      pushToast({ title: `Deleted column "${col.name}"`, tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete column'
      );
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleCreateToken(e: React.FormEvent) {
    e.preventDefault();
    if (!label.trim()) return;
    setCreating(true);
    setError(null);
    try {
      const created = await api.createIntakeToken(board.id, label.trim());
      setNewPlaintextToken(created.plaintext_token);
      setLabel('');
      setTokens((prev) => [created.token, ...prev]);
      pushToast({ title: 'Intake token created', tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to create intake token'
      );
    } finally {
      setCreating(false);
    }
  }

  async function handleRevoke(tok: BoardIntakeToken) {
    setRevokingId(tok.id);
    setError(null);
    try {
      await api.revokeIntakeToken(tok.id);
      setTokens((prev) =>
        prev.map((t) => (t.id === tok.id ? { ...t, is_active: false } : t))
      );
      pushToast({ title: `Revoked token "${tok.label}"`, tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to revoke intake token'
      );
    } finally {
      setRevokingId(null);
    }
  }

  async function handleCopy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      pushToast({ title: 'Token copied to clipboard', tone: 'success' });
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }

  const effectiveDefaultTypeOptions =
    board.allowed_item_types.length > 0
      ? orgItemTypes.filter((t) => board.allowed_item_types.includes(t.slug))
      : orgItemTypes;

  const restrictWouldLockOut = wouldSelfLockOut(
    board.allowed_team_ids ?? [],
    board.allowed_user_ids ?? []
  );

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      labelledBy="board-settings-title"
      panelClassName="w-full max-w-2xl h-[min(84vh,760px)] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-xl overflow-hidden outline-none"
    >
      {/* Pinned Header */}
      <div className="shrink-0 flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-5 sm:px-6 py-4">
        <div className="flex items-center gap-2 min-w-0">
          <Settings className="h-4 w-4 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
          <h2
            id="board-settings-title"
            className="text-base font-semibold text-slate-900 dark:text-slate-100 truncate"
          >
            Board Settings — {board.name}
          </h2>
        </div>
        <ModalCloseButton onClick={onClose} />
      </div>

      {/* Pinned Tabs */}
      {canManageBoard && (
        <div className="shrink-0 border-b border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#232A33] px-5 sm:px-6 py-2">
          <div className="flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#1E242B] p-1">
            <button
              type="button"
              onClick={() => setActiveTab('general')}
              className={`flex-1 inline-flex items-center justify-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                activeTab === 'general'
                  ? 'bg-[#F8F9FA] dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'
              }`}
            >
              <Settings className="h-3.5 w-3.5" />
              General &amp; Fields
            </button>
            <button
              type="button"
              onClick={() => setActiveTab('automation')}
              className={`flex-1 inline-flex items-center justify-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                activeTab === 'automation'
                  ? 'bg-[#F8F9FA] dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'
              }`}
            >
              Automation
            </button>
            <button
              type="button"
              onClick={() => setActiveTab('webhooks')}
              className={`flex-1 inline-flex items-center justify-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                activeTab === 'webhooks'
                  ? 'bg-[#F8F9FA] dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'
              }`}
            >
              <Webhook className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
              Webhooks
            </button>
            <button
              type="button"
              onClick={() => setActiveTab('audit')}
              className={`flex-1 inline-flex items-center justify-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                activeTab === 'audit'
                  ? 'bg-[#F8F9FA] dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'
              }`}
            >
              <ShieldCheck className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
              Audit Log
            </button>
          </div>
        </div>
      )}

      {/* Pinned Error Banner */}
      {error && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 border-b border-red-200 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-5 sm:px-6 py-2 text-xs text-red-700 dark:text-red-300"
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

      {/* Scrollable Body */}
      <div className="flex-1 overflow-y-auto p-5 sm:p-6 space-y-6">
        {activeTab === 'automation' && canManageBoard ? (
          <BoardAutomationPanel
            boardId={board.id}
            columns={columns}
            itemTypes={orgItemTypes}
            members={members}
            teams={teams}
            onBoardChanged={onBoardUpdated}
            onTemplatesChanged={() => onTemplatesChanged?.()}
            onToast={(title) => pushToast({ title, tone: 'success' })}
          />
        ) : activeTab === 'webhooks' && canManageBoard ? (
          <OutboundWebhooksPanel scope="board" board={board} />
        ) : activeTab === 'audit' && canManageBoard ? (
          <div className="space-y-4">
            <p className="text-xs text-slate-500 dark:text-slate-400">
              Append-only, tamper-resistant history of every comment and board
              note creation, edit, and deletion (including evidence from deleted
              cards).
            </p>

            {/* Audit Filters */}
            <div className="flex flex-wrap items-center gap-2">
              <div className="flex items-center gap-1">
                {(['all', 'item_comment', 'board_message'] as const).map(
                  (f) => (
                    <button
                      key={f}
                      type="button"
                      onClick={() => setAuditFilter(f)}
                      className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors ${
                        auditFilter === f
                          ? 'bg-[#C59B27]/20 dark:bg-[#D4AF37]/25 text-[#8c6b12] dark:text-[#D4AF37]'
                          : 'border border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:border-[#C59B27]'
                      }`}
                    >
                      {f === 'all'
                        ? 'All'
                        : f === 'item_comment'
                          ? 'Card Comments'
                          : 'Board Notes'}
                    </button>
                  )
                )}
              </div>

              <select
                aria-label="Filter audit log by actor"
                value={auditActorId}
                onChange={(e) => setAuditActorId(e.target.value)}
                className="rounded-md border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#1E242B] px-2 py-1 text-[11px] text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
              >
                <option value="">All actors</option>
                {members.map((m) => (
                  <option key={m.user_id} value={m.user_id}>
                    {m.display_name}
                  </option>
                ))}
              </select>

              <div className="relative flex-1 min-w-[150px]">
                <Search className="pointer-events-none absolute left-2 top-1/2 h-3 w-3 -translate-y-1/2 text-slate-400" />
                <input
                  type="text"
                  value={auditSearch}
                  onChange={(e) => setAuditSearch(e.target.value)}
                  placeholder="Filter loaded revisions…"
                  aria-label="Filter loaded audit revisions"
                  className="w-full rounded-md border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#1E242B] pl-6 pr-2 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                />
              </div>

              <button
                type="button"
                disabled={loadingAudit}
                onClick={() => void loadAuditLog(auditFilter, auditActorId)}
                title="Refresh audit log"
                aria-label="Refresh audit log"
                className="rounded-md border border-slate-200 dark:border-slate-700 p-1.5 text-slate-500 hover:border-[#C59B27] hover:text-slate-800 dark:text-slate-300"
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${loadingAudit ? 'animate-spin' : ''}`}
                />
              </button>

              <div className="flex items-center gap-1.5">
                <a
                  href={api.boardCommunicationAuditExportUrl(board.id, 'csv', {
                    entity_type: auditFilter === 'all' ? undefined : auditFilter,
                    actor_user_id: auditActorId || undefined,
                  })}
                  download
                  className="inline-flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27] hover:text-[#8c6b12] dark:hover:text-[#D4AF37]"
                >
                  <Download className="h-3 w-3" />
                  Export CSV
                </a>
                <a
                  href={api.boardCommunicationAuditExportUrl(board.id, 'json', {
                    entity_type: auditFilter === 'all' ? undefined : auditFilter,
                    actor_user_id: auditActorId || undefined,
                  })}
                  download
                  className="inline-flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27] hover:text-[#8c6b12] dark:hover:text-[#D4AF37]"
                >
                  <Download className="h-3 w-3" />
                  Export JSON
                </a>
              </div>
            </div>

            {loadingAudit ? (
              <p className="py-8 text-center text-xs text-slate-400">
                Loading immutable revision timeline…
              </p>
            ) : !auditData || filteredAuditRevisions.length === 0 ? (
              <p className="rounded-lg border border-dashed border-slate-300 dark:border-slate-700 p-6 text-center text-xs text-slate-500 dark:text-slate-400">
                {auditData && auditData.revisions.length > 0
                  ? 'No loaded revisions match your search.'
                  : 'No communication revisions recorded for this board yet.'}
              </p>
            ) : (
              <div className="space-y-2.5">
                {filteredAuditRevisions.map((rev) => {
                  const actionStyle =
                    rev.action === 'deleted'
                      ? 'bg-rose-100 text-rose-800 dark:bg-rose-950/60 dark:text-rose-300'
                      : rev.action === 'edited'
                        ? 'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300'
                        : 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300';
                  const cardTitle = rev.item_id
                    ? itemTitleById.get(rev.item_id)
                    : undefined;
                  return (
                    <div
                      key={rev.id}
                      className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3 space-y-2"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="font-mono text-[10px] text-slate-400">
                            #{rev.seq}
                          </span>
                          <span
                            className={`rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase ${actionStyle}`}
                          >
                            {rev.action}
                          </span>
                          <span className="rounded bg-slate-200/80 dark:bg-[#2A323D] px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300">
                            {rev.entity_type === 'item_comment'
                              ? 'Card Comment'
                              : 'Board Note'}
                          </span>
                          {rev.entity_type === 'item_comment' && rev.item_id && (
                            <span
                              title={cardTitle ?? rev.item_id}
                              className="max-w-[200px] truncate rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-1.5 py-0.5 text-[10px] font-medium text-slate-700 dark:text-slate-200"
                            >
                              Card: {cardTitle ?? 'Archived / deleted card'}
                            </span>
                          )}
                          <span className="font-semibold text-slate-800 dark:text-slate-100">
                            {rev.actor_display_name ?? 'Former member'}
                          </span>
                          {rev.actor_email && (
                            <span className="text-[10px] text-slate-400">
                              ({rev.actor_email})
                            </span>
                          )}
                        </div>
                        <span className="text-[10px] text-slate-400">
                          {new Date(rev.created_at).toLocaleString()}
                        </span>
                      </div>

                      {rev.reason && (
                        <p className="text-[10px] font-mono text-rose-700 dark:text-rose-300">
                          Reason: {rev.reason}
                        </p>
                      )}

                      {rev.action === 'edited' ? (
                        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                          <div className="rounded border border-rose-200/80 dark:border-rose-900/60 bg-rose-50/50 dark:bg-rose-950/20 p-2">
                            <p className="text-[10px] font-semibold uppercase text-rose-700 dark:text-rose-300 mb-0.5">
                              Before
                            </p>
                            <p className="text-xs text-slate-700 dark:text-slate-300 whitespace-pre-wrap break-words">
                              {rev.previous_body ?? ''}
                            </p>
                          </div>
                          <div className="rounded border border-emerald-200/80 dark:border-emerald-900/60 bg-emerald-50/50 dark:bg-emerald-950/20 p-2">
                            <p className="text-[10px] font-semibold uppercase text-emerald-700 dark:text-emerald-300 mb-0.5">
                              After
                            </p>
                            <p className="text-xs text-slate-700 dark:text-slate-300 whitespace-pre-wrap break-words">
                              {rev.new_body ?? ''}
                            </p>
                          </div>
                        </div>
                      ) : rev.action === 'deleted' ? (
                        <div className="rounded border border-rose-200/80 dark:border-rose-900/60 bg-rose-50/40 dark:bg-rose-950/20 p-2">
                          <p className="text-[10px] font-semibold uppercase text-rose-700 dark:text-rose-300 mb-0.5">
                            Preserved Content Prior to Deletion
                          </p>
                          <p className="text-xs text-slate-700 dark:text-slate-300 whitespace-pre-wrap break-words">
                            {rev.previous_body ?? ''}
                          </p>
                        </div>
                      ) : (
                        <p className="text-xs text-slate-700 dark:text-slate-300 whitespace-pre-wrap break-words">
                          {rev.new_body ?? ''}
                        </p>
                      )}
                    </div>
                  );
                })}

                {hasMoreAudit && auditData && auditData.revisions.length > 0 && (
                  <div className="flex justify-center pt-1">
                    <button
                      type="button"
                      disabled={loadingMoreAudit}
                      onClick={() => {
                        const oldestSeq =
                          auditData.revisions[auditData.revisions.length - 1]
                            ?.seq;
                        if (oldestSeq !== undefined) {
                          void loadAuditLog(
                            auditFilter,
                            auditActorId,
                            oldestSeq
                          );
                        }
                      }}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] hover:border-[#C59B27] px-3.5 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
                    >
                      {loadingMoreAudit ? 'Loading more…' : 'Load more'}
                    </button>
                  </div>
                )}
              </div>
            )}

            {auditData && auditData.deleted_attachments.length > 0 && (
              <div className="border-t border-slate-200 dark:border-slate-700 pt-4 space-y-2">
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  Soft-Deleted Attachments ({auditData.deleted_attachments.length}
                  )
                </h3>
                <div className="space-y-1.5">
                  {auditData.deleted_attachments.map((att) => (
                    <div
                      key={att.id}
                      className="flex items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2 text-xs"
                    >
                      <div className="min-w-0">
                        <p className="font-medium text-slate-800 dark:text-slate-100 truncate">
                          {att.original_filename}
                        </p>
                        <p className="text-[10px] text-slate-400">
                          {formatBytes(att.size_bytes)} · {att.content_type} ·
                          Deleted{' '}
                          {att.deleted_at
                            ? new Date(att.deleted_at).toLocaleString()
                            : ''}
                        </p>
                      </div>
                      <a
                        href={api.attachmentDownloadUrl(att.id, true)}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="inline-flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-600 px-2 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27] shrink-0"
                      >
                        <Download className="h-3 w-3" />
                        Audit Copy
                      </a>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        ) : (
          <>
            {/* Calm Health & Progress + Board Category */}
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 flex items-center justify-between gap-3">
                <div>
                  <p className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                    Health &amp; Progress Bar
                  </p>
                  <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
                    Show calm milestone &amp; triage bars in header.
                  </p>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-label="Toggle Health and Progress Bar"
                  aria-checked={board.gamification_enabled}
                  disabled={togglingGamification || !canManageBoard}
                  onClick={() =>
                    void onToggleGamification(!board.gamification_enabled)
                  }
                  className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors focus:outline-none focus:ring-2 focus:ring-[#C59B27]/60 disabled:opacity-50 ${
                    board.gamification_enabled
                      ? 'bg-[#C59B27] dark:bg-[#D4AF37]'
                      : 'bg-slate-300 dark:bg-slate-600'
                  }`}
                >
                  <span
                    className={`inline-block h-3.5 w-3.5 transform rounded-full bg-white dark:bg-[#1E242B] shadow-sm transition-transform ${
                      board.gamification_enabled
                        ? 'translate-x-4'
                        : 'translate-x-1'
                    }`}
                  />
                </button>
              </div>

              <div className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5">
                <label
                  htmlFor="board-settings-category"
                  className="block text-xs font-semibold text-slate-900 dark:text-slate-100 mb-1"
                >
                  Board Category
                </label>
                <select
                  id="board-settings-category"
                  disabled={!canManageBoard || settingsBusy}
                  value={board.category_id ?? ''}
                  onChange={(e) =>
                    void runBoardPatch(
                      { category_id: e.target.value || null },
                      'Board category updated'
                    )
                  }
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none disabled:opacity-50"
                >
                  <option value="">Uncategorized</option>
                  {categories.map((cat) => (
                    <option key={cat.id} value={cat.id}>
                      {cat.name}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            {/* Confidential Board Visibility & Access (Owner / Admin) */}
            {isOrgAdmin && (
              <div className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5">
                    <Lock className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
                    <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                      Confidential Access (Teams &amp; Named Members)
                    </h3>
                  </div>
                  <div className="inline-flex items-center gap-0.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-0.5 text-[11px]">
                    <button
                      type="button"
                      disabled={settingsBusy}
                      onClick={() => void handleVisibilityChange('org')}
                      className={`rounded-md px-2.5 py-1 font-medium transition-colors ${
                        board.visibility === 'org'
                          ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                          : 'text-slate-500 dark:text-slate-400'
                      }`}
                    >
                      Org-wide
                    </button>
                    {board.visibility === 'org' && restrictWouldLockOut ? (
                      <ConfirmAction
                        compact
                        tone="warning"
                        busy={settingsBusy}
                        confirmMessage="You are not in an allowed team/member list — restricting will lock you out!"
                        confirmLabel="Restrict anyway"
                        onConfirm={() =>
                          handleVisibilityChange('restricted', true)
                        }
                        triggerClassName="rounded-md px-2.5 py-1 font-medium text-slate-500 dark:text-slate-400 hover:text-amber-700 dark:hover:text-amber-300"
                        triggerLabel="Restricted"
                      />
                    ) : (
                      <button
                        type="button"
                        disabled={settingsBusy}
                        onClick={() => void handleVisibilityChange('restricted')}
                        className={`rounded-md px-2.5 py-1 font-medium transition-colors ${
                          board.visibility === 'restricted'
                            ? 'bg-[#C59B27]/20 text-[#8c6b12] dark:text-[#D4AF37]'
                            : 'text-slate-500 dark:text-slate-400'
                        }`}
                      >
                        Restricted
                      </button>
                    )}
                  </div>
                </div>

                {pendingSelfLockout && (
                  <div
                    role="alert"
                    className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-300 dark:border-amber-700/70 bg-amber-50 dark:bg-amber-950/40 px-3 py-2.5 text-xs text-amber-900 dark:text-amber-200"
                  >
                    <div className="flex items-start gap-2 min-w-0 flex-1">
                      <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400 mt-0.5" />
                      <span>{pendingSelfLockout.description}</span>
                    </div>
                    <div className="flex items-center gap-1.5 shrink-0">
                      <button
                        type="button"
                        disabled={settingsBusy}
                        onClick={() => setPendingSelfLockout(null)}
                        className="rounded-md border border-amber-400/70 bg-white dark:bg-[#1E242B] px-2.5 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200"
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        disabled={settingsBusy}
                        onClick={async () => {
                          const patch = pendingSelfLockout.patch;
                          setPendingSelfLockout(null);
                          await runBoardPatch(patch, 'Board access updated', true);
                        }}
                        className="rounded-md bg-amber-600 hover:bg-amber-700 px-2.5 py-1 text-[11px] font-semibold text-white disabled:opacity-50"
                      >
                        Proceed &amp; remove my access
                      </button>
                    </div>
                  </div>
                )}

                <p className="text-xs text-slate-500 dark:text-slate-400">
                  {board.visibility === 'org'
                    ? 'Visible to all members of the organization. Switch to Restricted to limit this board to specific departments or named collaborators (HR-safe).'
                    : 'Confidential: visible ONLY to members of the checked teams, checked named individuals, and the Organization Owner (non-member Admins cannot view this board).'}
                </p>

                {board.visibility === 'restricted' && (
                  <div className="space-y-3 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5">
                    <div>
                      <p className="text-[11px] font-semibold text-slate-700 dark:text-slate-200 mb-1.5">
                        Allowed Teams / Departments
                      </p>
                      {teams.length === 0 ? (
                        <p className="text-[11px] text-slate-400">
                          Create teams in Workspace Settings to grant team
                          access.
                        </p>
                      ) : (
                        <div className="flex flex-wrap gap-2">
                          {teams.map((t) => {
                            const checked = board.allowed_team_ids.includes(
                              t.id
                            );
                            return (
                              <label
                                key={t.id}
                                className={`inline-flex items-center gap-2 rounded-lg border px-2.5 py-1 text-xs cursor-pointer select-none transition-colors ${
                                  checked
                                    ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37] font-medium'
                                    : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] text-slate-700 dark:text-slate-200'
                                }`}
                              >
                                <input
                                  type="checkbox"
                                  disabled={settingsBusy}
                                  checked={checked}
                                  onChange={() =>
                                    void handleToggleAllowedTeam(t.id)
                                  }
                                  className="h-3.5 w-3.5 rounded accent-[#C59B27]"
                                />
                                <span>{t.name}</span>
                              </label>
                            );
                          })}
                        </div>
                      )}
                    </div>

                    <div className="border-t border-slate-200 dark:border-slate-700 pt-3 space-y-2">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <p className="text-[11px] font-semibold text-slate-700 dark:text-slate-200">
                          Named Individual Collaborators
                        </p>
                        {members.length > 5 && (
                          <div className="relative w-48">
                            <Search className="pointer-events-none absolute left-2 top-1/2 h-3 w-3 -translate-y-1/2 text-slate-400" />
                            <input
                              type="text"
                              value={memberSearch}
                              onChange={(e) => setMemberSearch(e.target.value)}
                              placeholder="Search people…"
                              aria-label="Search named collaborators"
                              className="w-full rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] pl-6 pr-2 py-0.5 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                            />
                          </div>
                        )}
                      </div>
                      <div className="flex flex-wrap gap-2 max-h-40 overflow-y-auto pr-1">
                        {filteredMembersForAccess.map((m) => {
                          const checked = (
                            board.allowed_user_ids ?? []
                          ).includes(m.user_id);
                          return (
                            <label
                              key={m.user_id}
                              title={`${m.display_name} (${m.email})`}
                              className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] cursor-pointer select-none transition-colors ${
                                checked
                                  ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37] font-medium'
                                  : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] text-slate-700 dark:text-slate-200'
                              }`}
                            >
                              <input
                                type="checkbox"
                                disabled={settingsBusy}
                                checked={checked}
                                onChange={() =>
                                  void handleToggleAllowedUser(m.user_id)
                                }
                                className="h-3.5 w-3.5 rounded accent-[#C59B27]"
                              />
                              <span>{m.display_name}</span>
                              <span className="text-[10px] text-slate-400 dark:text-slate-500">
                                ({m.email})
                              </span>
                            </label>
                          );
                        })}
                        {filteredMembersForAccess.length === 0 && (
                          <p className="text-[11px] text-slate-400">
                            No matching members.
                          </p>
                        )}
                      </div>
                    </div>
                  </div>
                )}
              </div>
            )}

            {/* Allowed Item Types & Default Type */}
            {canManageBoard && orgItemTypes.length > 0 && (
              <div className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5">
                    <Tag className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
                    <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                      Allowed Card Types
                    </h3>
                  </div>
                  {board.allowed_item_types.length > 0 && (
                    <button
                      type="button"
                      disabled={settingsBusy}
                      onClick={() =>
                        void runBoardPatch({ allowed_item_types: [] })
                      }
                      className="text-[11px] font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                    >
                      Allow all org types
                    </button>
                  )}
                </div>
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  {board.allowed_item_types.length === 0
                    ? 'All organization card types are available on this board. Check specific types below to focus this board.'
                    : 'Only the checked card types can be created or promoted on this board.'}
                </p>
                <div className="flex flex-wrap gap-2">
                  {orgItemTypes.map((t) => {
                    const checked = board.allowed_item_types.includes(t.slug);
                    return (
                      <label
                        key={t.slug}
                        className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs cursor-pointer select-none ${
                          checked
                            ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37] font-medium'
                            : 'border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] text-slate-700 dark:text-slate-200'
                        }`}
                      >
                        <input
                          type="checkbox"
                          disabled={settingsBusy}
                          checked={checked}
                          onChange={() =>
                            void handleToggleAllowedItemType(t.slug)
                          }
                          className="h-3.5 w-3.5 rounded accent-[#C59B27]"
                        />
                        <span>{t.label}</span>
                      </label>
                    );
                  })}
                </div>
                <div className="flex items-center gap-2 pt-1">
                  <label
                    htmlFor="board-default-card-type"
                    className="text-xs font-medium text-slate-600 dark:text-slate-300"
                  >
                    Default new card type:
                  </label>
                  <select
                    id="board-default-card-type"
                    disabled={settingsBusy}
                    value={board.default_item_type ?? ''}
                    onChange={(e) =>
                      void runBoardPatch({
                        default_item_type: e.target.value || null,
                      })
                    }
                    className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    <option value="">Default (Task)</option>
                    {effectiveDefaultTypeOptions.map((t) => (
                      <option key={t.slug} value={t.slug}>
                        {t.label}
                      </option>
                    ))}
                  </select>
                </div>
              </div>
            )}

            {/* Per-Board Custom Fields Manager */}
            <div className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5">
                  <SlidersHorizontal className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    Custom Fields ({customFields.length} / 20)
                  </h3>
                </div>
              </div>

              {!canManageBoard ? (
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  Only organization admins or restricted-board department
                  leads/co-managers can edit custom fields.
                </p>
              ) : (
                <>
                  {customFields.length > 0 && (
                    <div className="space-y-1.5">
                      {customFields.map((cf) => (
                        <div
                          key={cf.id}
                          className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                        >
                          <div className="min-w-0">
                            <div className="flex items-center gap-2">
                              <span className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                                {cf.label}
                              </span>
                              <code className="rounded bg-slate-200/80 dark:bg-[#2A323D] px-1.5 py-0.5 text-[10px] font-mono text-slate-600 dark:text-slate-300">
                                {cf.field_key}
                              </code>
                              <span className="rounded bg-slate-200/60 dark:bg-[#2A323D] px-1.5 py-0.5 text-[10px] capitalize text-slate-600 dark:text-slate-300">
                                {cf.field_type}
                              </span>
                            </div>
                            {cf.field_type === 'select' &&
                              cf.options.length > 0 && (
                                <p className="text-[10px] text-slate-500 dark:text-slate-400 mt-0.5 truncate">
                                  Options: {cf.options.join(', ')}
                                </p>
                              )}
                          </div>

                          <div className="flex items-center gap-3">
                            <label className="inline-flex items-center gap-1 text-[11px] text-slate-600 dark:text-slate-300 cursor-pointer">
                              <input
                                type="checkbox"
                                disabled={fieldBusy}
                                checked={cf.required}
                                onChange={() =>
                                  void handleToggleFieldFlag(cf, 'required')
                                }
                                className="h-3 w-3 accent-[#C59B27]"
                              />
                              <span>Required</span>
                            </label>
                            <label className="inline-flex items-center gap-1 text-[11px] text-slate-600 dark:text-slate-300 cursor-pointer">
                              <input
                                type="checkbox"
                                disabled={fieldBusy}
                                checked={cf.show_on_card}
                                onChange={() =>
                                  void handleToggleFieldFlag(cf, 'show_on_card')
                                }
                                className="h-3 w-3 accent-[#C59B27]"
                              />
                              <span>Card</span>
                            </label>
                            <ConfirmAction
                              compact
                              busy={fieldBusy}
                              confirmLabel="Delete"
                              onConfirm={() => handleDeleteCustomField(cf)}
                              triggerTitle="Delete custom field"
                              triggerAriaLabel={`Delete custom field ${cf.label}`}
                              triggerClassName="rounded p-1 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-40"
                              triggerLabel={<Trash2 className="h-3.5 w-3.5" />}
                            />
                          </div>
                        </div>
                      ))}
                    </div>
                  )}

                  {customFields.length < 20 && (
                    <form
                      onSubmit={handleCreateCustomField}
                      className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3 space-y-2.5"
                    >
                      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                        <input
                          type="text"
                          required
                          maxLength={60}
                          value={newFieldLabel}
                          onChange={(e) => setNewFieldLabel(e.target.value)}
                          placeholder="Label (e.g. Role Level)"
                          className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                        />
                        <input
                          type="text"
                          maxLength={40}
                          value={newFieldKey}
                          onChange={(e) => setNewFieldKey(e.target.value)}
                          placeholder="Key (auto, e.g. role_level)"
                          className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs font-mono text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                        />
                        <select
                          aria-label="New custom field type"
                          value={newFieldType}
                          onChange={(e) =>
                            setNewFieldType(e.target.value as CustomFieldType)
                          }
                          className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                        >
                          <option value="text">Text</option>
                          <option value="number">Number</option>
                          <option value="date">Date</option>
                          <option value="select">Select (dropdown)</option>
                          <option value="checkbox">Checkbox</option>
                        </select>
                      </div>

                      {newFieldType === 'select' && (
                        <input
                          type="text"
                          required
                          value={newFieldOptions}
                          onChange={(e) => setNewFieldOptions(e.target.value)}
                          placeholder="Comma-separated options (e.g. Junior, Mid, Senior, Staff)"
                          className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                        />
                      )}

                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex items-center gap-3 text-xs text-slate-600 dark:text-slate-300">
                          <label className="inline-flex items-center gap-1.5 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={newFieldRequired}
                              onChange={(e) =>
                                setNewFieldRequired(e.target.checked)
                              }
                              className="h-3.5 w-3.5 accent-[#C59B27]"
                            />
                            <span>Required</span>
                          </label>
                          <label className="inline-flex items-center gap-1.5 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={newFieldShowOnCard}
                              onChange={(e) =>
                                setNewFieldShowOnCard(e.target.checked)
                              }
                              className="h-3.5 w-3.5 accent-[#C59B27]"
                            />
                            <span>Show on card</span>
                          </label>
                        </div>
                        <button
                          type="submit"
                          disabled={fieldBusy}
                          className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                        >
                          <Plus className="h-3.5 w-3.5" />
                          Add Field
                        </button>
                      </div>
                    </form>
                  )}
                </>
              )}
            </div>

            {/* Custom Columns Manager */}
            <div className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
              <div className="flex items-center gap-1.5">
                <Columns3 className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  Custom Columns
                </h3>
              </div>

              {!canManageBoard ? (
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  Only organization admins or restricted-board department
                  leaders/co-managers can customize board columns.
                </p>
              ) : (
                <>
                  <div className="space-y-1.5">
                    {columns.map((col, idx) => (
                      <div
                        key={col.id}
                        className="flex flex-wrap items-center gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                      >
                        <input
                          type="text"
                          aria-label={`Column name for ${col.name}`}
                          value={columnNameDrafts[col.id] ?? col.name}
                          onChange={(e) =>
                            setColumnNameDrafts((prev) => ({
                              ...prev,
                              [col.id]: e.target.value,
                            }))
                          }
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') {
                              e.preventDefault();
                              e.currentTarget.blur();
                            }
                          }}
                          onBlur={() => void handleSaveColumnName(col)}
                          className="flex-1 min-w-[140px] rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                        />

                        <label className="inline-flex items-center gap-1.5 text-[11px] text-slate-600 dark:text-slate-300 cursor-pointer select-none">
                          <input
                            type="checkbox"
                            disabled={columnBusy}
                            checked={col.is_done_column}
                            onChange={() => void handleToggleColumnDone(col)}
                            className="h-3.5 w-3.5 rounded accent-emerald-600"
                          />
                          <span>Done</span>
                        </label>

                        <div className="flex items-center gap-1">
                          <button
                            type="button"
                            disabled={columnBusy || idx === 0}
                            title="Move column left"
                            aria-label={`Move ${col.name} left`}
                            onClick={() => void handleMoveColumn(col, -1)}
                            className="rounded p-1 text-slate-500 hover:bg-slate-200 dark:hover:bg-[#2A323D] disabled:opacity-30"
                          >
                            <ArrowLeft className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            disabled={columnBusy || idx === columns.length - 1}
                            title="Move column right"
                            aria-label={`Move ${col.name} right`}
                            onClick={() => void handleMoveColumn(col, 1)}
                            className="rounded p-1 text-slate-500 hover:bg-slate-200 dark:hover:bg-[#2A323D] disabled:opacity-30"
                          >
                            <ArrowRight className="h-3.5 w-3.5" />
                          </button>
                          <ConfirmAction
                            compact
                            busy={columnBusy}
                            confirmLabel="Delete"
                            onConfirm={() => handleDeleteColumn(col)}
                            triggerTitle="Delete column (must be empty)"
                            triggerAriaLabel={`Delete column ${col.name}`}
                            triggerClassName="rounded p-1 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-40"
                            triggerLabel={<Trash2 className="h-3.5 w-3.5" />}
                          />
                        </div>
                      </div>
                    ))}
                  </div>

                  <form
                    onSubmit={handleAddColumn}
                    className="flex flex-wrap items-center gap-2"
                  >
                    <input
                      type="text"
                      required
                      value={newColumnName}
                      onChange={(e) => setNewColumnName(e.target.value)}
                      placeholder="New column name (e.g. Background Check)"
                      className="flex-1 min-w-[180px] rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                    <label className="inline-flex items-center gap-1.5 text-xs text-slate-600 dark:text-slate-300 cursor-pointer select-none">
                      <input
                        type="checkbox"
                        checked={newColumnDone}
                        onChange={(e) => setNewColumnDone(e.target.checked)}
                        className="h-3.5 w-3.5 rounded accent-emerald-600"
                      />
                      <span>Done column</span>
                    </label>
                    <button
                      type="submit"
                      disabled={columnBusy}
                      className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                    >
                      <Plus className="h-3.5 w-3.5" />
                      Add Column
                    </button>
                  </form>
                </>
              )}
            </div>

            {/* External Feedback Intake Tokens (Owner / Admin) */}
            {isOrgAdmin && (
              <div className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
                <div className="flex items-center gap-1.5">
                  <KeyRound className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    External Feedback Intake Tokens
                  </h3>
                </div>
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  Generate Bearer tokens for in-game bug reporters or web forms
                  to submit feedback directly to{' '}
                  <code className="rounded bg-slate-100 dark:bg-[#1E242B] px-1 py-0.5 font-mono text-[11px]">
                    POST /api/v1/intake
                  </code>
                  . Plaintext tokens are shown only once.
                </p>

                <form onSubmit={handleCreateToken} className="flex gap-2">
                  <input
                    type="text"
                    required
                    maxLength={100}
                    value={label}
                    onChange={(e) => setLabel(e.target.value)}
                    placeholder="Steam Playtest In-Game Reporter"
                    className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  />
                  <button
                    type="submit"
                    disabled={creating}
                    className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    {creating ? 'Creating…' : 'Create Token'}
                  </button>
                </form>

                {newPlaintextToken && (
                  <div className="rounded-lg border border-[#C59B27]/60 bg-[#C59B27]/10 dark:bg-[#D4AF37]/10 p-3 space-y-2">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                        Copy this token now — it will not be shown again
                      </span>
                      <button
                        type="button"
                        onClick={() => void handleCopy(newPlaintextToken)}
                        className="inline-flex items-center gap-1 rounded-md border border-[#C59B27]/60 px-2 py-0.5 text-[11px] font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:bg-[#C59B27]/15"
                      >
                        {copied ? (
                          <>
                            <Check className="h-3 w-3" /> Copied
                          </>
                        ) : (
                          <>
                            <Copy className="h-3 w-3" /> Copy
                          </>
                        )}
                      </button>
                    </div>
                    <code className="block break-all rounded bg-white dark:bg-[#1E242B] p-2 font-mono text-[11px] text-slate-900 dark:text-slate-100 border border-slate-200 dark:border-slate-700">
                      {newPlaintextToken}
                    </code>
                  </div>
                )}

                <div className="space-y-1.5 pt-1">
                  {loadingTokens ? (
                    <p className="text-xs text-slate-500 dark:text-slate-400 py-3 text-center">
                      Loading tokens…
                    </p>
                  ) : tokens.length === 0 ? (
                    <p className="rounded-lg border border-dashed border-slate-200 dark:border-slate-700 py-4 text-center text-xs text-slate-500 dark:text-slate-400">
                      No intake tokens created for this board yet.
                    </p>
                  ) : (
                    tokens.map((tok) => (
                      <div
                        key={tok.id}
                        className="flex items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                      >
                        <div className="min-w-0">
                          <div className="flex items-center gap-2">
                            <span className="text-xs font-medium text-slate-900 dark:text-slate-100 truncate">
                              {tok.label}
                            </span>
                            <span
                              className={`rounded-full px-1.5 py-0.5 text-[10px] font-semibold ${
                                tok.is_active
                                  ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
                                  : 'bg-slate-200 text-slate-600 dark:bg-slate-700 dark:text-slate-400'
                              }`}
                            >
                              {tok.is_active ? 'Active' : 'Revoked'}
                            </span>
                          </div>
                          <p className="text-[10px] font-mono text-slate-500 dark:text-slate-400">
                            Created{' '}
                            {new Date(tok.created_at).toLocaleDateString()}
                          </p>
                        </div>

                        {tok.is_active && (
                          <ConfirmAction
                            compact
                            busy={revokingId === tok.id}
                            confirmLabel="Revoke"
                            onConfirm={() => handleRevoke(tok)}
                            triggerClassName="inline-flex items-center gap-1 rounded-md border border-red-300 dark:border-red-800/80 px-2 py-1 text-[11px] font-medium text-red-700 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50"
                            triggerLabel={
                              <>
                                <Trash2 className="h-3 w-3" />
                                {revokingId === tok.id ? 'Revoking…' : 'Revoke'}
                              </>
                            }
                          />
                        )}
                      </div>
                    ))
                  )}
                </div>
              </div>
            )}

            {/* Board Data Export (CSV / JSON) */}
            <div className="border-t border-slate-200 dark:border-slate-700 pt-5 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-700 dark:text-slate-200 flex items-center gap-1.5">
                    <Download className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                    Export Board Data
                  </h3>
                  <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
                    Download this board&apos;s cards and metadata as formula-safe CSV or structured JSON.
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <a
                    href={api.boardExportUrl(board.id, 'csv', exportIncludeArchived)}
                    download
                    className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27] hover:text-[#8c6b12] dark:hover:text-[#D4AF37] transition-colors"
                  >
                    <Download className="h-3.5 w-3.5" />
                    Export CSV
                  </a>
                  <a
                    href={api.boardExportUrl(board.id, 'json', exportIncludeArchived)}
                    download
                    className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27] hover:text-[#8c6b12] dark:hover:text-[#D4AF37] transition-colors"
                  >
                    <Download className="h-3.5 w-3.5" />
                    Export JSON
                  </a>
                </div>
              </div>
              <label className="inline-flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300">
                <input
                  type="checkbox"
                  checked={exportIncludeArchived}
                  onChange={(e) => setExportIncludeArchived(e.target.checked)}
                  className="rounded border-slate-300 text-[#C59B27] focus:ring-[#C59B27]"
                />
                Include archived cards in export
              </label>
            </div>
          </>
        )}
      </div>
    </ModalShell>
  );
}
