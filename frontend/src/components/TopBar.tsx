import { useState } from 'react';
import {
  BookOpen,
  Building2,
  ChevronDown,
  Inbox,
  LogOut,
  Monitor,
  Moon,
  Plus,
  Sun,
  Users,
} from 'lucide-react';
import type {
  AuthResponse,
  Board,
  NotificationRecord,
  OrganizationMembership,
} from '../types';
import type { ThemePreference } from '../hooks/useTheme';
import { NotificationsPopover } from './NotificationsPopover';

interface TopBarProps {
  auth: AuthResponse;
  orgs: OrganizationMembership[];
  boards: Board[];
  activeBoard: Board | null;
  untriagedCount: number;
  teamTriageCount: number;
  notifications: NotificationRecord[];
  unreadNotifications: number;
  onSelectBoard: (boardId: string) => void;
  onCreateBoard: (name: string) => Promise<void>;
  onSwitchOrg: (orgId: string) => Promise<void>;
  onOpenNewItem: () => void;
  onOpenTriage: () => void;
  onOpenTeamTriage: () => void;
  onOpenGuide: () => void;
  onOpenWorkspaceSettings: (
    tab?: 'members' | 'invites' | 'teams' | 'notifications'
  ) => void;
  onMarkNotificationRead: (id: string) => Promise<void>;
  onMarkAllNotificationsRead: () => Promise<void>;
  onNavigateNotification: (notification: NotificationRecord) => void;
  theme: ThemePreference;
  onChangeTheme: (pref: ThemePreference) => void;
  onLogout: () => Promise<void>;
}

export function TopBar({
  auth,
  orgs,
  boards,
  activeBoard,
  untriagedCount,
  teamTriageCount,
  notifications,
  unreadNotifications,
  onSelectBoard,
  onCreateBoard,
  onSwitchOrg,
  onOpenNewItem,
  onOpenTriage,
  onOpenTeamTriage,
  onOpenGuide,
  onOpenWorkspaceSettings,
  onMarkNotificationRead,
  onMarkAllNotificationsRead,
  onNavigateNotification,
  theme,
  onChangeTheme,
  onLogout,
}: TopBarProps) {
  const [userMenuOpen, setUserMenuOpen] = useState(false);
  const [boardModalOpen, setBoardModalOpen] = useState(false);
  const [newBoardName, setNewBoardName] = useState('');
  const [creatingBoard, setCreatingBoard] = useState(false);

  async function handleCreateBoard(e: React.FormEvent) {
    e.preventDefault();
    if (!newBoardName.trim()) return;
    setCreatingBoard(true);
    try {
      await onCreateBoard(newBoardName.trim());
      setNewBoardName('');
      setBoardModalOpen(false);
    } finally {
      setCreatingBoard(false);
    }
  }

  return (
    <header className="sticky top-0 z-20 border-b border-slate-200 dark:border-slate-700/80 bg-white/95 dark:bg-[#2A323D]/95 backdrop-blur">
      <div className="mx-auto flex h-14 max-w-[1600px] items-center justify-between gap-2 px-4 sm:px-6">
        <div className="flex items-center gap-3 min-w-0">
          <div className="flex items-center gap-2 shrink-0">
            <span className="h-2.5 w-2.5 rounded-sm bg-[#C59B27] dark:bg-[#D4AF37]" />
            <span className="font-semibold tracking-tight text-slate-900 dark:text-slate-100">
              Ashlar
            </span>
            {orgs.length > 1 ? (
              <select
                aria-label="Switch organization"
                value={auth.organization.id}
                onChange={(e) => void onSwitchOrg(e.target.value)}
                className="hidden md:inline-block rounded-md border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] px-2 py-0.5 text-xs font-medium text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
              >
                {orgs.map((o) => (
                  <option key={o.id} value={o.id}>
                    {o.name}
                  </option>
                ))}
              </select>
            ) : (
              <button
                type="button"
                onClick={() => onOpenWorkspaceSettings('members')}
                className="hidden sm:inline text-xs text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200 truncate max-w-[160px]"
                title="Workspace & Teams Settings"
              >
                / {auth.organization.name}
              </button>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            <select
              aria-label="Select board"
              value={activeBoard?.id ?? ''}
              onChange={(e) => onSelectBoard(e.target.value)}
              className="rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] px-2.5 py-1.5 text-xs sm:text-sm font-medium text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none max-w-[180px] sm:max-w-none"
            >
              {boards.map((board) => (
                <option key={board.id} value={board.id}>
                  {board.name}
                </option>
              ))}
            </select>
            <button
              type="button"
              onClick={() => setBoardModalOpen(true)}
              title="Create board"
              className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-600 px-2 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-[#1E242B] transition-colors"
            >
              <Plus className="h-3.5 w-3.5" />
              <span className="hidden xl:inline">Board</span>
            </button>
          </div>
        </div>

        <div className="flex items-center gap-1.5 sm:gap-2">
          <button
            type="button"
            onClick={onOpenTeamTriage}
            title="Team Triage Queue"
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
          >
            <Users className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
            <span className="hidden lg:inline">Team Triage</span>
            {teamTriageCount > 0 && (
              <span className="rounded-full bg-[#C59B27] dark:bg-[#D4AF37] px-1.5 py-0.5 text-[10px] font-bold text-slate-950">
                {teamTriageCount}
              </span>
            )}
          </button>

          {activeBoard && (
            <button
              type="button"
              onClick={onOpenTriage}
              title="Feedback Triage Queue"
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
            >
              <Inbox className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
              <span className="hidden lg:inline">Feedback</span>
              {untriagedCount > 0 && (
                <span className="rounded-full bg-[#C59B27] dark:bg-[#D4AF37] px-1.5 py-0.5 text-[10px] font-bold text-slate-950">
                  {untriagedCount}
                </span>
              )}
            </button>
          )}

          <button
            type="button"
            onClick={onOpenGuide}
            title="Workspace Overview & Guide"
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
          >
            <BookOpen className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
            <span className="hidden xl:inline">Guide</span>
          </button>

          <NotificationsPopover
            notifications={notifications}
            unreadCount={unreadNotifications}
            onMarkRead={onMarkNotificationRead}
            onMarkAllRead={onMarkAllNotificationsRead}
            onNavigateNotification={onNavigateNotification}
            onOpenPreferences={() => onOpenWorkspaceSettings('notifications')}
          />

          <button
            type="button"
            onClick={onOpenNewItem}
            className="inline-flex items-center gap-1.5 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-2.5 sm:px-3 py-1.5 text-xs font-semibold text-slate-950 transition-colors"
          >
            <Plus className="h-3.5 w-3.5" />
            <span className="hidden sm:inline">New Card</span>
            <kbd className="hidden md:inline-block rounded bg-black/15 px-1.5 py-0.5 text-[10px] font-mono">
              N
            </kbd>
          </button>

          <div className="relative">
            <button
              type="button"
              onClick={() => setUserMenuOpen((prev) => !prev)}
              className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-slate-600 px-2 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-[#1E242B] transition-colors"
            >
              <span className="flex h-5 w-5 items-center justify-center rounded-full bg-[#C59B27]/20 text-[11px] font-semibold text-[#9a7615] dark:text-[#D4AF37]">
                {auth.user.display_name.slice(0, 1).toUpperCase()}
              </span>
              <span className="hidden md:inline max-w-[110px] truncate">
                {auth.user.display_name}
              </span>
              <ChevronDown className="h-3.5 w-3.5 text-slate-400" />
            </button>

            {userMenuOpen && (
              <>
                <div
                  className="fixed inset-0 z-10"
                  onClick={() => setUserMenuOpen(false)}
                />
                <div className="absolute right-0 z-20 mt-2 w-60 rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] p-2 shadow-lg">
                  <div className="px-2.5 py-2 border-b border-slate-100 dark:border-slate-700/80 mb-2">
                    <p className="text-xs font-semibold text-slate-900 dark:text-slate-100 truncate">
                      {auth.user.display_name}
                    </p>
                    <p className="text-[11px] text-slate-500 dark:text-slate-400 truncate">
                      {auth.user.email}
                    </p>
                    <p className="text-[10px] uppercase tracking-wider text-[#8c6b12] dark:text-[#D4AF37] mt-1 font-semibold">
                      {auth.organization.name} · {auth.role}
                    </p>
                  </div>

                  <button
                    type="button"
                    onClick={() => {
                      setUserMenuOpen(false);
                      onOpenWorkspaceSettings('members');
                    }}
                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-[#1E242B] transition-colors mb-1"
                  >
                    <Building2 className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                    <span>Workspace &amp; Teams</span>
                  </button>

                  <p className="px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider text-slate-400">
                    Appearance
                  </p>
                  <div className="grid grid-cols-3 gap-1 px-1.5 mb-2">
                    {(
                      [
                        { key: 'system', label: 'OS', icon: Monitor },
                        { key: 'light', label: 'Light', icon: Sun },
                        { key: 'dark', label: 'Dark', icon: Moon },
                      ] as const
                    ).map(({ key, label, icon: Icon }) => (
                      <button
                        key={key}
                        type="button"
                        onClick={() => onChangeTheme(key)}
                        className={`flex flex-col items-center gap-1 rounded-lg py-1.5 text-[11px] font-medium transition-colors ${
                          theme === key
                            ? 'bg-[#C59B27]/15 text-[#9a7615] dark:text-[#D4AF37] ring-1 ring-[#C59B27]/40'
                            : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#1E242B]'
                        }`}
                      >
                        <Icon className="h-3.5 w-3.5" />
                        <span>{label}</span>
                      </button>
                    ))}
                  </div>

                  <button
                    type="button"
                    onClick={() => {
                      setUserMenuOpen(false);
                      void onLogout();
                    }}
                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-xs font-medium text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 transition-colors"
                  >
                    <LogOut className="h-3.5 w-3.5" />
                    <span>Sign out</span>
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
      </div>

      {boardModalOpen && (
        <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/50 p-4">
          <div className="w-full max-w-sm rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] p-5 shadow-xl">
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100 mb-3">
              Create Board
            </h2>
            <form onSubmit={handleCreateBoard} className="space-y-4">
              <input
                type="text"
                required
                autoFocus
                value={newBoardName}
                onChange={(e) => setNewBoardName(e.target.value)}
                placeholder="Release 0.2 — Playtest"
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              />
              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setBoardModalOpen(false)}
                  className="rounded-lg px-3 py-1.5 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#1E242B]"
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  disabled={creatingBoard}
                  className="rounded-lg bg-[#C59B27] dark:bg-[#D4AF37] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                >
                  {creatingBoard ? 'Creating…' : 'Create'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </header>
  );
}
