import {
  Building2,
  Crown,
  FileText,
  Inbox,
  Shield,
  TrendingDown,
  User,
  Users,
} from 'lucide-react';
import { AshlarIcon } from './AshlarIcon';
import { ModalCloseButton, ModalShell } from './ModalShell';
import type {
  AuthResponse,
  OrgMember,
  OrgRole,
  TeamWithMembers,
} from '../types';

interface WorkspaceGuideModalProps {
  open: boolean;
  auth: AuthResponse;
  members: OrgMember[];
  teams: TeamWithMembers[];
  untriagedFeedbackCount: number;
  teamTriageCount: number;
  onClose: () => void;
  onOpenWorkspaceSettings: (
    tab: 'members' | 'invites' | 'teams' | 'notifications'
  ) => void;
  onOpenTeamTriage: () => void;
  onOpenFeedbackTriage: () => void;
  onOpenReleaseNotes: () => void;
}

const ROLE_CARDS: Array<{
  role: OrgRole | 'team_leader';
  title: string;
  badgeClass: string;
  summary: string;
  capabilities: string[];
}> = [
  {
    role: 'owner',
    title: 'Owner',
    badgeClass:
      'bg-[#C59B27]/20 text-[#8c6b12] dark:bg-[#D4AF37]/20 dark:text-[#D4AF37]',
    summary: 'Full workspace authority, recovery access, and ownership control.',
    capabilities: [
      'Promote or demote admins, transfer ownership, and permanently delete cards',
      'Retains recovery access to confidential restricted boards (such as HR)',
      'Create/revoke invite links, teams, webhooks, custom columns & intake tokens',
    ],
  },
  {
    role: 'admin',
    title: 'Admin',
    badgeClass: 'bg-sky-100 text-sky-800 dark:bg-sky-950/60 dark:text-sky-300',
    summary: 'Day-to-day workspace and org-visible board administration.',
    capabilities: [
      'Generate copyable invite links, manage teams, card types & org-wide webhooks',
      'Permanently delete cards on boards they can access',
      'Cannot view, modify, or self-add to confidential restricted boards (e.g., HR) unless explicitly granted access as a team or named member',
      'Configure columns, custom fields, and intake tokens on boards they can access',
    ],
  },
  {
    role: 'member',
    title: 'Member',
    badgeClass:
      'bg-slate-200 text-slate-700 dark:bg-slate-700 dark:text-slate-200',
    summary: 'Focused contributor across boards, sprints, and triage.',
    capabilities: [
      'Create, move, assign, archive, comment, and post board discussion notes (permanent deletion is restricted to Owners, Admins, and assigned Team Leaders)',
      'Triage player/customer feedback and claim team tasks',
      'Export Markdown release notes and customize notification channels',
    ],
  },
  {
    role: 'team_leader',
    title: 'Team / Department Leader & Co-Managers',
    badgeClass:
      'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300',
    summary:
      'Team Leaders and designated Co-Managers coordinate their department and boards.',
    capabilities: [
      'Manage roster membership and co-managers within their own department/team',
      'Autonomously manage confidential restricted boards owned by their team (columns, fields, board webhooks, & audit log)',
      'Permanently delete cards assigned to their team',
      'Receives calm in-app alerts when unassigned cards enter their team queue',
    ],
  },
];

export function WorkspaceGuideModal({
  open,
  auth,
  members,
  teams,
  untriagedFeedbackCount,
  teamTriageCount,
  onClose,
  onOpenWorkspaceSettings,
  onOpenTeamTriage,
  onOpenFeedbackTriage,
  onOpenReleaseNotes,
}: WorkspaceGuideModalProps) {
  const memberById = new Map(members.map((m) => [m.user_id, m]));

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      labelledBy="workspace-guide-title"
      panelClassName="w-full max-w-3xl h-[min(84vh,760px)] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-xl overflow-hidden outline-none"
    >
      <div className="shrink-0 flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-6 py-4">
        <div className="flex items-center gap-2.5 min-w-0">
          <AshlarIcon className="h-5 w-5 text-slate-800 dark:text-slate-100 shrink-0" />
          <h2
            id="workspace-guide-title"
            className="text-base font-semibold text-slate-900 dark:text-slate-100 truncate"
          >
            Workspace Overview &amp; How to Use Ashlar
          </h2>
        </div>
        <ModalCloseButton onClick={onClose} />
      </div>

      <div className="flex-1 overflow-y-auto px-6 py-5 space-y-6">
        {/* Live Workspace Snapshot */}
        <section className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
                Live Snapshot — {auth.organization.name}
              </h3>
              <p className="text-xs text-slate-600 dark:text-slate-300 mt-0.5">
                Signed in as <strong>{auth.user.display_name}</strong> (
                <span className="capitalize">{auth.role}</span>)
              </p>
            </div>
            <button
              type="button"
              onClick={() => {
                onClose();
                onOpenWorkspaceSettings('members');
              }}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27] px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200"
            >
              <Building2 className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
              Manage Org &amp; Teams
            </button>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            {/* Members & Roles list */}
            <div className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-2">
              <div className="flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-800 dark:text-slate-100">
                  <User className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                  People &amp; Roles ({members.length})
                </span>
              </div>
              <div className="space-y-1.5 max-h-60 overflow-y-auto pr-1">
                {members.map((m) => (
                  <div
                    key={m.user_id}
                    className="flex items-center justify-between gap-2 text-xs"
                  >
                    <span className="truncate text-slate-800 dark:text-slate-200">
                      {m.display_name}
                    </span>
                    <span className="shrink-0 rounded-full bg-slate-200/80 dark:bg-[#2A323D] px-2 py-0.5 text-[10px] font-semibold capitalize text-slate-700 dark:text-slate-300">
                      {m.role}
                    </span>
                  </div>
                ))}
              </div>
            </div>

            {/* Teams & Leaders list */}
            <div className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-2">
              <div className="flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-800 dark:text-slate-100">
                  <Users className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                  Teams &amp; Leaders ({teams.length})
                </span>
              </div>
              {teams.length === 0 ? (
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  No teams yet. Create teams in Workspace &amp; Teams to route
                  unassigned tasks.
                </p>
              ) : (
                <div className="space-y-2 max-h-60 overflow-y-auto pr-1">
                  {teams.map((t) => {
                    const leader = t.leader_user_id
                      ? memberById.get(t.leader_user_id)
                      : undefined;
                    return (
                      <div
                        key={t.id}
                        className="rounded-lg border border-slate-200/80 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] px-2.5 py-2"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <span className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                            {t.name}
                          </span>
                          <span className="text-[10px] text-slate-500 dark:text-slate-400">
                            {t.members.length}{' '}
                            {t.members.length === 1 ? 'member' : 'members'}
                          </span>
                        </div>
                        <div className="mt-1 flex flex-wrap items-center justify-between gap-1 text-[11px] text-slate-500 dark:text-slate-400">
                          <span className="inline-flex items-center gap-1">
                            <Crown className="h-3 w-3 text-[#C59B27] dark:text-[#D4AF37]" />
                            {leader ? leader.display_name : 'No leader set'}
                          </span>
                          {t.unassigned_triage_count > 0 && (
                            <span className="rounded-full bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 px-1.5 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                              {t.unassigned_triage_count} in triage
                            </span>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>
        </section>

        {/* 4-Step Workflow Walkthrough */}
        <section className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
          <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
            How to Use Ashlar — Core Workflow
          </h3>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-2">
              <div className="flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-900 dark:text-slate-100">
                  <Inbox className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                  1. Capture &amp; Collate Feedback
                </span>
                <button
                  type="button"
                  onClick={() => {
                    onClose();
                    onOpenFeedbackTriage();
                  }}
                  className="text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                >
                  Open ({untriagedFeedbackCount})
                </button>
              </div>
              <p className="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                Keep raw playtest or customer reports out of your Kanban columns
                inside the unified <strong>Inbox</strong>. Promote reports to
                cards or collate duplicates onto an existing card to surface
                demand (
                <code className="font-mono text-[11px]">×4 reports</code>).
              </p>
            </div>

            <div className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-2">
              <div className="flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-900 dark:text-slate-100">
                  <Users className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                  2. Route to Teams &amp; Assign
                </span>
                <button
                  type="button"
                  onClick={() => {
                    onClose();
                    onOpenTeamTriage();
                  }}
                  className="text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                >
                  Triage ({teamTriageCount})
                </button>
              </div>
              <p className="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                Assign a card to a Team without picking a person yet—it
                automatically enters that team&apos;s queue in the unified{' '}
                <strong>Inbox</strong> and notifies the Team Leader. Claim or
                assign a teammate in one click to auto-clear the alert.
              </p>
            </div>

            <div className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-2">
              <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-900 dark:text-slate-100">
                <TrendingDown className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                3. Track Sprints &amp; Burndown
              </span>
              <p className="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                Switch between <strong>Kanban</strong>, <strong>Table</strong>,
                and <strong>Calendar</strong> views, link blockers/dependencies,
                and track story points against active sprints with automatic
                burndown snapshots. Use <strong>Templates</strong> &amp;{' '}
                <strong>Recurring Tasks</strong> in Board Settings to automate
                routine work.
              </p>
            </div>

            <div className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-2">
              <div className="flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-900 dark:text-slate-100">
                  <FileText className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                  4. Discuss, Filter &amp; Ship
                </span>
                <button
                  type="button"
                  onClick={() => {
                    onClose();
                    onOpenReleaseNotes();
                  }}
                  className="text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                >
                  Release Notes
                </button>
              </div>
              <p className="text-xs text-slate-600 dark:text-slate-300 leading-relaxed">
                Click any card for a quick summary lightbox (or open{' '}
                <strong>Edit</strong> for subtasks, links, discussion &amp;
                files). Press{' '}
                <kbd className="rounded bg-slate-200 dark:bg-[#2A323D] px-1 font-mono text-[10px]">
                  ⌘K
                </kbd>{' '}
                /{' '}
                <kbd className="rounded bg-slate-200 dark:bg-[#2A323D] px-1 font-mono text-[10px]">
                  Ctrl+K
                </kbd>{' '}
                for Global Search &amp; My Work,{' '}
                <kbd className="rounded bg-slate-200 dark:bg-[#2A323D] px-1 font-mono text-[10px]">
                  /
                </kbd>{' '}
                to filter live,{' '}
                <kbd className="rounded bg-slate-200 dark:bg-[#2A323D] px-1 font-mono text-[10px]">
                  N
                </kbd>{' '}
                to create a card, and export Release Notes per build.
              </p>
            </div>
          </div>
        </section>

        {/* Roles & Permissions Reference */}
        <section className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
          <div className="flex items-center gap-1.5">
            <Shield className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
            <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
              Roles &amp; Permissions Reference
            </h3>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            {ROLE_CARDS.map((card) => (
              <div
                key={card.role}
                className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-2"
              >
                <div className="flex items-center gap-2">
                  <span
                    className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${card.badgeClass}`}
                  >
                    {card.title}
                  </span>
                </div>
                <p className="text-[11px] font-medium text-slate-700 dark:text-slate-200">
                  {card.summary}
                </p>
                <ul className="space-y-1 text-[11px] text-slate-500 dark:text-slate-400 list-disc pl-4">
                  {card.capabilities.map((cap) => (
                    <li key={cap}>{cap}</li>
                  ))}
                </ul>
              </div>
            ))}
          </div>
        </section>
      </div>

      <div className="flex items-center justify-between border-t border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#232A33] px-6 py-3">
        <span className="text-[11px] text-slate-500 dark:text-slate-400">
          Shortcuts:{' '}
          <kbd className="rounded bg-slate-200 dark:bg-[#1E242B] px-1.5 py-0.5 font-mono text-[10px]">
            ⌘K / Ctrl+K
          </kbd>{' '}
          Global Search ·{' '}
          <kbd className="rounded bg-slate-200 dark:bg-[#1E242B] px-1.5 py-0.5 font-mono text-[10px]">
            N
          </kbd>{' '}
          New Card ·{' '}
          <kbd className="rounded bg-slate-200 dark:bg-[#1E242B] px-1.5 py-0.5 font-mono text-[10px]">
            /
          </kbd>{' '}
          Search &amp; Filter
        </span>
        <button
          type="button"
          onClick={onClose}
          className="rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-4 py-1.5 text-xs font-semibold text-slate-950"
        >
          Got it
        </button>
      </div>
    </ModalShell>
  );
}
