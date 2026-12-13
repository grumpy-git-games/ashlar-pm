import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { User, Users } from 'lucide-react';
import type { Board, OrgMember, TeamWithMembers } from '../types';
import { memberMentionHandle } from '../utils/safeMarkdown';

interface MentionCandidate {
  id: string;
  targetId: string;
  kind: 'user' | 'team';
  handle: string;
  displayLabel: string;
  subtitle: string;
  searchText: string;
}

interface ActiveTrigger {
  start: number;
  end: number;
  query: string;
}

const MAX_VISIBLE_SUGGESTIONS = 8;

function findMentionTrigger(value: string, cursor: number): ActiveTrigger | null {
  const before = value.slice(0, cursor);
  const atIdx = before.lastIndexOf('@');
  if (atIdx === -1) return null;

  if (atIdx > 0 && !/[\s([{"']/.test(before[atIdx - 1])) {
    return null;
  }

  const query = before.slice(atIdx + 1);
  if (query.includes('\n') || query.length > 40) return null;
  const spaceCount = (query.match(/ /g) ?? []).length;
  if (spaceCount > 2) return null;

  return { start: atIdx, end: cursor, query };
}

/**
 * Extracts mentioned user IDs and team IDs from text (matching clean display handles,
 * email local-parts, and team names) merged with explicitly clicked mention IDs.
 */
export function resolveMentionsFromBody(
  body: string,
  members: OrgMember[],
  teams: TeamWithMembers[]
): { mentioned_user_ids: string[]; mentioned_team_ids: string[] } {
  if (!body.includes('@')) {
    return { mentioned_user_ids: [], mentioned_team_ids: [] };
  }
  const lower = body.toLowerCase();
  const hasHandle = (handle: string): boolean => {
    const clean = handle.trim().toLowerCase();
    if (!clean) return false;
    const needle = `@${clean}`;
    let idx = lower.indexOf(needle);
    while (idx !== -1) {
      const beforeOk = idx === 0 || !/[a-z0-9_]/i.test(lower[idx - 1]);
      const afterIdx = idx + needle.length;
      const afterOk =
        afterIdx >= lower.length || !/[a-z0-9_]/i.test(lower[afterIdx]);
      if (beforeOk && afterOk) return true;
      idx = lower.indexOf(needle, idx + 1);
    }
    return false;
  };

  const userIds: string[] = [];
  for (const m of members) {
    const clean = memberMentionHandle(m.display_name);
    const emailLocal = m.email.split('@')[0] ?? '';
    if (
      hasHandle(clean) ||
      hasHandle(m.display_name) ||
      hasHandle(emailLocal) ||
      hasHandle(m.email)
    ) {
      userIds.push(m.user_id);
    }
  }

  const teamIds: string[] = [];
  for (const t of teams) {
    if (hasHandle(t.name)) {
      teamIds.push(t.id);
    }
  }

  return { mentioned_user_ids: userIds, mentioned_team_ids: teamIds };
}

/**
 * Filters mention candidates to users/teams with access to a restricted board so
 * confidential boards never suggest unauthorized people in the picker.
 */
export function filterBoardMentionAudience(
  board: Board | null | undefined,
  members: OrgMember[],
  teams: TeamWithMembers[]
): { members: OrgMember[]; teams: TeamWithMembers[] } {
  if (!board || board.visibility !== 'restricted') {
    return { members, teams };
  }
  const allowedTeamIds = new Set(board.allowed_team_ids ?? []);
  const allowedUserIds = new Set(board.allowed_user_ids ?? []);

  const visibleTeams = teams.filter((t) => allowedTeamIds.has(t.id));
  const teamMemberIds = new Set<string>();
  for (const t of visibleTeams) {
    for (const m of t.members) {
      teamMemberIds.add(m.user_id);
    }
  }

  const visibleMembers = members.filter(
    (m) =>
      m.role === 'owner' ||
      allowedUserIds.has(m.user_id) ||
      teamMemberIds.has(m.user_id)
  );
  return { members: visibleMembers, teams: visibleTeams };
}

interface MentionTextareaProps {
  value: string;
  onChange: (next: string) => void;
  onSubmit?: () => void;
  board?: Board | null;
  members: OrgMember[];
  teams: TeamWithMembers[];
  rows?: number;
  disabled?: boolean;
  placeholder?: string;
  autoFocus?: boolean;
  className?: string;
  ariaLabel?: string;
}

export function MentionTextarea({
  value,
  onChange,
  onSubmit,
  board,
  members,
  teams,
  rows = 2,
  disabled = false,
  placeholder = 'Write a message… type @ to mention a teammate or team',
  autoFocus = false,
  className = '',
  ariaLabel,
}: MentionTextareaProps) {
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const optionRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const listboxId = useId();
  const [cursorPos, setCursorPos] = useState(0);
  const [dismissedAt, setDismissedAt] = useState<number | null>(null);
  const [activeIdx, setActiveIdx] = useState(0);
  const [openBelow, setOpenBelow] = useState(false);

  const audience = useMemo(
    () => filterBoardMentionAudience(board, members, teams),
    [board, members, teams]
  );

  const candidates = useMemo<MentionCandidate[]>(() => {
    const users: MentionCandidate[] = audience.members.map((m) => {
      const handle = memberMentionHandle(m.display_name);
      const local = m.email.split('@')[0] ?? '';
      return {
        id: `u:${m.user_id}`,
        targetId: m.user_id,
        kind: 'user',
        handle,
        displayLabel: m.display_name,
        subtitle: `${m.email} · ${m.role}`,
        searchText:
          `${handle} ${m.display_name} ${local} ${m.email}`.toLowerCase(),
      };
    });

    const teamList: MentionCandidate[] = audience.teams.map((t) => ({
      id: `t:${t.id}`,
      targetId: t.id,
      kind: 'team',
      handle: t.name,
      displayLabel: t.name,
      subtitle: `${t.team_type} · ${t.members.length} ${t.members.length === 1 ? 'member' : 'members'}`,
      searchText: `${t.name} ${t.team_type}`.toLowerCase(),
    }));

    return [...users, ...teamList];
  }, [audience]);

  const trigger = useMemo(
    () => findMentionTrigger(value, cursorPos),
    [value, cursorPos]
  );

  const { matches, overflowCount } = useMemo(() => {
    if (!trigger) return { matches: [] as MentionCandidate[], overflowCount: 0 };
    const q = trigger.query.trim().toLowerCase();
    const all = q
      ? candidates.filter((c) => c.searchText.includes(q))
      : candidates;
    return {
      matches: all.slice(0, MAX_VISIBLE_SUGGESTIONS),
      overflowCount: Math.max(0, all.length - MAX_VISIBLE_SUGGESTIONS),
    };
  }, [candidates, trigger]);

  const showDropdown =
    Boolean(trigger) && trigger!.start !== dismissedAt && matches.length > 0;

  useEffect(() => {
    setActiveIdx(0);
  }, [trigger?.query, trigger?.start]);

  // Flip mention picker downward when < 240px room exists above the textarea.
  useEffect(() => {
    if (!showDropdown) return;
    const rect = textareaRef.current?.getBoundingClientRect();
    if (rect) {
      setOpenBelow(rect.top < 240);
    }
  }, [showDropdown, trigger?.start, matches.length]);

  // Keep keyboard-selected mention candidate visible inside the scrollable list.
  useEffect(() => {
    if (!showDropdown) return;
    optionRefs.current[activeIdx]?.scrollIntoView({ block: 'nearest' });
  }, [showDropdown, activeIdx]);

  function applyMention(cand: MentionCandidate) {
    if (!trigger) return;
    const inserted = `@${cand.handle} `;
    const next =
      value.slice(0, trigger.start) + inserted + value.slice(trigger.end);
    const nextCursor = trigger.start + inserted.length;
    onChange(next);
    setCursorPos(nextCursor);
    setDismissedAt(null);
    requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (el) {
        el.focus();
        el.setSelectionRange(nextCursor, nextCursor);
      }
    });
  }

  function handleKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (showDropdown) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setActiveIdx((prev) => (prev + 1) % matches.length);
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        setActiveIdx((prev) => (prev - 1 + matches.length) % matches.length);
        return;
      }
      if (e.key === 'Enter' || e.key === 'Tab') {
        e.preventDefault();
        const chosen = matches[activeIdx] ?? matches[0];
        if (chosen) applyMention(chosen);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        if (trigger) setDismissedAt(trigger.start);
        return;
      }
    }

    // Consistent explicit submit on Ctrl+Enter / Cmd+Enter across all rows
    if (onSubmit && e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      if (!disabled && value.trim()) {
        onSubmit();
      }
    }
  }

  const activeDescendantId =
    showDropdown && matches[activeIdx]
      ? `${listboxId}-opt-${activeIdx}`
      : undefined;

  return (
    <div className="relative">
      {showDropdown && (
        <div
          className={`absolute left-0 z-30 w-full max-w-sm overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-xl ${
            openBelow ? 'top-full mt-1.5' : 'bottom-full mb-1.5'
          }`}
        >
          <div className="flex items-center justify-between border-b border-slate-100 dark:border-slate-700/80 px-3 py-1.5 text-[10px] font-semibold uppercase tracking-wider text-slate-400">
            <span>Mention teammate or team</span>
            {overflowCount > 0 && (
              <span className="normal-case font-medium text-[#8c6b12] dark:text-[#D4AF37]">
                +{overflowCount} more
              </span>
            )}
          </div>
          <ul
            id={listboxId}
            role="listbox"
            aria-label="Mention suggestions"
            className="max-h-48 overflow-y-auto py-1"
          >
            {matches.map((cand, idx) => {
              const selected = idx === activeIdx;
              return (
                <li key={cand.id} role="presentation">
                  <button
                    ref={(el) => {
                      optionRefs.current[idx] = el;
                    }}
                    id={`${listboxId}-opt-${idx}`}
                    type="button"
                    role="option"
                    aria-selected={selected}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      applyMention(cand);
                    }}
                    onMouseEnter={() => setActiveIdx(idx)}
                    className={`flex w-full items-center gap-2 px-3 py-1.5 text-left transition-colors ${
                      selected
                        ? 'bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-slate-950 dark:text-slate-100'
                        : 'text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-[#1E242B]'
                    }`}
                  >
                    <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-slate-100 dark:bg-[#1E242B] text-[#8c6b12] dark:text-[#D4AF37]">
                      {cand.kind === 'team' ? (
                        <Users className="h-3.5 w-3.5" />
                      ) : (
                        <User className="h-3.5 w-3.5" />
                      )}
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-xs font-semibold">
                        {cand.displayLabel}
                      </div>
                      <div className="truncate text-[10px] text-slate-500 dark:text-slate-400">
                        {cand.subtitle}
                      </div>
                    </div>
                    <span className="shrink-0 rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-mono text-slate-500 dark:text-slate-400">
                      @{cand.handle}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
          {overflowCount > 0 && (
            <div className="border-t border-slate-100 dark:border-slate-700/80 px-3 py-1 text-[10px] text-slate-400">
              Keep typing to narrow {overflowCount} additional{' '}
              {overflowCount === 1 ? 'match' : 'matches'}
            </div>
          )}
        </div>
      )}

      <textarea
        ref={textareaRef}
        role="combobox"
        aria-label={ariaLabel}
        aria-autocomplete="list"
        aria-expanded={showDropdown}
        aria-controls={showDropdown ? listboxId : undefined}
        aria-activedescendant={activeDescendantId}
        rows={rows}
        maxLength={4000}
        autoFocus={autoFocus}
        disabled={disabled}
        value={value}
        onChange={(e) => {
          onChange(e.target.value);
          setCursorPos(e.target.selectionStart ?? e.target.value.length);
          setDismissedAt(null);
        }}
        onClick={(e) =>
          setCursorPos(e.currentTarget.selectionStart ?? value.length)
        }
        onKeyUp={(e) =>
          setCursorPos(e.currentTarget.selectionStart ?? value.length)
        }
        onKeyDown={handleKeyDown}
        placeholder={placeholder}
        className={`w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-900 dark:text-slate-100 placeholder:text-slate-400 focus:border-[#C59B27] focus:outline-none disabled:opacity-60 ${className}`}
      />
    </div>
  );
}
