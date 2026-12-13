import { useCallback, useEffect, useMemo, useState } from 'react';
import { ArrowUpRight, UserCheck, Users } from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  Board,
  OrgMember,
  TeamTriageItem,
  TeamWithMembers,
} from '../types';
import { filterBoardMentionAudience } from './MentionTextarea';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { useToast } from './ToastProvider';

interface TeamTriageDrawerProps {
  open: boolean;
  currentUserId: string;
  teams: TeamWithMembers[];
  orgMembers: OrgMember[];
  boards?: Board[];
  onClose: () => void;
  onOpenItem?: (boardId: string, itemId: string) => Promise<void>;
  onAssigned: () => Promise<void>;
}

export function TeamTriageDrawer({
  open,
  currentUserId,
  teams,
  orgMembers,
  boards = [],
  onClose,
  onOpenItem,
  onAssigned,
}: TeamTriageDrawerProps) {
  const { pushToast } = useToast();
  const [selectedTeamId, setSelectedTeamId] = useState<string>('');
  const [items, setItems] = useState<TeamTriageItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [assigningItemId, setAssigningItemId] = useState<string | null>(null);
  const [openingItemId, setOpeningItemId] = useState<string | null>(null);
  const [memberPickByItem, setMemberPickByItem] = useState<
    Record<string, string>
  >({});
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    if (teams.length > 0 && !teams.some((t) => t.id === selectedTeamId)) {
      const withWork = teams.find((t) => t.unassigned_triage_count > 0);
      setSelectedTeamId((withWork ?? teams[0]).id);
    }
  }, [open, teams, selectedTeamId]);

  const loadTriage = useCallback(async (teamId: string) => {
    if (!teamId) {
      setItems([]);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const list = await api.listTeamTriage(teamId);
      setItems(list);
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to load team triage queue'
      );
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (open && selectedTeamId) {
      void loadTriage(selectedTeamId);
    }
  }, [open, selectedTeamId, loadTriage]);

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

  const memberNameById = useMemo(
    () => new Map(orgMembers.map((m) => [m.user_id, m.display_name])),
    [orgMembers]
  );

  async function handleAssign(
    item: TeamTriageItem,
    userId: string,
    isSelfClaim: boolean
  ) {
    if (!userId) return;
    setAssigningItemId(item.id);
    setError(null);
    try {
      await api.updateItem(item.id, { assignee_user_id: userId });
      await onAssigned();
      if (selectedTeamId) {
        await loadTriage(selectedTeamId);
      }
      const assigneeName = memberNameById.get(userId) ?? 'member';
      pushToast({
        title: isSelfClaim ? 'Card claimed' : `Assigned to ${assigneeName}`,
        description: item.title,
        tone: 'success',
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to assign item'
      );
    } finally {
      setAssigningItemId(null);
    }
  }

  async function handleViewCard(item: TeamTriageItem) {
    if (!onOpenItem) return;
    setOpeningItemId(item.id);
    try {
      onClose();
      await onOpenItem(item.board_id, item.id);
    } finally {
      setOpeningItemId(null);
    }
  }

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      variant="drawer"
      labelledBy="team-triage-title"
      panelClassName="flex h-full w-full max-w-lg flex-col border-l border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl outline-none"
    >
      <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-5 py-4">
        <div className="flex items-center gap-2">
          <Users className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
          <h2
            id="team-triage-title"
            className="text-sm font-semibold text-slate-900 dark:text-slate-100"
          >
            Team Triage Queue
          </h2>
        </div>
        <ModalCloseButton onClick={onClose} />
      </div>

      <div className="border-b border-slate-200 dark:border-slate-700 px-5 py-3 bg-[#F8F9FA] dark:bg-[#232A33]">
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
                  <span className="rounded-full bg-[#C59B27] dark:bg-[#D4AF37] px-1.5 py-0.5 text-[10px] font-bold text-slate-950">
                    {t.unassigned_triage_count}
                  </span>
                )}
              </button>
            ))}
          </div>
        )}
      </div>

      {error && (
        <div
          role="alert"
          className="mx-5 mt-3 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
        >
          {error}
        </div>
      )}

      <div className="flex-1 overflow-y-auto p-5 space-y-3">
        {loading ? (
          <p className="py-8 text-center text-xs text-slate-500 dark:text-slate-400">
            Loading unassigned team items…
          </p>
        ) : items.length === 0 ? (
          <div className="rounded-xl border border-dashed border-slate-300 dark:border-slate-700 py-10 px-4 text-center text-xs text-slate-500 dark:text-slate-400">
            {activeTeam
              ? `No unassigned tasks waiting in ${activeTeam.name}.`
              : 'Select a team to inspect unassigned tasks.'}
          </div>
        ) : (
          items.map((item) => {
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
            const selectedAssignee = memberPickByItem[item.id] ?? defaultPick;
            const busy = assigningItemId === item.id;

            return (
              <div
                key={item.id}
                className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 space-y-2.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-[10px] font-medium text-slate-500 dark:text-slate-400">
                    {item.board_name} · {item.column_name}
                  </span>
                  <div className="flex items-center gap-1.5">
                    <span className="rounded bg-slate-200/80 dark:bg-[#2A323D] px-1.5 py-0.5 text-[10px] font-semibold uppercase text-slate-700 dark:text-slate-300">
                      {item.item_type} · {item.priority}
                    </span>
                    {onOpenItem && (
                      <button
                        type="button"
                        disabled={openingItemId === item.id}
                        onClick={() => void handleViewCard(item)}
                        className="inline-flex items-center gap-0.5 rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27] px-2 py-0.5 text-[10px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
                      >
                        View Card
                        <ArrowUpRight className="h-2.5 w-2.5" />
                      </button>
                    )}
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

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleAssign(item, currentUserId, true)}
                    className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-2.5 py-1 text-[11px] font-semibold text-slate-950 disabled:opacity-50"
                  >
                    <UserCheck className="h-3.5 w-3.5" />
                    {busy ? 'Assigning…' : 'Claim'}
                  </button>

                  <div className="flex flex-1 items-center gap-1.5 min-w-[180px]">
                    <select
                      aria-label={`Assign ${item.title} to member`}
                      value={selectedAssignee}
                      disabled={busy}
                      onChange={(e) =>
                        setMemberPickByItem((prev) => ({
                          ...prev,
                          [item.id]: e.target.value,
                        }))
                      }
                      className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2 py-1 text-[11px] text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    >
                      {teamMembers.length > 0 && (
                        <optgroup label="Team Members">
                          {teamMembers.map((m) => (
                            <option key={m.user_id} value={m.user_id}>
                              {m.display_name} ({m.email})
                            </option>
                          ))}
                        </optgroup>
                      )}
                      {otherMembers.length > 0 && (
                        <optgroup label="Other Eligible Members">
                          {otherMembers.map((m) => (
                            <option key={m.user_id} value={m.user_id}>
                              {m.display_name} ({m.email})
                            </option>
                          ))}
                        </optgroup>
                      )}
                    </select>
                    <button
                      type="button"
                      disabled={busy || !selectedAssignee}
                      onClick={() =>
                        void handleAssign(item, selectedAssignee, false)
                      }
                      className="rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27] px-2.5 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-50"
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
    </ModalShell>
  );
}
