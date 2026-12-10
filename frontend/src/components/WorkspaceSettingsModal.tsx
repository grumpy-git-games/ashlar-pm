import { useCallback, useEffect, useState } from 'react';
import {
  Bell,
  Building2,
  Check,
  Copy,
  Crown,
  Link2,
  Plus,
  Trash2,
  UserMinus,
  UserPlus,
  Users,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  AuthResponse,
  NotificationEventType,
  NotificationPreference,
  OrganizationInvite,
  OrganizationMembership,
  OrgMember,
  OrgRole,
  TeamWithMembers,
} from '../types';

export type WorkspaceTab = 'members' | 'invites' | 'teams' | 'notifications';

interface WorkspaceSettingsModalProps {
  open: boolean;
  initialTab?: WorkspaceTab;
  auth: AuthResponse;
  orgs: OrganizationMembership[];
  members: OrgMember[];
  teams: TeamWithMembers[];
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
    desc: 'Notify when another teammate assigns a task, bug, or deal directly to you.',
  },
  'team.leader_assigned': {
    label: 'Team Leader Designated',
    desc: 'Notify when an admin designates you as leader of a team.',
  },
  'item.comment_added': {
    label: 'Card Comment Added',
    desc: 'Notify when someone comments on a card you own or lead.',
  },
};

export function WorkspaceSettingsModal({
  open,
  initialTab = 'members',
  auth,
  orgs,
  members,
  teams,
  onClose,
  onSwitchOrg,
  onRefreshOrgData,
}: WorkspaceSettingsModalProps) {
  const [tab, setTab] = useState<WorkspaceTab>(initialTab);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Invites state
  const [invites, setInvites] = useState<OrganizationInvite[]>([]);
  const [inviteEmail, setInviteEmail] = useState('');
  const [inviteRole, setInviteRole] = useState<'member' | 'admin'>('member');
  const [createdInviteUrl, setCreatedInviteUrl] = useState<string | null>(null);
  const [copiedInvite, setCopiedInvite] = useState(false);

  // Teams state
  const [newTeamName, setNewTeamName] = useState('');
  const [newTeamDesc, setNewTeamDesc] = useState('');
  const [newTeamLeader, setNewTeamLeader] = useState('');
  const [addMemberSelection, setAddMemberSelection] = useState<
    Record<string, string>
  >({});

  // Notification preferences state
  const [prefs, setPrefs] = useState<NotificationPreference[]>([]);

  const isOrgAdmin = auth.role === 'owner' || auth.role === 'admin';

  useEffect(() => {
    if (open) {
      setTab(initialTab);
      setError(null);
      setCreatedInviteUrl(null);
    }
  }, [open, initialTab]);

  const loadInvites = useCallback(async () => {
    if (!isOrgAdmin) return;
    try {
      const list = await api.listOrgInvites();
      setInvites(list);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to load invites');
    }
  }, [isOrgAdmin]);

  const loadPrefs = useCallback(async () => {
    try {
      const list = await api.getNotificationPreferences();
      setPrefs(list);
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to load notification preferences'
      );
    }
  }, []);

  useEffect(() => {
    if (!open) return;
    if (tab === 'invites') {
      void loadInvites();
    } else if (tab === 'notifications') {
      void loadPrefs();
    }
  }, [open, tab, loadInvites, loadPrefs]);

  if (!open) return null;

  async function handleRoleChange(userId: string, role: OrgRole) {
    setBusy(true);
    setError(null);
    try {
      await api.updateOrgMemberRole(userId, role);
      await onRefreshOrgData();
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
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to remove member');
    } finally {
      setBusy(false);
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
      await api.createTeam({
        name: newTeamName.trim(),
        description: newTeamDesc.trim() || undefined,
        leader_user_id: newTeamLeader || null,
      });
      setNewTeamName('');
      setNewTeamDesc('');
      setNewTeamLeader('');
      await onRefreshOrgData();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to create team');
    } finally {
      setBusy(false);
    }
  }

  async function handleSetLeader(teamId: string, leaderUserId: string) {
    setBusy(true);
    setError(null);
    try {
      await api.updateTeam(teamId, {
        leader_user_id: leaderUserId || null,
      });
      await onRefreshOrgData();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update team leader'
      );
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
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to delete team');
    } finally {
      setBusy(false);
    }
  }

  async function handleAddTeamMember(teamId: string) {
    const userId = addMemberSelection[teamId];
    if (!userId) return;
    setBusy(true);
    setError(null);
    try {
      await api.addTeamMember(teamId, userId);
      setAddMemberSelection((prev) => ({ ...prev, [teamId]: '' }));
      await onRefreshOrgData();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to add team member'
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
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to remove team member'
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
      setTimeout(() => setCopiedInvite(false), 2000);
    } catch {
      setCopiedInvite(false);
    }
  }

  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/55 p-4">
      <div className="w-full max-w-2xl max-h-[90vh] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-xl overflow-hidden">
        <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-6 py-4">
          <div className="flex items-center gap-2">
            <Building2 className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              Workspace &amp; Teams — {auth.organization.name}
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 dark:hover:bg-[#1E242B] dark:hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Tabs */}
        <div className="flex items-center gap-1 border-b border-slate-200 dark:border-slate-700 px-6 pt-2 bg-[#F8F9FA] dark:bg-[#232A33]">
          {(
            [
              { id: 'members' as WorkspaceTab, label: 'Org & Members', icon: Building2 },
              ...(isOrgAdmin
                ? [{ id: 'invites' as WorkspaceTab, label: 'Invites', icon: Link2 }]
                : []),
              { id: 'teams' as WorkspaceTab, label: 'Teams', icon: Users },
              { id: 'notifications' as WorkspaceTab, label: 'Notifications', icon: Bell },
            ]
          ).map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              type="button"
              onClick={() => {
                setTab(id);
                setError(null);
              }}
              className={`inline-flex items-center gap-1.5 border-b-2 px-3 py-2 text-xs font-medium transition-colors ${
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

        <div className="flex-1 overflow-y-auto p-6 space-y-5">
          {error && (
            <div className="rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300">
              {error}
            </div>
          )}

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
                  <span className="font-semibold text-[#8c6b12] dark:text-[#D4AF37]">Owner</span> (full control &amp; ownership) ·{' '}
                  <span className="font-semibold text-sky-700 dark:text-sky-300">Admin</span> (invites, teams, custom columns &amp; intake tokens) ·{' '}
                  <span className="font-semibold text-slate-700 dark:text-slate-200">Member</span> (boards, cards, comments &amp; own-team roster if designated Team Leader).
                </div>
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400 mb-2">
                  Members ({members.length})
                </h3>
                <div className="space-y-2">
                  {members.map((m) => (
                    <div
                      key={m.user_id}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5"
                    >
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

                      <div className="flex items-center gap-2">
                        {isOrgAdmin ? (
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
                          <span className="rounded-full bg-slate-200/80 dark:bg-[#2A323D] px-2 py-0.5 text-[10px] font-semibold capitalize text-slate-700 dark:text-slate-300">
                            {m.role}
                          </span>
                        )}

                        {isOrgAdmin && m.user_id !== auth.user.id && (
                          <button
                            type="button"
                            disabled={busy}
                            title="Remove from organization"
                            onClick={() => void handleRemoveOrgMember(m.user_id)}
                            className="rounded-md p-1 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50"
                          >
                            <UserMinus className="h-3.5 w-3.5" />
                          </button>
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
                {invites.length === 0 ? (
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
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => void handleRevokeInvite(inv.id)}
                            className="inline-flex items-center gap-1 rounded-md border border-red-300 dark:border-red-800/80 px-2 py-1 text-[11px] font-medium text-red-700 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40"
                          >
                            <Trash2 className="h-3 w-3" />
                            Revoke
                          </button>
                        )}
                      </div>
                    );
                  })
                )}
              </div>
            </div>
          )}

          {/* TAB 3: Teams & Leaders */}
          {tab === 'teams' && (
            <div className="space-y-5">
              {isOrgAdmin && (
                <form
                  onSubmit={handleCreateTeam}
                  className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3"
                >
                  <p className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                    Create Team
                  </p>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                    <input
                      type="text"
                      required
                      value={newTeamName}
                      onChange={(e) => setNewTeamName(e.target.value)}
                      placeholder="Gameplay Engineering"
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                    <select
                      value={newTeamLeader}
                      onChange={(e) => setNewTeamLeader(e.target.value)}
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    >
                      <option value="">No designated leader</option>
                      {members.map((m) => (
                        <option key={m.user_id} value={m.user_id}>
                          Leader: {m.display_name}
                        </option>
                      ))}
                    </select>
                  </div>
                  <div className="flex gap-2">
                    <input
                      type="text"
                      value={newTeamDesc}
                      onChange={(e) => setNewTeamDesc(e.target.value)}
                      placeholder="Short description (optional)"
                      className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />
                    <button
                      type="submit"
                      disabled={busy}
                      className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                    >
                      <Plus className="h-3.5 w-3.5" />
                      Add Team
                    </button>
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
                    const canManageRoster =
                      isOrgAdmin || team.leader_user_id === auth.user.id;
                    const memberIds = new Set(team.members.map((m) => m.user_id));
                    const availableToAdd = members.filter(
                      (m) => !memberIds.has(m.user_id)
                    );

                    return (
                      <div
                        key={team.id}
                        className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3"
                      >
                        <div className="flex flex-wrap items-start justify-between gap-2">
                          <div>
                            <div className="flex items-center gap-2">
                              <h4 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                                {team.name}
                              </h4>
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

                          <div className="flex items-center gap-2">
                            {isOrgAdmin ? (
                              <>
                                <select
                                  aria-label={`Leader for ${team.name}`}
                                  disabled={busy}
                                  value={team.leader_user_id ?? ''}
                                  onChange={(e) =>
                                    void handleSetLeader(team.id, e.target.value)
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
                                <button
                                  type="button"
                                  disabled={busy}
                                  title="Delete team"
                                  onClick={() => void handleDeleteTeam(team.id)}
                                  className="rounded-md p-1 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40"
                                >
                                  <Trash2 className="h-3.5 w-3.5" />
                                </button>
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

                        {/* Team Roster */}
                        <div className="flex flex-wrap gap-1.5">
                          {team.members.length === 0 ? (
                            <span className="text-[11px] text-slate-400">
                              No members yet
                            </span>
                          ) : (
                            team.members.map((tm) => (
                              <span
                                key={tm.user_id}
                                className="inline-flex items-center gap-1.5 rounded-full border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2.5 py-0.5 text-[11px] text-slate-700 dark:text-slate-200"
                              >
                                {team.leader_user_id === tm.user_id && (
                                  <Crown className="h-3 w-3 text-[#C59B27] dark:text-[#D4AF37]" />
                                )}
                                <span>{tm.display_name}</span>
                                {canManageRoster && (
                                  <button
                                    type="button"
                                    disabled={busy}
                                    onClick={() =>
                                      void handleRemoveTeamMember(
                                        team.id,
                                        tm.user_id
                                      )
                                    }
                                    className="text-slate-400 hover:text-red-500"
                                    title={`Remove ${tm.display_name} from ${team.name}`}
                                  >
                                    <X className="h-3 w-3" />
                                  </button>
                                )}
                              </span>
                            ))
                          )}
                        </div>

                        {canManageRoster && availableToAdd.length > 0 && (
                          <div className="flex items-center gap-2 pt-1">
                            <select
                              value={addMemberSelection[team.id] ?? ''}
                              onChange={(e) =>
                                setAddMemberSelection((prev) => ({
                                  ...prev,
                                  [team.id]: e.target.value,
                                }))
                              }
                              className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1 text-[11px] text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                            >
                              <option value="">Add org member to {team.name}…</option>
                              {availableToAdd.map((m) => (
                                <option key={m.user_id} value={m.user_id}>
                                  {m.display_name} ({m.email})
                                </option>
                              ))}
                            </select>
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

          {/* TAB 4: Notification Channel Preferences */}
          {tab === 'notifications' && (
            <div className="space-y-3">
              <p className="text-xs text-slate-500 dark:text-slate-400">
                Configure calm in-app alerts now and opt-in channel flags for upcoming Email &amp; Discord/Slack bridges.
              </p>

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
                            { field: 'in_app_enabled', label: 'In-App' },
                            { field: 'email_enabled', label: 'Email' },
                            { field: 'chat_enabled', label: 'Chat' },
                          ] as const
                        ).map(({ field, label }) => (
                          <label
                            key={field}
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
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
