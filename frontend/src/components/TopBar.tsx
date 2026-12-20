import { useEffect, useMemo, useRef, useState } from 'react';
import {
  BookOpen,
  Building2,
  ChevronDown,
  ClipboardCheck,
  Inbox,
  Lock,
  LogOut,
  Monitor,
  Moon,
  Plus,
  Search,
  Shield,
  Sun,
} from 'lucide-react';
import type {
  AuthResponse,
  Board,
  BoardCategory,
  BoardVisibility,
  CreateCustomFieldInput,
  InitialColumnInput,
  OrganizationItemType,
  OrganizationMembership,
  TeamWithMembers,
} from '../types';
import type { ThemePreference } from '../hooks/useTheme';
import {
  BOARD_STARTER_PRESETS,
  getAccentAvatarClass,
  getUserInitials,
  type BoardStarterPreset,
} from '../utils/itemMeta';
import { AshlarIcon } from './AshlarIcon';
import type { InboxTab } from './InboxDrawer';
import { ModalCloseButton, ModalShell } from './ModalShell';
import type { WorkspaceTab } from './WorkspaceSettingsModal';

export interface CreateBoardInput {
  name: string;
  description?: string;
  gamification_enabled?: boolean;
  category_id?: string | null;
  visibility?: BoardVisibility;
  allowed_team_ids?: string[];
  allowed_user_ids?: string[];
  allowed_item_types?: string[];
  default_item_type?: string | null;
  initial_columns?: InitialColumnInput[];
  initial_custom_fields?: CreateCustomFieldInput[];
}

interface TopBarProps {
  auth: AuthResponse;
  orgs: OrganizationMembership[];
  boards: Board[];
  categories: BoardCategory[];
  teams: TeamWithMembers[];
  orgItemTypes: OrganizationItemType[];
  activeBoard: Board | null;
  myWorkOpen: boolean;
  myWorkOpenCount: number;
  myWorkOverdueCount: number;
  inboxOpen: boolean;
  untriagedCount: number;
  teamTriageCount: number;
  unreadNotifications: number;
  onSelectBoard: (boardId: string) => void;
  onToggleMyWork: () => void;
  onOpenSearch: () => void;
  onCreateBoard: (payload: CreateBoardInput) => Promise<void>;
  onSwitchOrg: (orgId: string) => Promise<void>;
  onOpenNewItem: () => void;
  onOpenInbox: (tab?: InboxTab) => void;
  onOpenGuide: () => void;
  onOpenWorkspaceSettings: (tab?: WorkspaceTab) => void;
  onOpenAccountSecurity: () => void;
  theme: ThemePreference;
  onChangeTheme: (pref: ThemePreference) => void;
  onLogout: () => Promise<void>;
  createBoardOpenSignal?: number;
}

export function TopBar({
  auth,
  orgs,
  boards,
  categories,
  teams,
  orgItemTypes,
  activeBoard,
  myWorkOpen,
  myWorkOpenCount,
  myWorkOverdueCount,
  inboxOpen,
  untriagedCount,
  teamTriageCount,
  unreadNotifications,
  onSelectBoard,
  onToggleMyWork,
  onOpenSearch,
  onCreateBoard,
  onSwitchOrg,
  onOpenNewItem,
  onOpenInbox,
  onOpenGuide,
  onOpenWorkspaceSettings,
  onOpenAccountSecurity,
  theme,
  onChangeTheme,
  onLogout,
  createBoardOpenSignal,
}: TopBarProps) {
  const isOrgAdmin = auth.role === 'owner' || auth.role === 'admin';
  const [userMenuOpen, setUserMenuOpen] = useState(false);
  const userMenuRef = useRef<HTMLDivElement>(null);
  const [selectedCategoryFilter, setSelectedCategoryFilter] = useState<string>('');

  // Create Board modal state
  const [boardModalOpen, setBoardModalOpen] = useState(false);
  const [selectedPresetId, setSelectedPresetId] = useState<string>('gamedev');
  const [newBoardName, setNewBoardName] = useState('');
  const [newBoardDesc, setNewBoardDesc] = useState('');
  const [newBoardCategoryId, setNewBoardCategoryId] = useState('');
  const [newBoardVisibility, setNewBoardVisibility] =
    useState<BoardVisibility>('org');
  const [newBoardTeamIds, setNewBoardTeamIds] = useState<string[]>([]);
  const [creatingBoard, setCreatingBoard] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);

  // Reset category filter when switching organizations
  useEffect(() => {
    setSelectedCategoryFilter('');
  }, [auth.organization.id]);

  // Reset category filter ONLY when activeBoard actually changes (e.g., via notification/deep link/creation)
  // and does not match the currently selected category — never while a category switch is in flight.
  const prevActiveBoardIdRef = useRef<string | null>(activeBoard?.id ?? null);
  useEffect(() => {
    const nextId = activeBoard?.id ?? null;
    if (nextId === prevActiveBoardIdRef.current) return;
    prevActiveBoardIdRef.current = nextId;
    if (!selectedCategoryFilter || !activeBoard) return;
    const matches =
      selectedCategoryFilter === '__uncategorized__'
        ? !activeBoard.category_id
        : activeBoard.category_id === selectedCategoryFilter;
    if (!matches) {
      setSelectedCategoryFilter('');
    }
  }, [activeBoard, selectedCategoryFilter]);

  // Dismiss User Menu on outside click or Escape (no fixed backdrop trapped in backdrop-blur header)
  useEffect(() => {
    if (!userMenuOpen) return;
    const handleMouseDown = (e: MouseEvent) => {
      if (
        userMenuRef.current &&
        !userMenuRef.current.contains(e.target as Node)
      ) {
        setUserMenuOpen(false);
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setUserMenuOpen(false);
      }
    };
    document.addEventListener('mousedown', handleMouseDown);
    document.addEventListener('keydown', handleKeyDown);
    return () => {
      document.removeEventListener('mousedown', handleMouseDown);
      document.removeEventListener('keydown', handleKeyDown);
    };
  }, [userMenuOpen]);

  // Allow empty-workspace CTA in App.tsx to open the Create Board modal
  const lastSignalRef = useRef<number>(createBoardOpenSignal ?? 0);
  useEffect(() => {
    if (
      createBoardOpenSignal &&
      createBoardOpenSignal !== lastSignalRef.current
    ) {
      lastSignalRef.current = createBoardOpenSignal;
      openCreateBoardModal();
    }
  }, [createBoardOpenSignal]);

  const visibleBoards = useMemo(() => {
    if (!selectedCategoryFilter) return boards;
    if (selectedCategoryFilter === '__uncategorized__') {
      return boards.filter((b) => !b.category_id);
    }
    return boards.filter((b) => b.category_id === selectedCategoryFilter);
  }, [boards, selectedCategoryFilter]);

  const groupedBoards = useMemo(() => {
    const groups: { key: string; label: string; boards: Board[] }[] = [];
    const byCategory = new Map<string, Board[]>();
    const uncategorized: Board[] = [];
    const catIds = new Set(categories.map((c) => c.id));

    for (const board of visibleBoards) {
      if (board.category_id && catIds.has(board.category_id)) {
        const list = byCategory.get(board.category_id) ?? [];
        list.push(board);
        byCategory.set(board.category_id, list);
      } else {
        uncategorized.push(board);
      }
    }

    for (const cat of categories) {
      const list = byCategory.get(cat.id);
      if (list && list.length > 0) {
        groups.push({ key: cat.id, label: cat.name, boards: list });
      }
    }
    if (uncategorized.length > 0) {
      groups.push({
        key: '__uncategorized__',
        label: categories.length > 0 ? 'Uncategorized' : 'Boards',
        boards: uncategorized,
      });
    }
    return groups;
  }, [visibleBoards, categories]);

  const activePreset = useMemo(
    () =>
      BOARD_STARTER_PRESETS.find((p) => p.id === selectedPresetId) ??
      BOARD_STARTER_PRESETS[0],
    [selectedPresetId]
  );

  function openCreateBoardModal() {
    const preset = BOARD_STARTER_PRESETS[0];
    setSelectedPresetId(preset.id);
    setNewBoardName('');
    setNewBoardDesc(preset.suggestedDescription);
    setNewBoardCategoryId('');
    setNewBoardVisibility('org');
    setNewBoardTeamIds([]);
    setCreateError(null);
    setBoardModalOpen(true);
  }

  function applyPreset(preset: BoardStarterPreset) {
    setSelectedPresetId(preset.id);
    setNewBoardDesc(preset.suggestedDescription);
    if (!newBoardName.trim() && preset.suggestedName) {
      setNewBoardName(preset.suggestedName);
    }
    if (isOrgAdmin) {
      setNewBoardVisibility(preset.defaultVisibility);
    } else {
      setNewBoardVisibility('org');
    }
  }

  async function handleCreateBoard(e: React.FormEvent) {
    e.preventDefault();
    if (!newBoardName.trim()) return;
    setCreatingBoard(true);
    setCreateError(null);
    try {
      const orgTypeSlugs = new Set(orgItemTypes.map((t) => t.slug));
      const allowedTypes = (activePreset.preferredItemTypes ?? []).filter((s) =>
        orgTypeSlugs.has(s)
      );
      const defaultType =
        activePreset.defaultItemType &&
        orgTypeSlugs.has(activePreset.defaultItemType) &&
        (allowedTypes.length === 0 ||
          allowedTypes.includes(activePreset.defaultItemType))
          ? activePreset.defaultItemType
          : null;

      const visibility: BoardVisibility = isOrgAdmin
        ? newBoardVisibility
        : 'org';

      const payload: CreateBoardInput = {
        name: newBoardName.trim(),
        description: newBoardDesc.trim() || undefined,
        gamification_enabled: activePreset.gamificationEnabled,
        category_id: newBoardCategoryId || null,
        visibility,
        allowed_team_ids:
          visibility === 'restricted' ? newBoardTeamIds : undefined,
        allowed_user_ids:
          visibility === 'restricted' &&
          auth.role === 'admin' &&
          newBoardTeamIds.length === 0
            ? [auth.user.id]
            : undefined,
        allowed_item_types: allowedTypes.length > 0 ? allowedTypes : undefined,
        default_item_type: defaultType,
        initial_columns: activePreset.columns,
        initial_custom_fields:
          activePreset.customFields.length > 0
            ? activePreset.customFields
            : undefined,
      };

      await onCreateBoard(payload);
      if (
        selectedCategoryFilter &&
        ((selectedCategoryFilter === '__uncategorized__' &&
          Boolean(payload.category_id)) ||
          (selectedCategoryFilter !== '__uncategorized__' &&
            payload.category_id !== selectedCategoryFilter))
      ) {
        setSelectedCategoryFilter('');
      }
      setNewBoardName('');
      setBoardModalOpen(false);
    } catch (err) {
      setCreateError(
        err instanceof Error ? err.message : 'Failed to create board'
      );
    } finally {
      setCreatingBoard(false);
    }
  }

  const totalInboxCount =
    unreadNotifications +
    teamTriageCount +
    (activeBoard ? untriagedCount : 0);

  const inboxTooltip = useMemo(() => {
    const parts: string[] = [];
    if (unreadNotifications > 0) parts.push(`${unreadNotifications} unread`);
    if (teamTriageCount > 0) parts.push(`${teamTriageCount} team triage`);
    if (activeBoard && untriagedCount > 0)
      parts.push(`${untriagedCount} feedback`);
    return parts.length > 0
      ? `Triage & Notifications (${parts.join(', ')})`
      : 'Triage & Notifications';
  }, [unreadNotifications, teamTriageCount, activeBoard, untriagedCount]);

  function handleOpenDefaultInbox() {
    if (unreadNotifications > 0) {
      onOpenInbox('notifications');
    } else if (teamTriageCount > 0) {
      onOpenInbox('team_triage');
    } else if (activeBoard && untriagedCount > 0) {
      onOpenInbox('feedback');
    } else {
      onOpenInbox('notifications');
    }
  }

  return (
    <header className="sticky top-0 z-20 border-b border-slate-200 dark:border-slate-700/80 bg-white/95 dark:bg-[#2A323D]/95 backdrop-blur">
      <div className="mx-auto flex h-14 max-w-[1600px] items-center justify-between gap-2 px-4 sm:px-6">
        <div className="flex items-center gap-2 min-w-0">
          <div className="flex items-center gap-2 shrink-0">
            <AshlarIcon className="h-6 w-6 text-slate-800 dark:text-slate-100 shrink-0" />
            <span className="font-semibold tracking-tight text-slate-900 dark:text-slate-100">
              Ashlar
            </span>
            {orgs.length > 1 ? (
              <select
                aria-label="Switch organization"
                value={auth.organization.id}
                onChange={(e) => void onSwitchOrg(e.target.value)}
                className="hidden md:inline-block h-8 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] px-2.5 text-xs font-medium text-slate-700 dark:text-slate-200 focus:border-[#C59B27] focus:outline-none"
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
                className="hidden lg:inline-flex h-8 items-center rounded-lg px-1.5 text-xs text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200 truncate max-w-[150px] transition-colors"
                title="Workspace & Teams Settings"
              >
                / {auth.organization.name}
              </button>
            )}
          </div>

          <div className="hidden sm:block h-5 w-px bg-slate-200 dark:bg-slate-700 shrink-0" />

          <div className="flex items-center gap-1.5 min-w-0">
            {categories.length > 0 && (
              <select
                aria-label="Filter boards by category"
                value={selectedCategoryFilter}
                onChange={(e) => {
                  const nextCat = e.target.value;
                  setSelectedCategoryFilter(nextCat);
                  if (nextCat) {
                    const matching =
                      nextCat === '__uncategorized__'
                        ? boards.filter((b) => !b.category_id)
                        : boards.filter((b) => b.category_id === nextCat);
                    if (
                      matching.length > 0 &&
                      (!activeBoard ||
                        !matching.some((b) => b.id === activeBoard.id))
                    ) {
                      onSelectBoard(matching[0].id);
                    }
                  }
                }}
                className="hidden sm:inline-block h-8 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] px-2.5 text-xs font-medium text-slate-600 dark:text-slate-300 focus:border-[#C59B27] focus:outline-none max-w-[140px]"
              >
                <option value="">All Categories</option>
                {categories.map((cat) => (
                  <option key={cat.id} value={cat.id}>
                    {cat.name}
                  </option>
                ))}
                {boards.some((b) => !b.category_id) && (
                  <option value="__uncategorized__">Uncategorized</option>
                )}
              </select>
            )}

            <select
              aria-label="Select board"
              value={activeBoard?.id ?? ''}
              onChange={(e) => onSelectBoard(e.target.value)}
              className="h-8 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] px-2.5 text-xs font-medium text-slate-800 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none max-w-[180px] sm:max-w-[240px]"
            >
              {groupedBoards.length <= 1
                ? visibleBoards.map((board) => (
                    <option key={board.id} value={board.id}>
                      {board.visibility === 'restricted' ? '🔒 ' : ''}
                      {board.name}
                    </option>
                  ))
                : groupedBoards.map((group) => (
                    <optgroup key={group.key} label={group.label}>
                      {group.boards.map((board) => (
                        <option key={board.id} value={board.id}>
                          {board.visibility === 'restricted' ? '🔒 ' : ''}
                          {board.name}
                        </option>
                      ))}
                    </optgroup>
                  ))}
            </select>

            <button
              type="button"
              onClick={openCreateBoardModal}
              title="Create board from template"
              className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors shrink-0"
            >
              <Plus className="h-3.5 w-3.5 shrink-0" />
              <span className="hidden xl:inline">Board</span>
            </button>
          </div>
        </div>

        <div className="flex items-center gap-1.5 sm:gap-2 shrink-0">
          <button
            type="button"
            onClick={onOpenSearch}
            title="Global search (⌘K / Ctrl+K)"
            aria-label="Open global search"
            className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
          >
            <Search className="h-3.5 w-3.5 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
            <span className="hidden lg:inline">Search</span>
            <kbd className="hidden xl:inline-flex items-center rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-1 py-0.5 text-[10px] leading-none font-mono text-slate-500 dark:text-slate-400">
              ⌘K
            </kbd>
          </button>

          <button
            type="button"
            onClick={onToggleMyWork}
            aria-pressed={myWorkOpen}
            aria-label={
              myWorkOverdueCount > 0
                ? `My Work (${myWorkOverdueCount} overdue)`
                : myWorkOpenCount > 0
                  ? `My Work (${myWorkOpenCount} assigned open)`
                  : 'My Work'
            }
            title="Cross-board My Work dashboard"
            className={`inline-flex h-8 items-center gap-1.5 rounded-lg border px-2.5 text-xs font-medium transition-colors ${
              myWorkOpen
                ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37] font-semibold'
                : 'border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 text-slate-700 dark:text-slate-200'
            }`}
          >
            <ClipboardCheck className="h-3.5 w-3.5 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
            <span className="hidden md:inline">My Work</span>
            {myWorkOverdueCount > 0 ? (
              <span
                title={`${myWorkOverdueCount} overdue`}
                className="inline-flex h-4 min-w-[16px] items-center justify-center rounded-full bg-rose-600 px-1.5 text-[10px] leading-none font-bold text-white"
              >
                {myWorkOverdueCount}
              </span>
            ) : (
              myWorkOpenCount > 0 && (
                <span
                  title={`${myWorkOpenCount} assigned open`}
                  className="inline-flex h-4 min-w-[16px] items-center justify-center rounded-full bg-slate-200 dark:bg-slate-700 px-1.5 text-[10px] leading-none font-semibold text-slate-700 dark:text-slate-200"
                >
                  {myWorkOpenCount}
                </span>
              )
            )}
          </button>

          <button
            type="button"
            onClick={handleOpenDefaultInbox}
            aria-pressed={inboxOpen}
            aria-label={inboxTooltip}
            title={inboxTooltip}
            className={`inline-flex h-8 items-center gap-1.5 rounded-lg border px-2.5 text-xs font-medium transition-colors ${
              inboxOpen
                ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37] font-semibold'
                : 'border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 text-slate-700 dark:text-slate-200'
            }`}
          >
            <Inbox className="h-3.5 w-3.5 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
            <span className="hidden md:inline">Inbox</span>
            {totalInboxCount > 0 && (
              <span className="inline-flex h-4 min-w-[16px] items-center justify-center rounded-full bg-[#C59B27] dark:bg-[#D4AF37] px-1.5 text-[10px] leading-none font-bold text-slate-950">
                {totalInboxCount > 99 ? '99+' : totalInboxCount}
              </span>
            )}
          </button>

          <button
            type="button"
            onClick={onOpenGuide}
            title="Workspace Overview & Guide"
            aria-label="Workspace Overview & Guide"
            className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
          >
            <BookOpen className="h-3.5 w-3.5 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
            <span className="hidden xl:inline">Guide</span>
          </button>

          <div className="hidden sm:block h-5 w-px bg-slate-200 dark:bg-slate-700 shrink-0" />

          <button
            type="button"
            disabled={!activeBoard}
            onClick={onOpenNewItem}
            title={
              activeBoard
                ? 'Create a new card (N)'
                : 'Create or select a board first'
            }
            className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 text-xs font-semibold text-slate-950 transition-colors disabled:opacity-45 disabled:cursor-not-allowed"
          >
            <Plus className="h-3.5 w-3.5 shrink-0" />
            <span className="hidden sm:inline">New Card</span>
            <kbd className="hidden md:inline-flex items-center rounded bg-black/15 px-1.5 py-0.5 text-[10px] leading-none font-mono">
              N
            </kbd>
          </button>

          <div ref={userMenuRef} className="relative">
            <button
              type="button"
              onClick={() => setUserMenuOpen((prev) => !prev)}
              aria-expanded={userMenuOpen}
              aria-haspopup="menu"
              aria-label="User menu"
              className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-600 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-[#C59B27]/70 px-2.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
            >
              <span
                className={`flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[10px] font-bold ${
                  auth.user.color
                    ? getAccentAvatarClass(auth.user.color)
                    : 'bg-[#C59B27]/20 text-[#9a7615] dark:text-[#D4AF37]'
                }`}
              >
                {getUserInitials(auth.user.display_name)}
              </span>
              <span className="hidden md:inline max-w-[110px] truncate">
                {auth.user.display_name}
              </span>
              <ChevronDown className="h-3.5 w-3.5 shrink-0 text-slate-400" />
            </button>

            {userMenuOpen && (
              <div
                role="menu"
                className="absolute right-0 z-30 mt-2 w-60 rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] p-2 shadow-lg"
              >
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
                    role="menuitem"
                    onClick={() => {
                      setUserMenuOpen(false);
                      onOpenAccountSecurity();
                    }}
                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-[#1E242B] transition-colors mb-1"
                  >
                    <Shield className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                    <span>Account &amp; Security</span>
                  </button>

                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setUserMenuOpen(false);
                      onOpenWorkspaceSettings('members');
                    }}
                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-[#1E242B] transition-colors mb-1"
                  >
                    <Building2 className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
                    <span>Workspace, Teams &amp; Types</span>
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
                        role="menuitemradio"
                        aria-checked={theme === key}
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
                    role="menuitem"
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
            )}
          </div>
        </div>
      </div>

      {/* Create Board Modal with Starter Presets (portaled via ModalShell) */}
      <ModalShell
        open={boardModalOpen}
        onRequestClose={() => setBoardModalOpen(false)}
        labelledBy="create-board-modal-title"
        panelClassName="w-full max-w-xl h-[min(84vh,740px)] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-xl overflow-hidden outline-none"
      >
        <div className="shrink-0 flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-6 py-4">
          <h2
            id="create-board-modal-title"
            className="text-base font-semibold text-slate-900 dark:text-slate-100"
          >
            Create Board
          </h2>
          <ModalCloseButton onClick={() => setBoardModalOpen(false)} />
        </div>

        <div className="flex-1 overflow-y-auto px-6 py-4 space-y-4">

        {createError && (
          <div
            role="alert"
            className="rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
          >
            {createError}
          </div>
        )}

        <form onSubmit={handleCreateBoard} className="space-y-4">
              <div>
                <p className="text-xs font-medium text-slate-700 dark:text-slate-300 mb-2">
                  Starter Preset
                </p>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                  {BOARD_STARTER_PRESETS.map((preset) => {
                    const active = preset.id === selectedPresetId;
                    return (
                      <button
                        key={preset.id}
                        type="button"
                        onClick={() => applyPreset(preset)}
                        className={`rounded-lg border p-2.5 text-left transition-colors ${
                          active
                            ? 'border-[#C59B27] bg-[#C59B27]/10 dark:bg-[#D4AF37]/15'
                            : 'border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] hover:border-slate-300 dark:hover:border-slate-600'
                        }`}
                      >
                        <div className="flex items-center justify-between gap-1">
                          <span className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                            {preset.label}
                          </span>
                          {preset.defaultVisibility === 'restricted' && (
                            <Lock className="h-3 w-3 text-[#C59B27] dark:text-[#D4AF37]" />
                          )}
                        </div>
                        <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5 leading-snug">
                          {preset.description}
                        </p>
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="rounded-lg border border-slate-200/80 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2 text-[11px] text-slate-600 dark:text-slate-300 space-y-1">
                <div>
                  <span className="font-semibold text-slate-800 dark:text-slate-200">
                    Columns:
                  </span>{' '}
                  {activePreset.columns.map((c) => c.name).join(' → ')}
                </div>
                {activePreset.customFields.length > 0 && (
                  <div>
                    <span className="font-semibold text-slate-800 dark:text-slate-200">
                      Custom Fields:
                    </span>{' '}
                    {activePreset.customFields.map((f) => f.label).join(', ')}
                  </div>
                )}
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div>
                  <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                    Board Name
                  </label>
                  <input
                    type="text"
                    required
                    autoFocus
                    value={newBoardName}
                    onChange={(e) => setNewBoardName(e.target.value)}
                    placeholder={
                      activePreset.suggestedName || 'Q3 Engineering Roadmap'
                    }
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                  />
                </div>

                <div>
                  <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                    Board Category
                  </label>
                  <select
                    value={newBoardCategoryId}
                    onChange={(e) => setNewBoardCategoryId(e.target.value)}
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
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

              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Description (optional)
                </label>
                <input
                  type="text"
                  value={newBoardDesc}
                  onChange={(e) => setNewBoardDesc(e.target.value)}
                  placeholder="Short summary of what this board tracks"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                />
              </div>

              {isOrgAdmin && (
                <div className="space-y-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3">
                  <label className="block text-xs font-semibold text-slate-800 dark:text-slate-200">
                    Board Visibility
                  </label>
                  <div className="flex flex-wrap gap-3 text-xs">
                    <label className="inline-flex items-center gap-1.5 cursor-pointer">
                      <input
                        type="radio"
                        name="new-board-vis"
                        checked={newBoardVisibility === 'org'}
                        onChange={() => setNewBoardVisibility('org')}
                        className="accent-[#C59B27]"
                      />
                      <span>Organization-wide</span>
                    </label>
                    <label className="inline-flex items-center gap-1.5 cursor-pointer">
                      <input
                        type="radio"
                        name="new-board-vis"
                        checked={newBoardVisibility === 'restricted'}
                        onChange={() => setNewBoardVisibility('restricted')}
                        className="accent-[#C59B27]"
                      />
                      <span>Confidential / Restricted (HR-safe)</span>
                    </label>
                  </div>

                  {newBoardVisibility === 'restricted' && teams.length > 0 && (
                    <div className="pt-1.5 space-y-1.5">
                      <p className="text-[11px] text-slate-500 dark:text-slate-400">
                        Select teams granted access (non-member admins cannot see restricted boards):
                      </p>
                      <div className="flex flex-wrap gap-1.5">
                        {teams.map((t) => {
                          const checked = newBoardTeamIds.includes(t.id);
                          return (
                            <label
                              key={t.id}
                              className={`inline-flex items-center gap-1.5 rounded-md border px-2 py-1 text-[11px] cursor-pointer ${
                                checked
                                  ? 'border-[#C59B27] bg-[#C59B27]/15 text-[#8c6b12] dark:text-[#D4AF37] font-medium'
                                  : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] text-slate-700 dark:text-slate-200'
                              }`}
                            >
                              <input
                                type="checkbox"
                                checked={checked}
                                onChange={() =>
                                  setNewBoardTeamIds((prev) =>
                                    prev.includes(t.id)
                                      ? prev.filter((id) => id !== t.id)
                                      : [...prev, t.id]
                                  )
                                }
                                className="h-3 w-3 accent-[#C59B27]"
                              />
                              <span>{t.name}</span>
                            </label>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </div>
              )}

              <div className="flex justify-end gap-2 pt-1">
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
                  className="rounded-lg bg-[#C59B27] dark:bg-[#D4AF37] px-4 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                >
                  {creatingBoard ? 'Creating…' : 'Create Board'}
                </button>
              </div>
            </form>
        </div>
      </ModalShell>
    </header>
  );
}
