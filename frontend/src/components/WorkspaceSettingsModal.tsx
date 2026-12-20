import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Bell,
  Building2,
  Check,
  Copy,
  Crown,
  FolderKanban,
  KeyRound,
  Link2,
  Mail,
  Plus,
  Shield,
  Tag,
  Trash2,
  UserMinus,
  UserPlus,
  Users,
  Webhook,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  AccentColor,
  AuthResponse,
  BoardCategory,
  IntegrationsStatus,
  ItemTypeIconName,
  NotificationEventType,
  NotificationPreference,
  OrganizationInvite,
  OrganizationItemType,
  OrganizationMembership,
  OrgMember,
  OrgRole,
  TeamWithMembers,
} from '../types';
import { AccentColorPicker } from './AccentColorPicker';
import { ConfirmAction } from './ConfirmAction';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { OutboundWebhooksPanel } from './OutboundWebhooksPanel';
import { useToast } from './ToastProvider';
import {
  ACCENT_COLORS,
  getAccentAvatarClass,
  getAccentBadgeClass,
  getAccentDotClass,
  getItemTypeIcon,
  getUserInitials,
  ITEM_TYPE_ICON_OPTIONS,
} from '../utils/itemMeta';

function getDescendantTeamIds(
  rootId: string,
  allTeams: TeamWithMembers[]
): Set<string> {
  const childrenByParent = new Map<string, string[]>();
  for (const t of allTeams) {
    if (t.parent_team_id) {
      const list = childrenByParent.get(t.parent_team_id) ?? [];
      list.push(t.id);
      childrenByParent.set(t.parent_team_id, list);
    }
  }
  const descendants = new Set<string>();
  const stack = [...(childrenByParent.get(rootId) ?? [])];
  while (stack.length > 0) {
    const id = stack.pop()!;
    if (descendants.has(id)) continue;
    descendants.add(id);
    for (const child of childrenByParent.get(id) ?? []) {
      stack.push(child);
    }
  }
  return descendants;
}

export type WorkspaceTab =
  | 'members'
  | 'invites'
  | 'teams'
  | 'categories'
  | 'item_types'
  | 'integrations'
  | 'notifications';

interface WorkspaceSettingsModalProps {
  open: boolean;
  initialTab?: WorkspaceTab;
  auth: AuthResponse;
  orgs: OrganizationMembership[];
  members: OrgMember[];
  teams: TeamWithMembers[];
  categories: BoardCategory[];
  itemTypes: OrganizationItemType[];
  onClose: () => void;
  onSwitchOrg: (orgId: string) => Promise<void>;
  onRefreshOrgData: () => Promise<void>;
}

const EVENT_DESCRIPTIONS: Record<
  NotificationEventType,
  { label: string; desc: string }
> = {
  'team.task_unassigned': {
    label: 'Unassigned Team Task',
    desc: 'Alert Team Leader when a card enters their team without an individual assignee.',
  },
  'item.assigned': {
    label: 'Card Assigned to You',
    desc: 'Notify when another teammate assigns a card directly to you.',
  },
  'team.leader_assigned': {
    label: 'Team Leader Designated',
    desc: 'Notify when an admin designates you as leader of a team.',
  },
  'item.comment_added': {
    label: 'Card Comment Added',
    desc: 'Notify when someone comments on a card you own, watch, or lead.',
  },
  'item.mentioned': {
    label: 'Direct @Mention',
    desc: 'Notify when someone @mentions you or your team in a comment or board note.',
  },
  'board.message_posted': {
    label: 'Board Discussion Note',
    desc: 'Notify when a note or reply is posted in a board discussion you can access.',
  },
};

export function WorkspaceSettingsModal({
  open,
  initialTab = 'members',
  auth,
  orgs,
  members,
  teams,
  categories,
  itemTypes,
  onClose,
  onSwitchOrg,
  onRefreshOrgData,
}: WorkspaceSettingsModalProps) {
  const { pushToast } = useToast();
  const [tab, setTab] = useState<WorkspaceTab>(initialTab);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Invites state
  const [invites, setInvites] = useState<OrganizationInvite[]>([]);
  const [loadingInvites, setLoadingInvites] = useState(false);
  const [inviteEmail, setInviteEmail] = useState('');
  const [inviteRole, setInviteRole] = useState<'member' | 'admin'>('member');
  const [createdInviteUrl, setCreatedInviteUrl] = useState<string | null>(null);
  const [copiedInvite, setCopiedInvite] = useState(false);

  // Owner/admin-assisted one-time password reset link state
  const [createdResetLink, setCreatedResetLink] = useState<{
    memberName: string;
    url: string;
    expiresAt: string;
  } | null>(null);
  const [copiedResetLink, setCopiedResetLink] = useState(false);

  // Teams & department hierarchy state
  const [newTeamName, setNewTeamName] = useState('');
  const [newTeamType, setNewTeamType] = useState('Department');
  const [newTeamParentId, setNewTeamParentId] = useState('');
  const [newTeamDesc, setNewTeamDesc] = useState('');
  const [newTeamLeader, setNewTeamLeader] = useState('');
  const [newTeamColor, setNewTeamColor] = useState<AccentColor>('slate');
  const [addMemberSelection, setAddMemberSelection] = useState<
    Record<string, string>
  >({});
  const [addMemberRoleInput, setAddMemberRoleInput] = useState<
    Record<string, string>
  >({});
  const [memberRoleDrafts, setMemberRoleDrafts] = useState<
    Record<string, string>
  >({});

  // Categories state
  const [newCatName, setNewCatName] = useState('');
  const [newCatColor, setNewCatColor] = useState<AccentColor>('sky');
  const [catNameDrafts, setCatNameDrafts] = useState<Record<string, string>>(
    {}
  );

  // Item types state
  const [newTypeSlug, setNewTypeSlug] = useState('');
  const [newTypeLabel, setNewTypeLabel] = useState('');
  const [newTypeColor, setNewTypeColor] = useState<AccentColor>('emerald');
  const [newTypeIcon, setNewTypeIcon] =
    useState<ItemTypeIconName>('user-plus');
  const [newTypeBugFields, setNewTypeBugFields] = useState(false);
  const [newTypeStoryPoints, setNewTypeStoryPoints] = useState(false);
  const [newTypeDealFields, setNewTypeDealFields] = useState(false);
  const [newTypeDueDate, setNewTypeDueDate] = useState(true);
  const [newTypeContactLabel, setNewTypeContactLabel] = useState('');

  // Notification preferences state
  const [prefs, setPrefs] = useState<NotificationPreference[]>([]);
  const [loadingPrefs, setLoadingPrefs] = useState(false);
  const [integrationsStatus, setIntegrationsStatus] =
    useState<IntegrationsStatus | null>(null);

  const isOrgAdmin = auth.role === 'owner' || auth.role === 'admin';

  const teamNameById = useMemo(
    () => new Map(teams.map((t) => [t.id, t.name])),
    [teams]
  );

  useEffect(() => {
    setCreatedResetLink(null);
    setCopiedResetLink(false);
    if (open) {
      setTab(initialTab);
      setError(null);
      setCreatedInviteUrl(null);
    }
  }, [open, initialTab, auth.organization.id]);

  useEffect(() => {
    const drafts: Record<string, string> = {};
    for (const c of categories) {
      drafts[c.id] = c.name;
    }
    setCatNameDrafts(drafts);
  }, [categories]);

  useEffect(() => {
    const drafts: Record<string, string> = {};
    for (const t of teams) {
      for (const m of t.members) {
        drafts[`${t.id}:${m.user_id}`] = m.team_role;
      }
    }
    setMemberRoleDrafts(drafts);
  }, [teams]);

  const loadInvites = useCallback(async () => {
    if (!isOrgAdmin) return;
    setLoadingInvites(true);
    try {
      const list = await api.listOrgInvites();
      setInvites(list);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to load invites');
    } finally {
      setLoadingInvites(false);
    }
  }, [isOrgAdmin]);

  const loadPrefs = useCallback(async () => {
    setLoadingPrefs(true);
    try {
      const list = await api.getNotificationPreferences();
      setPrefs(list);
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to load notification preferences'
      );
    } finally {
      setLoadingPrefs(false);
    }
  }, []);

  const loadIntegrationsStatus = useCallback(async () => {
    try {
      const status = await api.getIntegrationsStatus();
      setIntegrationsStatus(status);
    } catch {
      setIntegrationsStatus(null);
    }
  }, []);

  useEffect(() => {
    if (!open) return;
    if (tab === 'invites') {
      void loadInvites();
    } else if (tab === 'notifications') {
      void loadPrefs();
      void loadIntegrationsStatus();
    } else if (tab === 'integrations') {
      void loadIntegrationsStatus();
    }
  }, [open, tab, loadInvites, loadPrefs, loadIntegrationsStatus]);

  async function handleRoleChange(userId: string, role: OrgRole) {
    setBusy(true);
    setError(null);
    try {
      await api.updateOrgMemberRole(userId, role);
      await onRefreshOrgData();
      pushToast({ title: 'Member role updated', tone: 'success' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to update role');
    } finally {
      setBusy(false);
    }
  }

  async function handleRemoveOrgMember(userId: string) {
    setBusy(true);
    setError(null);
    try {
      await api.removeOrgMember(userId);
      await onRefreshOrgData();
      pushToast({ title: 'Member removed from organization', tone: 'info' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to remove member');
    } finally {
      setBusy(false);
    }
  }

  async function handleGenerateResetLink(member: OrgMember) {
    setBusy(true);
    setError(null);
    try {
      const res = await api.createMemberPasswordResetLink(member.user_id);
      setCreatedResetLink({
        memberName: member.display_name,
        url: `${window.location.origin}${res.reset_path}`,
        expiresAt: res.expires_at,
      });
      setCopiedResetLink(false);
      pushToast({
        title: `Password reset link created for ${member.display_name}`,
        tone: 'success',
      });
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to generate password reset link'
      );
    } finally {
      setBusy(false);
    }
  }

  async function copyResetLink(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      setCopiedResetLink(true);
      pushToast({ title: 'Reset link copied to clipboard', tone: 'success' });
      setTimeout(() => setCopiedResetLink(false), 2000);
    } catch {
      setCopiedResetLink(false);
    }
  }

  async function handleCreateInvite(e: React.FormEvent) {
    e.preventDefault();
    if (!inviteEmail.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const res = await api.createOrgInvite({
        email: inviteEmail.trim(),
        role: inviteRole,
      });
      setCreatedInviteUrl(`${window.location.origin}${res.invite_path}`);
      setInviteEmail('');
      setCopiedInvite(false);
      await loadInvites();
      pushToast({ title: 'Invite link created', tone: 'success' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to create invite');
    } finally {
      setBusy(false);
    }
  }

  async function handleRevokeInvite(inviteId: string) {
    setBusy(true);
    setError(null);
    try {
      await api.revokeOrgInvite(inviteId);
      await loadInvites();
      pushToast({ title: 'Invitation revoked', tone: 'info' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to revoke invite');
    } finally {
      setBusy(false);
    }
  }

  async function handleCreateTeam(e: React.FormEvent) {
    e.preventDefault();
    if (!newTeamName.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const createdName = newTeamName.trim();
      await api.createTeam({
        name: createdName,
        description: newTeamDesc.trim() || undefined,
        team_type: newTeamType.trim() || 'team',
        parent_team_id: newTeamParentId || null,
        leader_user_id: newTeamLeader || null,
        color: newTeamColor,
      });
      setNewTeamName('');
      setNewTeamType('Department');
      setNewTeamParentId('');
      setNewTeamDesc('');
      setNewTeamLeader('');
      setNewTeamColor('slate');
      await onRefreshOrgData();
      pushToast({ title: `Created "${createdName}"`, tone: 'success' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to create team');
    } finally {
      setBusy(false);
    }
  }

  async function handleUpdateTeam(
    teamId: string,
    patch: Parameters<typeof api.updateTeam>[1]
  ) {
    setBusy(true);
    setError(null);
    try {
      await api.updateTeam(teamId, patch);
      await onRefreshOrgData();
      pushToast({ title: 'Team updated', tone: 'success' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to update team');
    } finally {
      setBusy(false);
    }
  }

  async function handleDeleteTeam(teamId: string) {
    setBusy(true);
    setError(null);
    try {
      await api.deleteTeam(teamId);
      await onRefreshOrgData();
      pushToast({ title: 'Team deleted', tone: 'info' });
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to delete team');
    } finally {
      setBusy(false);
    }
  }

  async function handleAddTeamMember(teamId: string) {
    const userId = addMemberSelection[teamId];
    if (!userId) return;
    const roleTitle = (addMemberRoleInput[teamId] ?? '').trim();
    setBusy(true);
    setError(null);
    try {
      await api.addTeamMember(teamId, userId, {
        team_role: roleTitle || undefined,
      });
      setAddMemberSelection((prev) => ({ ...prev, [teamId]: '' }));
      setAddMemberRoleInput((prev) => ({ ...prev, [teamId]: '' }));
      await onRefreshOrgData();
      pushToast({ title: 'Added member to team', tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to add team member'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleUpdateTeamMember(
    teamId: string,
    userId: string,
    patch: { team_role?: string; can_manage_roster?: boolean }
  ) {
    setBusy(true);
    setError(null);
    try {
      await api.updateTeamMember(teamId, userId, patch);
      await onRefreshOrgData();
      pushToast({
        title: patch.team_role ? 'Team title saved' : 'Co-manager status updated',
        tone: 'success',
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update team member'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleRemoveTeamMember(teamId: string, userId: string) {
    setBusy(true);
    setError(null);
    try {
      await api.removeTeamMember(teamId, userId);
      await onRefreshOrgData();
      pushToast({ title: 'Removed member from team', tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to remove team member'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleCreateCategory(e: React.FormEvent) {
    e.preventDefault();
    if (!newCatName.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const createdName = newCatName.trim();
      await api.createBoardCategory({
        name: createdName,
        color: newCatColor,
      });
      setNewCatName('');
      await onRefreshOrgData();
      pushToast({ title: `Added category "${createdName}"`, tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to create category'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleUpdateCategory(
    catId: string,
    patch: { name?: string; color?: AccentColor }
  ) {
    setBusy(true);
    setError(null);
    try {
      await api.updateBoardCategory(catId, patch);
      await onRefreshOrgData();
      pushToast({ title: 'Category updated', tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update category'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleDeleteCategory(catId: string) {
    setBusy(true);
    setError(null);
    try {
      await api.deleteBoardCategory(catId);
      await onRefreshOrgData();
      pushToast({ title: 'Category deleted', tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete category'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleCreateItemType(e: React.FormEvent) {
    e.preventDefault();
    const label = newTypeLabel.trim();
    const slug = (
      newTypeSlug.trim() ||
      label
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '_')
        .replace(/^[^a-z0-9]+/, '')
        .replace(/_+$/, '')
    ).slice(0, 32);
    if (!label || !slug) {
      setError('Card type label and lowercase slug are required');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.createItemType({
        slug,
        label,
        color: newTypeColor,
        icon: newTypeIcon,
        show_bug_fields: newTypeBugFields,
        show_story_points: newTypeStoryPoints,
        show_deal_fields: newTypeDealFields,
        show_due_date: newTypeDueDate,
        contact_field_label: newTypeContactLabel.trim() || undefined,
      });
      setNewTypeSlug('');
      setNewTypeLabel('');
      setNewTypeContactLabel('');
      await onRefreshOrgData();
      pushToast({ title: `Added card type "${label}"`, tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to create item type'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleToggleItemTypeFlag(
    it: OrganizationItemType,
    flag:
      | 'show_bug_fields'
      | 'show_story_points'
      | 'show_deal_fields'
      | 'show_due_date'
  ) {
    setBusy(true);
    setError(null);
    try {
      await api.updateItemType(it.id, { [flag]: !it[flag] });
      await onRefreshOrgData();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update item type'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleDeleteItemType(typeId: string) {
    setBusy(true);
    setError(null);
    try {
      await api.deleteItemType(typeId);
      await onRefreshOrgData();
      pushToast({ title: 'Card type deleted', tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete item type'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleTogglePref(
    eventType: NotificationEventType,
    field: 'in_app_enabled' | 'email_enabled' | 'chat_enabled',
    value: boolean
  ) {
    setBusy(true);
    setError(null);
    try {
      const updated = await api.updateNotificationPreferences({
        event_type: eventType,
        [field]: value,
      });
      setPrefs(updated);
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to update notification preference'
      );
    } finally {
      setBusy(false);
    }
  }

  async function copyText(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedInvite(true);
      pushToast({ title: 'Invite link copied to clipboard', tone: 'success' });
      setTimeout(() => setCopiedInvite(false), 2000);
    } catch {
      setCopiedInvite(false);
    }
  }

  const tabs: { id: WorkspaceTab; label: string; icon: typeof Building2 }[] = [
    { id: 'members', label: 'Org & Members', icon: Building2 },
    ...(isOrgAdmin ? [{ id: 'invites' as WorkspaceTab, label: 'Invites', icon: Link2 }] : []),
    { id: 'teams', label: 'Teams', icon: Users },
    { id: 'categories', label: 'Categories', icon: FolderKanban },
    { id: 'item_types', label: 'Card Types', icon: Tag },
    ...(isOrgAdmin
      ? [{ id: 'integrations' as WorkspaceTab, label: 'Integrations', icon: Webhook }]
      : []),
    { id: 'notifications', label: 'Notifications', icon: Bell },
  ];

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      labelledBy="workspace-settings-title"
      panelClassName="w-full max-w-3xl h-[min(84vh,760px)] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-xl overflow-hidden outline-none"
    >
      <div className="shrink-0 flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-6 py-4">
        <div className="flex items-center gap-2 min-w-0">
          <Building2 className="h-4 w-4 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
          <h2
            id="workspace-settings-title"
            className="text-base font-semibold text-slate-900 dark:text-slate-100 truncate"
          >
            Workspace Settings — {auth.organization.name}
          </h2>
        </div>
        <ModalCloseButton onClick={onClose} />
      </div>

      {/* Tabs */}
      <div className="shrink-0 flex items-center gap-1 overflow-x-auto border-b border-slate-200 dark:border-slate-700 px-6 pt-2 bg-[#F8F9FA] dark:bg-[#232A33]">
        {tabs.map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            type="button"
            onClick={() => {
              setTab(id);
              setError(null);
            }}
            className={`inline-flex shrink-0 items-center gap-1.5 border-b-2 px-3 py-2 text-xs font-medium transition-colors ${
              tab === id
                ? 'border-[#C59B27] dark:border-[#D4AF37] text-[#8c6b12] dark:text-[#D4AF37]'
                : 'border-transparent text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
            }`}
          >
            <Icon className="h-3.5 w-3.5" />
            {label}
          </button>
        ))}
      </div>

      {/* Pinned Error Banner above scroll body */}
      {error && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 border-b border-red-200 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-6 py-2 text-xs text-red-700 dark:text-red-300"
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

      <div className="flex-1 overflow-y-auto p-6 space-y-5">

          {/* TAB 1: Organizations & Members */}
          {tab === 'members' && (
            <div className="space-y-5">
              {orgs.length > 1 && (
                <div className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5">
                  <label className="block text-xs font-semibold text-slate-800 dark:text-slate-200 mb-1.5">
                    Active Organization
                  </label>
                  <select
                    value={auth.organization.id}
                    onChange={(e) => void onSwitchOrg(e.target.value)}
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    {orgs.map((o) => (
                      <option key={o.id} value={o.id}>
                        {o.name} ({o.role})
                      </option>
                    ))}
                  </select>
                </div>
              )}

              <div>
                <div className="mb-3 rounded-lg border border-slate-200/90 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5 text-[11px] text-slate-600 dark:text-slate-300 leading-relaxed">
                  <strong className="text-slate-800 dark:text-slate-100">Role guide:</strong>{' '}
                  <span className="font-semibold text-[#8c6b12] dark:text-[#D4AF37]">Owner</span> (full control &amp; break-glass recovery) ·{' '}
                  <span className="font-semibold text-sky-700 dark:text-sky-300">Admin</span> (invites, teams, categories, types &amp; accessible boards — cannot view confidential boards they are not a member of) ·{' '}
                  <span className="font-semibold text-slate-700 dark:text-slate-200">Member</span> (boards &amp; cards, plus roster/board customization for restricted boards they lead or co-manage).
                </div>
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400 mb-2">
                  Members ({members.length})
                </h3>

                {createdResetLink && (
                  <div className="mb-3 rounded-lg border border-[#C59B27]/60 bg-[#C59B27]/10 dark:bg-[#D4AF37]/10 p-3 space-y-2">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                        One-time password reset link for{' '}
                        {createdResetLink.memberName} (expires{' '}
                        {new Date(createdResetLink.expiresAt).toLocaleTimeString()}
                        ) — shown once
                      </span>
                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => void copyResetLink(createdResetLink.url)}
                          className="inline-flex items-center gap-1 rounded-md border border-[#C59B27]/60 px-2 py-0.5 text-[11px] font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:bg-[#C59B27]/15"
                        >
                          {copiedResetLink ? (
                            <>
                              <Check className="h-3 w-3" />
                              Copied
                            </>
                          ) : (
                            <>
                              <Copy className="h-3 w-3" />
                              Copy link
                            </>
                          )}
                        </button>
                        <button
                          type="button"
                          onClick={() => setCreatedResetLink(null)}
                          aria-label="Dismiss reset link"
                          className="rounded p-0.5 text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
                        >
                          <X className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                    <p className="font-mono text-[11px] break-all text-slate-800 dark:text-slate-200 bg-white/70 dark:bg-[#1E242B]/80 rounded px-2 py-1.5 border border-[#C59B27]/30">
                      {createdResetLink.url}
                    </p>
                  </div>
                )}

                <div className="space-y-2">
                  {members.map((m) => (
                    <div
                      key={m.user_id}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5"
                    >
                      <div className="flex items-center gap-2.5 min-w-0">
                        <span
                          className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-[10px] font-bold ${getAccentAvatarClass(m.color)}`}
                        >
                          {getUserInitials(m.display_name)}
                        </span>
                        <div className="min-w-0">
                          <p className="text-xs font-semibold text-slate-900 dark:text-slate-100 truncate">
                            {m.display_name}
                            {m.user_id === auth.user.id && (
                              <span className="ml-1.5 text-[10px] font-normal text-slate-500">
                                (you)
                              </span>
                            )}
                          </p>
                          <p className="text-[11px] text-slate-500 dark:text-slate-400 truncate">
                            {m.email}
                          </p>
                        </div>
                      </div>

                      <div className="flex items-center gap-2">
                        {isOrgAdmin &&
                        !(m.role === 'owner' && auth.role !== 'owner') ? (
                          <select
                            aria-label={`Role for ${m.display_name}`}
                            disabled={busy}
                            value={m.role}
                            onChange={(e) =>
                              void handleRoleChange(
                                m.user_id,
                                e.target.value as OrgRole
                              )
                            }
                            className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] capitalize text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                          >
                            {auth.role === 'owner' && (
                              <option value="owner">Owner</option>
                            )}
                            <option value="admin">Admin</option>
                            <option value="member">Member</option>
                          </select>
                        ) : (
                          <span
                            className={`rounded-full px-2 py-0.5 text-[10px] font-semibold capitalize ${
                              m.role === 'owner'
                                ? 'bg-[#C59B27]/20 text-[#8c6b12] dark:bg-[#D4AF37]/20 dark:text-[#D4AF37]'
                                : 'bg-slate-200/80 dark:bg-[#2A323D] text-slate-700 dark:text-slate-300'
                            }`}
                          >
                            {m.role}
                          </span>
                        )}

                        {isOrgAdmin &&
                          m.user_id !== auth.user.id &&
                          !auth.demo_mode &&
                          (auth.role === 'owner' || m.role === 'member') && (
                            <ConfirmAction
                              compact
                              busy={busy}
                              tone="warning"
                              confirmMessage="Generate 1-hour reset link?"
                              confirmLabel="Generate"
                              onConfirm={() => handleGenerateResetLink(m)}
                              triggerTitle={`Generate one-time password reset link for ${m.display_name}`}
                              triggerAriaLabel={`Generate password reset link for ${m.display_name}`}
                              triggerClassName="inline-flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-600 px-2 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 hover:border-[#C59B27] hover:text-[#8c6b12] dark:hover:text-[#D4AF37] disabled:opacity-50"
                              triggerLabel={
                                <>
                                  <KeyRound className="h-3 w-3" />
                                  <span className="hidden sm:inline">
                                    Reset Link
                                  </span>
                                </>
                              }
                            />
                          )}

                        {isOrgAdmin &&
                          m.user_id !== auth.user.id &&
                          !(m.role === 'owner' && auth.role !== 'owner') && (
                            <ConfirmAction
                              compact
                              busy={busy}
                              confirmLabel="Remove"
                              onConfirm={() =>
                                handleRemoveOrgMember(m.user_id)
                              }
                              triggerTitle={`Remove ${m.display_name} from organization`}
                              triggerAriaLabel={`Remove ${m.display_name} from organization`}
                              triggerClassName="rounded-md p-1 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50"
                              triggerLabel={<UserMinus className="h-3.5 w-3.5" />}
                            />
                          )}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}

          {/* TAB 2: Invites */}
          {tab === 'invites' && isOrgAdmin && (
            <div className="space-y-4">
              <form
                onSubmit={handleCreateInvite}
                className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3"
              >
                <p className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                  Generate Self-Hosted Invite Link
                </p>
                <div className="flex flex-wrap gap-2">
                  <input
                    type="email"
                    required
                    value={inviteEmail}
                    onChange={(e) => setInviteEmail(e.target.value)}
                    placeholder="teammate@studio.dev"
                    className="flex-1 min-w-[200px] rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  />
                  <select
                    value={inviteRole}
                    onChange={(e) =>
                      setInviteRole(e.target.value as 'member' | 'admin')
                    }
                    className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    <option value="member">Member</option>
                    <option value="admin">Admin</option>
                  </select>
                  <button
                    type="submit"
                    disabled={busy}
                    className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    Create Link
                  </button>
                </div>
              </form>

              {createdInviteUrl && (
                <div className="rounded-lg border border-[#C59B27]/60 bg-[#C59B27]/10 dark:bg-[#D4AF37]/10 p-3 space-y-2">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                      One-time invite link — copy and share securely
                    </span>
                    <button
                      type="button"
                      onClick={() => void copyText(createdInviteUrl)}
                      className="inline-flex items-center gap-1 rounded-md border border-[#C59B27]/60 px-2 py-0.5 text-[11px] font-medium text-[#8c6b12] dark:text-[#D4AF37]"
                    >
                      {copiedInvite ? (
                        <>
                          <Check className="h-3 w-3" /> Copied
                        </>
                      ) : (
                        <>
                          <Copy className="h-3 w-3" /> Copy Link
                        </>
                      )}
                    </button>
                  </div>
                  <code className="block break-all rounded bg-white dark:bg-[#1E242B] p-2 font-mono text-[11px] text-slate-900 dark:text-slate-100 border border-slate-200 dark:border-slate-700">
                    {createdInviteUrl}
                  </code>
                </div>
              )}

              <div className="space-y-2">
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
                  Invitations ({invites.length})
                </h3>
                {loadingInvites && invites.length === 0 ? (
                  <p className="py-6 text-center text-xs text-slate-400">
                    Loading invitations…
                  </p>
                ) : invites.length === 0 ? (
                  <p className="rounded-lg border border-dashed border-slate-200 dark:border-slate-700 py-4 text-center text-xs text-slate-500 dark:text-slate-400">
                    No invitations created yet.
                  </p>
                ) : (
                  invites.map((inv) => {
                    const expired =
                      !inv.accepted_at && Date.parse(inv.expires_at) <= Date.now();
                    const statusLabel = inv.accepted_at
                      ? 'Accepted'
                      : expired
                        ? 'Expired'
                        : 'Pending';
                    return (
                      <div
                        key={inv.id}
                        className="flex items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5"
                      >
                        <div className="min-w-0">
                          <div className="flex items-center gap-2">
                            <span className="text-xs font-medium text-slate-900 dark:text-slate-100 truncate">
                              {inv.email}
                            </span>
                            <span className="rounded bg-slate-200/80 dark:bg-[#2A323D] px-1.5 py-0.5 text-[10px] font-semibold capitalize text-slate-700 dark:text-slate-300">
                              {inv.role}
                            </span>
                            <span
                              className={`rounded-full px-1.5 py-0.5 text-[10px] font-semibold ${
                                inv.accepted_at
                                  ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
                                  : expired
                                    ? 'bg-slate-200 text-slate-600 dark:bg-slate-700 dark:text-slate-400'
                                    : 'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300'
                              }`}
                            >
                              {statusLabel}
                            </span>
                          </div>
                          <p className="text-[10px] font-mono text-slate-500 dark:text-slate-400">
                            Expires {new Date(inv.expires_at).toLocaleDateString()}
                          </p>
                        </div>

                        {!inv.accepted_at && (
                          <ConfirmAction
                            compact
                            busy={busy}
                            confirmLabel="Revoke"
                            onConfirm={() => handleRevokeInvite(inv.id)}
                            triggerClassName="inline-flex items-center gap-1 rounded-md border border-red-300 dark:border-red-800/80 px-2 py-1 text-[11px] font-medium text-red-700 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50"
                            triggerLabel={
                              <>
                                <Trash2 className="h-3 w-3" />
                                Revoke
                              </>
                            }
                          />
                        )}
                      </div>
                    );
                  })
                )}
              </div>
            </div>
          )}

          {/* TAB 3: Teams, Departments, Hierarchy & Co-Managers */}
          {tab === 'teams' && (
            <div className="space-y-5">
              {isOrgAdmin && (
                <form
                  onSubmit={handleCreateTeam}
                  className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3"
                >
                  <p className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                    Create Department or Team
                  </p>
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                    <input
                      type="text"
                      required
                      value={newTeamName}
                      onChange={(e) => setNewTeamName(e.target.value)}
                      placeholder="People & HR"
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                    <input
                      type="text"
                      maxLength={40}
                      value={newTeamType}
                      onChange={(e) => setNewTeamType(e.target.value)}
                      placeholder="Kind (Department, Squad…)"
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                    <select
                      value={newTeamParentId}
                      onChange={(e) => setNewTeamParentId(e.target.value)}
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    >
                      <option value="">Top-level (no parent)</option>
                      {teams.map((t) => (
                        <option key={t.id} value={t.id}>
                          Under: {t.name}
                        </option>
                      ))}
                    </select>
                  </div>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    <input
                      type="text"
                      value={newTeamDesc}
                      onChange={(e) => setNewTeamDesc(e.target.value)}
                      placeholder="Short description (optional)"
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                    <div className="flex gap-2">
                      <select
                        value={newTeamLeader}
                        onChange={(e) => setNewTeamLeader(e.target.value)}
                        className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                      >
                        <option value="">No designated leader</option>
                        {members.map((m) => (
                          <option key={m.user_id} value={m.user_id}>
                            Leader: {m.display_name}
                          </option>
                        ))}
                      </select>
                      <button
                        type="submit"
                        disabled={busy}
                        className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                      >
                        <Plus className="h-3.5 w-3.5" />
                        Add
                      </button>
                    </div>
                    <div className="pt-1 sm:col-span-2">
                      <AccentColorPicker
                        label="Team Accent Colour"
                        value={newTeamColor}
                        onChange={(c) => setNewTeamColor(c ?? 'slate')}
                        allowClear={false}
                        size="sm"
                      />
                    </div>
                  </div>
                </form>
              )}

              <div className="space-y-3">
                {teams.length === 0 ? (
                  <p className="rounded-lg border border-dashed border-slate-200 dark:border-slate-700 py-6 text-center text-xs text-slate-500 dark:text-slate-400">
                    No teams configured yet.
                  </p>
                ) : (
                  teams.map((team) => {
                    const isLeader = team.leader_user_id === auth.user.id;
                    const isCoManager = team.members.some(
                      (m) => m.user_id === auth.user.id && m.can_manage_roster
                    );
                    const canManageRoster =
                      isOrgAdmin || isLeader || isCoManager;
                    const canEditRoles = isOrgAdmin || isLeader;
                    const memberIds = new Set(
                      team.members.map((m) => m.user_id)
                    );
                    const availableToAdd = members.filter(
                      (m) => !memberIds.has(m.user_id)
                    );
                    const parentName = team.parent_team_id
                      ? teamNameById.get(team.parent_team_id)
                      : null;
                    const descendantIds = getDescendantTeamIds(team.id, teams);
                    const validParentTeams = teams.filter(
                      (t) => t.id !== team.id && !descendantIds.has(t.id)
                    );

                    return (
                      <div
                        key={team.id}
                        className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3"
                      >
                        <div className="flex flex-wrap items-start justify-between gap-2">
                          <div>
                            <div className="flex flex-wrap items-center gap-2">
                              <span
                                className={`h-2.5 w-2.5 shrink-0 rounded-full ${getAccentDotClass(team.color)}`}
                                aria-hidden="true"
                              />
                              <h4 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                                {team.name}
                              </h4>
                              <span className="rounded-full border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300">
                                {team.team_type}
                              </span>
                              {parentName && (
                                <span className="text-[10px] text-slate-500 dark:text-slate-400">
                                  Under {parentName}
                                </span>
                              )}
                              {team.unassigned_triage_count > 0 && (
                                <span className="rounded-full bg-[#C59B27]/20 px-2 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                                  {team.unassigned_triage_count} unassigned
                                </span>
                              )}
                            </div>
                            {team.description && (
                              <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
                                {team.description}
                              </p>
                            )}
                          </div>

                          <div className="flex flex-wrap items-center gap-1.5">
                            {isOrgAdmin ? (
                              <>
                                <select
                                  aria-label={`Colour for ${team.name}`}
                                  disabled={busy}
                                  value={team.color}
                                  onChange={(e) =>
                                    void handleUpdateTeam(team.id, {
                                      color: e.target.value as AccentColor,
                                    })
                                  }
                                  className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                                >
                                  {ACCENT_COLORS.map((c) => (
                                    <option key={c.value} value={c.value}>
                                      {c.label}
                                    </option>
                                  ))}
                                </select>
                                <select
                                  aria-label={`Parent for ${team.name}`}
                                  disabled={busy}
                                  value={team.parent_team_id ?? ''}
                                  onChange={(e) =>
                                    void handleUpdateTeam(team.id, {
                                      parent_team_id: e.target.value || null,
                                    })
                                  }
                                  className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                                >
                                  <option value="">Top-level</option>
                                  {validParentTeams.map((t) => (
                                    <option key={t.id} value={t.id}>
                                      Parent: {t.name}
                                    </option>
                                  ))}
                                </select>
                                <select
                                  aria-label={`Leader for ${team.name}`}
                                  disabled={busy}
                                  value={team.leader_user_id ?? ''}
                                  onChange={(e) =>
                                    void handleUpdateTeam(team.id, {
                                      leader_user_id: e.target.value || null,
                                    })
                                  }
                                  className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                                >
                                  <option value="">No leader</option>
                                  {members.map((m) => (
                                    <option key={m.user_id} value={m.user_id}>
                                      Lead: {m.display_name}
                                    </option>
                                  ))}
                                </select>
                                <ConfirmAction
                                  compact
                                  busy={busy}
                                  confirmLabel="Delete"
                                  onConfirm={() => handleDeleteTeam(team.id)}
                                  triggerTitle={`Delete team ${team.name}`}
                                  triggerAriaLabel={`Delete team ${team.name}`}
                                  triggerClassName="rounded-md p-1 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50"
                                  triggerLabel={<Trash2 className="h-3.5 w-3.5" />}
                                />
                              </>
                            ) : (
                              team.leader_user_id && (
                                <span className="inline-flex items-center gap-1 rounded-full bg-[#C59B27]/15 px-2 py-0.5 text-[10px] font-medium text-[#8c6b12] dark:text-[#D4AF37]">
                                  <Crown className="h-3 w-3" />
                                  {members.find(
                                    (m) => m.user_id === team.leader_user_id
                                  )?.display_name ?? 'Team Lead'}
                                </span>
                              )
                            )}
                          </div>
                        </div>

                        {/* Team Roster with member titles & co-manager flags */}
                        <div className="space-y-1.5">
                          {team.members.length === 0 ? (
                            <span className="text-[11px] text-slate-400">
                              No members yet
                            </span>
                          ) : (
                            team.members.map((tm) => {
                              const draftKey = `${team.id}:${tm.user_id}`;
                              const draftRole =
                                memberRoleDrafts[draftKey] ?? tm.team_role;
                              return (
                                <div
                                  key={tm.user_id}
                                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200/80 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-[11px]"
                                >
                                  <div className="flex items-center gap-1.5 min-w-0">
                                    <span
                                      className={`flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[8px] font-bold ${getAccentAvatarClass(tm.color)}`}
                                    >
                                      {getUserInitials(tm.display_name)}
                                    </span>
                                    {team.leader_user_id === tm.user_id && (
                                      <span title="Team Leader">
                                        <Crown className="h-3 w-3 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
                                      </span>
                                    )}
                                    <span className="font-medium text-slate-800 dark:text-slate-100 truncate">
                                      {tm.display_name}
                                    </span>
                                    {!canEditRoles && (
                                      <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] text-slate-600 dark:text-slate-300">
                                        {tm.team_role}
                                      </span>
                                    )}
                                    {tm.can_manage_roster && (
                                      <span className="inline-flex items-center gap-0.5 rounded bg-sky-100 dark:bg-sky-950/60 px-1.5 py-0.5 text-[10px] font-medium text-sky-700 dark:text-sky-300">
                                        <Shield className="h-2.5 w-2.5" />
                                        Co-manager
                                      </span>
                                    )}
                                  </div>

                                  <div className="flex items-center gap-2">
                                    {canEditRoles && (
                                      <>
                                        <input
                                          type="text"
                                          maxLength={50}
                                          aria-label={`Team role for ${tm.display_name}`}
                                          value={draftRole}
                                          onChange={(e) =>
                                            setMemberRoleDrafts((prev) => ({
                                              ...prev,
                                              [draftKey]: e.target.value,
                                            }))
                                          }
                                          onKeyDown={(e) => {
                                            if (e.key === 'Enter') {
                                              e.preventDefault();
                                              e.currentTarget.blur();
                                            }
                                          }}
                                          onBlur={() => {
                                            const trimmed = draftRole.trim();
                                            if (
                                              trimmed &&
                                              trimmed !== tm.team_role
                                            ) {
                                              void handleUpdateTeamMember(
                                                team.id,
                                                tm.user_id,
                                                { team_role: trimmed }
                                              );
                                            }
                                          }}
                                          placeholder="Role / Title"
                                          className="w-32 rounded border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-2 py-0.5 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                                        />
                                        <label className="inline-flex items-center gap-1 text-[10px] text-slate-600 dark:text-slate-300 cursor-pointer select-none">
                                          <input
                                            type="checkbox"
                                            disabled={busy}
                                            checked={tm.can_manage_roster}
                                            onChange={() =>
                                              void handleUpdateTeamMember(
                                                team.id,
                                                tm.user_id,
                                                {
                                                  can_manage_roster:
                                                    !tm.can_manage_roster,
                                                }
                                              )
                                            }
                                            className="h-3 w-3 accent-[#C59B27]"
                                          />
                                          <span>Co-mgr</span>
                                        </label>
                                      </>
                                    )}
                                    {canManageRoster &&
                                      (canEditRoles ||
                                        team.leader_user_id !== tm.user_id) && (
                                        <ConfirmAction
                                          compact
                                          busy={busy}
                                          confirmLabel="Remove"
                                          onConfirm={() =>
                                            handleRemoveTeamMember(
                                              team.id,
                                              tm.user_id
                                            )
                                          }
                                          triggerTitle={`Remove ${tm.display_name} from ${team.name}`}
                                          triggerAriaLabel={`Remove ${tm.display_name} from ${team.name}`}
                                          triggerClassName="text-slate-400 hover:text-red-500 disabled:opacity-40"
                                          triggerLabel={
                                            <X className="h-3.5 w-3.5" />
                                          }
                                        />
                                      )}
                                  </div>
                                </div>
                              );
                            })
                          )}
                        </div>

                        {canManageRoster && availableToAdd.length > 0 && (
                          <div className="flex flex-wrap items-center gap-2 pt-1">
                            <select
                              value={addMemberSelection[team.id] ?? ''}
                              onChange={(e) =>
                                setAddMemberSelection((prev) => ({
                                  ...prev,
                                  [team.id]: e.target.value,
                                }))
                              }
                              className="flex-1 min-w-[160px] rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                            >
                              <option value="">
                                Add org member to {team.name}…
                              </option>
                              {availableToAdd.map((m) => (
                                <option key={m.user_id} value={m.user_id}>
                                  {m.display_name} ({m.email})
                                </option>
                              ))}
                            </select>
                            <input
                              type="text"
                              maxLength={50}
                              value={addMemberRoleInput[team.id] ?? ''}
                              onChange={(e) =>
                                setAddMemberRoleInput((prev) => ({
                                  ...prev,
                                  [team.id]: e.target.value,
                                }))
                              }
                              placeholder="Title (e.g. Recruiter)"
                              className="w-36 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                            />
                            <button
                              type="button"
                              disabled={busy || !addMemberSelection[team.id]}
                              onClick={() => void handleAddTeamMember(team.id)}
                              className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27] px-2.5 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
                            >
                              <UserPlus className="h-3 w-3" />
                              Add
                            </button>
                          </div>
                        )}
                      </div>
                    );
                  })
                )}
              </div>
            </div>
          )}

          {/* TAB 4: Flexible Board Categories */}
          {tab === 'categories' && (
            <div className="space-y-4">
              <p className="text-xs text-slate-500 dark:text-slate-400">
                Organize boards across any department (Game Dev, Human Resources, Marketing, Operations, etc.).
              </p>

              {isOrgAdmin && (
                <form
                  onSubmit={handleCreateCategory}
                  className="flex flex-wrap items-center gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5"
                >
                  <input
                    type="text"
                    required
                    maxLength={60}
                    value={newCatName}
                    onChange={(e) => setNewCatName(e.target.value)}
                    placeholder="Category name (e.g. Human Resources)"
                    className="flex-1 min-w-[180px] rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  />
                  <select
                    value={newCatColor}
                    onChange={(e) =>
                      setNewCatColor(e.target.value as AccentColor)
                    }
                    className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  >
                    {ACCENT_COLORS.map((c) => (
                      <option key={c.value} value={c.value}>
                        {c.label}
                      </option>
                    ))}
                  </select>
                  <button
                    type="submit"
                    disabled={busy}
                    className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    Add Category
                  </button>
                </form>
              )}

              <div className="space-y-2">
                {categories.length === 0 ? (
                  <p className="rounded-lg border border-dashed border-slate-200 dark:border-slate-700 py-6 text-center text-xs text-slate-500 dark:text-slate-400">
                    No board categories defined yet.
                  </p>
                ) : (
                  categories.map((cat) => (
                    <div
                      key={cat.id}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5"
                    >
                      <div className="flex items-center gap-2 flex-1 min-w-[160px]">
                        <span
                          className={`h-2.5 w-2.5 rounded-full shrink-0 ${getAccentDotClass(cat.color)}`}
                        />
                        {isOrgAdmin ? (
                          <input
                            type="text"
                            maxLength={60}
                            value={catNameDrafts[cat.id] ?? cat.name}
                            onChange={(e) =>
                              setCatNameDrafts((prev) => ({
                                ...prev,
                                [cat.id]: e.target.value,
                              }))
                            }
                            onKeyDown={(e) => {
                              if (e.key === 'Enter') {
                                e.preventDefault();
                                e.currentTarget.blur();
                              }
                            }}
                            onBlur={() => {
                              const trimmed = (
                                catNameDrafts[cat.id] ?? cat.name
                              ).trim();
                              if (trimmed && trimmed !== cat.name) {
                                void handleUpdateCategory(cat.id, {
                                  name: trimmed,
                                });
                              }
                            }}
                            className="flex-1 rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                          />
                        ) : (
                          <span className="text-xs font-medium text-slate-900 dark:text-slate-100">
                            {cat.name}
                          </span>
                        )}
                      </div>

                      {isOrgAdmin && (
                        <div className="flex items-center gap-2">
                          <select
                            aria-label={`Color for ${cat.name}`}
                            disabled={busy}
                            value={cat.color}
                            onChange={(e) =>
                              void handleUpdateCategory(cat.id, {
                                color: e.target.value as AccentColor,
                              })
                            }
                            className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] text-slate-800 dark:text-slate-100"
                          >
                            {ACCENT_COLORS.map((c) => (
                              <option key={c.value} value={c.value}>
                                {c.label}
                              </option>
                            ))}
                          </select>
                          <ConfirmAction
                            compact
                            busy={busy}
                            confirmLabel="Delete"
                            onConfirm={() => handleDeleteCategory(cat.id)}
                            triggerTitle={`Delete category ${cat.name}`}
                            triggerAriaLabel={`Delete category ${cat.name}`}
                            triggerClassName="rounded-md p-1 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-40"
                            triggerLabel={<Trash2 className="h-3.5 w-3.5" />}
                          />
                        </div>
                      )}
                    </div>
                  ))
                )}
              </div>
            </div>
          )}

          {/* TAB 5: Customizable Organization Card Types */}
          {tab === 'item_types' && (
            <div className="space-y-4">
              <p className="text-xs text-slate-500 dark:text-slate-400">
                Customize card types for any workflow (e.g., Candidate, Onboarding, Policy, Campaign). System types (Task, Bug, Deal) are always available.
              </p>

              {isOrgAdmin && (
                <form
                  onSubmit={handleCreateItemType}
                  className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3"
                >
                  <p className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                    Create Custom Card Type
                  </p>
                  <div className="grid grid-cols-1 sm:grid-cols-4 gap-2">
                    <input
                      type="text"
                      required
                      maxLength={40}
                      value={newTypeLabel}
                      onChange={(e) => setNewTypeLabel(e.target.value)}
                      placeholder="Label (e.g. Candidate)"
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                    <input
                      type="text"
                      maxLength={32}
                      value={newTypeSlug}
                      onChange={(e) => setNewTypeSlug(e.target.value)}
                      placeholder="Slug (auto)"
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs font-mono text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                    <select
                      value={newTypeColor}
                      onChange={(e) =>
                        setNewTypeColor(e.target.value as AccentColor)
                      }
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1.5 text-xs text-slate-900 dark:text-slate-100"
                    >
                      {ACCENT_COLORS.map((c) => (
                        <option key={c.value} value={c.value}>
                          {c.label}
                        </option>
                      ))}
                    </select>
                    <select
                      value={newTypeIcon}
                      onChange={(e) =>
                        setNewTypeIcon(e.target.value as ItemTypeIconName)
                      }
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1.5 text-xs text-slate-900 dark:text-slate-100"
                    >
                      {ITEM_TYPE_ICON_OPTIONS.map((ic) => (
                        <option key={ic.value} value={ic.value}>
                          Icon: {ic.label}
                        </option>
                      ))}
                    </select>
                  </div>

                  <div className="flex flex-wrap items-center gap-3 text-xs text-slate-600 dark:text-slate-300">
                    <label className="inline-flex items-center gap-1.5 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={newTypeBugFields}
                        onChange={(e) => setNewTypeBugFields(e.target.checked)}
                        className="h-3.5 w-3.5 accent-[#C59B27]"
                      />
                      <span>Bug fields</span>
                    </label>
                    <label className="inline-flex items-center gap-1.5 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={newTypeStoryPoints}
                        onChange={(e) => setNewTypeStoryPoints(e.target.checked)}
                        className="h-3.5 w-3.5 accent-[#C59B27]"
                      />
                      <span>Story points</span>
                    </label>
                    <label className="inline-flex items-center gap-1.5 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={newTypeDealFields}
                        onChange={(e) => setNewTypeDealFields(e.target.checked)}
                        className="h-3.5 w-3.5 accent-[#C59B27]"
                      />
                      <span>Value / Deal fields</span>
                    </label>
                    <label className="inline-flex items-center gap-1.5 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={newTypeDueDate}
                        onChange={(e) => setNewTypeDueDate(e.target.checked)}
                        className="h-3.5 w-3.5 accent-[#C59B27]"
                      />
                      <span>Due date</span>
                    </label>
                  </div>

                  <div className="flex flex-wrap items-center gap-2">
                    <input
                      type="text"
                      maxLength={60}
                      value={newTypeContactLabel}
                      onChange={(e) => setNewTypeContactLabel(e.target.value)}
                      placeholder="Optional contact field label (e.g. Candidate / Employee)"
                      className="flex-1 min-w-[200px] rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                    <button
                      type="submit"
                      disabled={busy}
                      className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                    >
                      <Plus className="h-3.5 w-3.5" />
                      Add Type
                    </button>
                  </div>
                </form>
              )}

              <div className="space-y-2">
                {itemTypes.map((it) => {
                  const Icon = getItemTypeIcon(it.icon);
                  return (
                    <div
                      key={it.id}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5"
                    >
                      <div className="flex items-center gap-2 min-w-0">
                        <span
                          className={`inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[10px] font-semibold uppercase ${getAccentBadgeClass(it.color)}`}
                        >
                          <Icon className="h-3 w-3" />
                          {it.label}
                        </span>
                        <code className="text-[10px] font-mono text-slate-500 dark:text-slate-400">
                          {it.slug}
                        </code>
                        {it.is_system && (
                          <span className="rounded bg-slate-200 dark:bg-slate-700 px-1.5 py-0.5 text-[10px] text-slate-600 dark:text-slate-300">
                            System
                          </span>
                        )}
                      </div>

                      <div className="flex flex-wrap items-center gap-3 text-[11px] text-slate-600 dark:text-slate-300">
                        {(
                          [
                            { key: 'show_bug_fields', label: 'Bug' },
                            { key: 'show_story_points', label: 'Pts' },
                            { key: 'show_deal_fields', label: 'Value' },
                            { key: 'show_due_date', label: 'Due' },
                          ] as const
                        ).map(({ key, label }) => (
                          <label
                            key={key}
                            className="inline-flex items-center gap-1 cursor-pointer select-none"
                          >
                            <input
                              type="checkbox"
                              disabled={!isOrgAdmin || busy}
                              checked={it[key]}
                              onChange={() =>
                                void handleToggleItemTypeFlag(it, key)
                              }
                              className="h-3 w-3 accent-[#C59B27]"
                            />
                            <span>{label}</span>
                          </label>
                        ))}

                        {isOrgAdmin && !it.is_system && (
                          <ConfirmAction
                            compact
                            busy={busy}
                            confirmLabel="Delete"
                            onConfirm={() => handleDeleteItemType(it.id)}
                            triggerTitle="Delete custom card type (must be unused)"
                            triggerAriaLabel={`Delete card type ${it.label}`}
                            triggerClassName="rounded p-1 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-40"
                            triggerLabel={<Trash2 className="h-3.5 w-3.5" />}
                          />
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* TAB 6: Outbound Integrations (Discord / Slack / Generic Webhooks & SMTP Status) */}
          {tab === 'integrations' && isOrgAdmin && (
            <div className="space-y-4">
              <div
                className={`flex items-start gap-2.5 rounded-lg border px-3.5 py-2.5 text-xs ${
                  integrationsStatus?.smtp_configured
                    ? 'border-emerald-300 dark:border-emerald-800 bg-emerald-50 dark:bg-emerald-950/30 text-emerald-900 dark:text-emerald-200'
                    : 'border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] text-slate-600 dark:text-slate-300'
                }`}
              >
                <Mail className="h-4 w-4 shrink-0 mt-0.5 text-[#C59B27] dark:text-[#D4AF37]" />
                <div className="space-y-0.5">
                  <p className="font-semibold text-slate-900 dark:text-slate-100">
                    SMTP Email Delivery:{' '}
                    {integrationsStatus?.smtp_configured
                      ? 'Configured & Active'
                      : 'Not Configured on Server'}
                  </p>
                  <p className="text-[11px] opacity-90">
                    {integrationsStatus?.smtp_configured
                      ? `Organization invites and opted-in user email notifications are queued via the PostgreSQL outbox (links use ${integrationsStatus.public_base_url}).`
                      : 'Set SMTP_HOST and SMTP_FROM in your server .env / Docker Compose environment to enable optional outbound invite and notification emails.'}
                  </p>
                </div>
              </div>

              <OutboundWebhooksPanel scope="org" />
            </div>
          )}

          {/* TAB 7: Notification Channel Preferences */}
          {tab === 'notifications' && (
            <div className="space-y-3">
              <p className="text-xs text-slate-500 dark:text-slate-400">
                Configure calm in-app alerts and optional email delivery per event type.
              </p>

              {integrationsStatus && !integrationsStatus.smtp_configured && (
                <div className="flex items-start gap-2 rounded-lg border border-[#C59B27]/40 bg-[#C59B27]/10 dark:bg-[#D4AF37]/10 px-3 py-2 text-[11px] text-slate-700 dark:text-slate-200">
                  <Mail className="h-3.5 w-3.5 shrink-0 mt-0.5 text-[#8c6b12] dark:text-[#D4AF37]" />
                  <span>
                    Email toggles are saved and ready, but SMTP is not yet configured on this server (<code className="font-mono">SMTP_HOST</code> / <code className="font-mono">SMTP_FROM</code>). Emails will send automatically once an admin configures SMTP.
                  </span>
                </div>
              )}

              {loadingPrefs && prefs.length === 0 ? (
                <p className="py-8 text-center text-xs text-slate-400">
                  Loading notification preferences…
                </p>
              ) : (
              <div className="divide-y divide-slate-200 dark:divide-slate-700 rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B]">
                {prefs.map((p) => {
                  const meta = EVENT_DESCRIPTIONS[p.event_type];
                  return (
                    <div
                      key={p.event_type}
                      className="flex flex-wrap items-center justify-between gap-3 p-3.5"
                    >
                      <div className="min-w-0 flex-1">
                        <p className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                          {meta.label}
                        </p>
                        <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
                          {meta.desc}
                        </p>
                      </div>

                      <div className="flex items-center gap-4 text-[11px]">
                        {(
                          [
                            {
                              field: 'in_app_enabled',
                              label: 'In-App',
                              title: 'Show inside the Ashlar notifications bell',
                            },
                            {
                              field: 'email_enabled',
                              label: 'Email',
                              title:
                                'Send email when SMTP is configured on the server',
                            },
                            {
                              field: 'chat_enabled',
                              label: 'Chat / Outbound',
                              title:
                                'Preference flag for external chat channels (Discord/Slack webhooks configured in Integrations)',
                            },
                          ] as const
                        ).map(({ field, label, title }) => (
                          <label
                            key={field}
                            title={title}
                            className="inline-flex items-center gap-1.5 cursor-pointer select-none text-slate-700 dark:text-slate-300"
                          >
                            <input
                              type="checkbox"
                              disabled={busy}
                              checked={p[field]}
                              onChange={(e) =>
                                void handleTogglePref(
                                  p.event_type,
                                  field,
                                  e.target.checked
                                )
                              }
                              className="h-3.5 w-3.5 rounded border-slate-300 dark:border-slate-600 accent-[#C59B27]"
                            />
                            <span>{label}</span>
                          </label>
                        ))}
                      </div>
                    </div>
                  );
                })}
              </div>
              )}
            </div>
          )}
        </div>
    </ModalShell>
  );
}
