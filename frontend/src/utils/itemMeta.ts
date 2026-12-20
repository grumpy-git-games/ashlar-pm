import {
  Briefcase,
  Bug,
  Calendar,
  CheckSquare,
  ClipboardCheck,
  FileText,
  Flag,
  Megaphone,
  ShieldCheck,
  Sparkles,
  UserPlus,
  Wrench,
  type LucideIcon,
} from 'lucide-react';
import type {
  AccentColor,
  Board,
  BoardVisibility,
  CreateCustomFieldInput,
  InitialColumnInput,
  Item,
  ItemTypeIconName,
  OrganizationItemType,
  OrgRole,
  TeamWithMembers,
} from '../types';

export const ACCENT_COLORS: { value: AccentColor; label: string }[] = [
  { value: 'slate', label: 'Slate' },
  { value: 'sky', label: 'Sky' },
  { value: 'rose', label: 'Rose' },
  { value: 'emerald', label: 'Emerald' },
  { value: 'amber', label: 'Amber' },
  { value: 'brass', label: 'Brass' },
  { value: 'indigo', label: 'Indigo' },
  { value: 'violet', label: 'Violet' },
  { value: 'orange', label: 'Orange' },
];

export const ACCENT_BADGE_CLASSES: Record<AccentColor, string> = {
  slate:
    'bg-slate-100 text-slate-800 dark:bg-slate-800/80 dark:text-slate-200 border-slate-200 dark:border-slate-700',
  rose:
    'bg-rose-100 text-rose-800 dark:bg-rose-950/60 dark:text-rose-300 border-rose-200 dark:border-rose-800/70',
  sky:
    'bg-sky-100 text-sky-800 dark:bg-sky-950/60 dark:text-sky-300 border-sky-200 dark:border-sky-800/70',
  emerald:
    'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300 border-emerald-200 dark:border-emerald-800/70',
  amber:
    'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300 border-amber-200 dark:border-amber-800/70',
  indigo:
    'bg-indigo-100 text-indigo-800 dark:bg-indigo-950/60 dark:text-indigo-300 border-indigo-200 dark:border-indigo-800/70',
  violet:
    'bg-violet-100 text-violet-800 dark:bg-violet-950/60 dark:text-violet-300 border-violet-200 dark:border-violet-800/70',
  orange:
    'bg-orange-100 text-orange-800 dark:bg-orange-950/60 dark:text-orange-300 border-orange-200 dark:border-orange-800/70',
  brass:
    'bg-[#C59B27]/15 text-[#8c6b12] dark:bg-[#D4AF37]/20 dark:text-[#D4AF37] border-[#C59B27]/40 dark:border-[#D4AF37]/40',
};

export const ACCENT_DOT_CLASSES: Record<AccentColor, string> = {
  slate: 'bg-slate-500',
  rose: 'bg-rose-500',
  sky: 'bg-sky-500',
  emerald: 'bg-emerald-500',
  amber: 'bg-amber-500',
  indigo: 'bg-indigo-500',
  violet: 'bg-violet-500',
  orange: 'bg-orange-500',
  brass: 'bg-[#C59B27] dark:bg-[#D4AF37]',
};

export const ACCENT_BORDER_LEFT_CLASSES: Record<AccentColor, string> = {
  slate: 'border-l-slate-500 dark:border-l-slate-400',
  rose: 'border-l-rose-500 dark:border-l-rose-400',
  sky: 'border-l-sky-500 dark:border-l-sky-400',
  emerald: 'border-l-emerald-500 dark:border-l-emerald-400',
  amber: 'border-l-amber-500 dark:border-l-amber-400',
  indigo: 'border-l-indigo-500 dark:border-l-indigo-400',
  violet: 'border-l-violet-500 dark:border-l-violet-400',
  orange: 'border-l-orange-500 dark:border-l-orange-400',
  brass: 'border-l-[#C59B27] dark:border-l-[#D4AF37]',
};

export const ACCENT_AVATAR_CLASSES: Record<AccentColor, string> = {
  slate: 'bg-slate-600 text-white',
  rose: 'bg-rose-600 text-white',
  sky: 'bg-sky-600 text-white',
  emerald: 'bg-emerald-600 text-white',
  amber: 'bg-amber-500 text-slate-950',
  indigo: 'bg-indigo-600 text-white',
  violet: 'bg-violet-600 text-white',
  orange: 'bg-orange-600 text-white',
  brass: 'bg-[#C59B27] text-slate-950 dark:bg-[#D4AF37] dark:text-slate-950',
};

export const ITEM_TYPE_ICON_OPTIONS: {
  value: ItemTypeIconName;
  label: string;
  icon: LucideIcon;
}[] = [
  { value: 'check-square', label: 'Task', icon: CheckSquare },
  { value: 'bug', label: 'Bug', icon: Bug },
  { value: 'briefcase', label: 'Briefcase', icon: Briefcase },
  { value: 'user-plus', label: 'Candidate', icon: UserPlus },
  { value: 'clipboard-check', label: 'Checklist', icon: ClipboardCheck },
  { value: 'shield-check', label: 'Policy', icon: ShieldCheck },
  { value: 'file-text', label: 'Document', icon: FileText },
  { value: 'megaphone', label: 'Campaign', icon: Megaphone },
  { value: 'wrench', label: 'Ops', icon: Wrench },
  { value: 'flag', label: 'Milestone', icon: Flag },
  { value: 'calendar', label: 'Schedule', icon: Calendar },
  { value: 'sparkles', label: 'Idea', icon: Sparkles },
];

const ICON_BY_NAME: Record<string, LucideIcon> = Object.fromEntries(
  ITEM_TYPE_ICON_OPTIONS.map((opt) => [opt.value, opt.icon])
);

export function getAccentBadgeClass(color?: string | null): string {
  if (color && color in ACCENT_BADGE_CLASSES) {
    return ACCENT_BADGE_CLASSES[color as AccentColor];
  }
  return ACCENT_BADGE_CLASSES.slate;
}

export function getAccentDotClass(color?: string | null): string {
  if (color && color in ACCENT_DOT_CLASSES) {
    return ACCENT_DOT_CLASSES[color as AccentColor];
  }
  return ACCENT_DOT_CLASSES.slate;
}

export function getAccentBorderLeftClass(color?: string | null): string {
  if (color && color in ACCENT_BORDER_LEFT_CLASSES) {
    return ACCENT_BORDER_LEFT_CLASSES[color as AccentColor];
  }
  return '';
}

export function getAccentAvatarClass(color?: string | null): string {
  if (color && color in ACCENT_AVATAR_CLASSES) {
    return ACCENT_AVATAR_CLASSES[color as AccentColor];
  }
  return ACCENT_AVATAR_CLASSES.slate;
}

export function getUserInitials(name?: string | null): string {
  if (!name) return '?';
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return '?';
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return (parts[0][0] + parts[parts.length - 1][0]).toUpperCase();
}

export function getItemTypeIcon(iconName?: string | null): LucideIcon {
  if (iconName && iconName in ICON_BY_NAME) {
    return ICON_BY_NAME[iconName];
  }
  return CheckSquare;
}

export interface ResolvedItemTypeMeta {
  slug: string;
  label: string;
  color: AccentColor;
  icon: LucideIcon;
  badgeClass: string;
  show_bug_fields: boolean;
  show_story_points: boolean;
  show_deal_fields: boolean;
  show_due_date: boolean;
  contact_field_label: string | null;
}

export function resolveItemTypeMeta(
  slug: string,
  itemTypes?: OrganizationItemType[]
): ResolvedItemTypeMeta {
  const found = itemTypes?.find((t) => t.slug === slug);
  if (found) {
    return {
      slug: found.slug,
      label: found.label,
      color: found.color,
      icon: getItemTypeIcon(found.icon),
      badgeClass: getAccentBadgeClass(found.color),
      show_bug_fields: found.show_bug_fields,
      show_story_points: found.show_story_points,
      show_deal_fields: found.show_deal_fields,
      show_due_date: found.show_due_date,
      contact_field_label: found.contact_field_label,
    };
  }
  if (slug === 'bug') {
    return {
      slug: 'bug',
      label: 'Bug',
      color: 'rose',
      icon: Bug,
      badgeClass: ACCENT_BADGE_CLASSES.rose,
      show_bug_fields: true,
      show_story_points: true,
      show_deal_fields: false,
      show_due_date: true,
      contact_field_label: null,
    };
  }
  if (slug === 'deal') {
    return {
      slug: 'deal',
      label: 'Deal',
      color: 'brass',
      icon: Briefcase,
      badgeClass: ACCENT_BADGE_CLASSES.brass,
      show_bug_fields: false,
      show_story_points: false,
      show_deal_fields: true,
      show_due_date: true,
      contact_field_label: 'Partner Contact',
    };
  }
  return {
    slug,
    label: slug.charAt(0).toUpperCase() + slug.slice(1),
    color: 'sky',
    icon: CheckSquare,
    badgeClass: ACCENT_BADGE_CLASSES.sky,
    show_bug_fields: false,
    show_story_points: true,
    show_deal_fields: false,
    show_due_date: true,
    contact_field_label: null,
  };
}

export function canUserManageBoard(
  board: Board,
  teams: TeamWithMembers[],
  userId: string,
  userRole: OrgRole
): boolean {
  if (userRole === 'owner' || userRole === 'admin') {
    return true;
  }
  if (board.visibility !== 'restricted') {
    return false;
  }
  const allowedTeamSet = new Set(board.allowed_team_ids ?? []);
  return teams.some((t) => {
    if (!allowedTeamSet.has(t.id)) return false;
    if (t.leader_user_id === userId) return true;
    return t.members.some(
      (m) => m.user_id === userId && m.can_manage_roster
    );
  });
}

export function canUserDeleteItem(
  item: Pick<Item, 'assignee_team_id'>,
  teams: TeamWithMembers[],
  userId: string,
  userRole: OrgRole
): boolean {
  if (userRole === 'owner' || userRole === 'admin') {
    return true;
  }
  if (!item.assignee_team_id) {
    return false;
  }
  const assignedTeam = teams.find((t) => t.id === item.assignee_team_id);
  return assignedTeam?.leader_user_id === userId;
}

export interface BoardStarterPreset {
  id: string;
  label: string;
  description: string;
  suggestedName: string;
  suggestedDescription: string;
  defaultVisibility: BoardVisibility;
  gamificationEnabled: boolean;
  columns: InitialColumnInput[];
  customFields: CreateCustomFieldInput[];
  preferredItemTypes?: string[];
  defaultItemType?: string;
}

export const BOARD_STARTER_PRESETS: BoardStarterPreset[] = [
  {
    id: 'gamedev',
    label: 'Software / Game Dev',
    description: 'Backlog, In Progress, QA & Done with sprint & playtest triage.',
    suggestedName: 'Release Sprint Board',
    suggestedDescription: 'Feature implementation, playtest bug triage, and milestone tracking',
    defaultVisibility: 'org',
    gamificationEnabled: true,
    columns: [
      { name: 'Backlog', is_done_column: false },
      { name: 'In Progress', is_done_column: false },
      { name: 'QA / Review', is_done_column: false },
      { name: 'Done', is_done_column: true },
    ],
    customFields: [],
    preferredItemTypes: ['task', 'bug'],
    defaultItemType: 'task',
  },
  {
    id: 'hr_recruiting',
    label: 'HR Recruiting',
    description: 'Confidential hiring funnel with Role Level, Employment Type & Start Date.',
    suggestedName: 'HR — Recruiting Pipeline',
    suggestedDescription: 'Confidential candidate pipeline, interviews, and hiring decisions',
    defaultVisibility: 'restricted',
    gamificationEnabled: false,
    columns: [
      { name: 'Applied', is_done_column: false },
      { name: 'Screening', is_done_column: false },
      { name: 'Interview', is_done_column: false },
      { name: 'Offer', is_done_column: false },
      { name: 'Hired', is_done_column: true },
    ],
    customFields: [
      {
        field_key: 'role_level',
        label: 'Role Level',
        field_type: 'select',
        options: ['Junior', 'Mid', 'Senior', 'Staff', 'Lead'],
        show_on_card: true,
      },
      {
        field_key: 'employment_type',
        label: 'Employment Type',
        field_type: 'select',
        options: ['Full-time', 'Contract', 'Intern'],
        show_on_card: true,
      },
      {
        field_key: 'target_start_date',
        label: 'Target Start Date',
        field_type: 'date',
        show_on_card: false,
      },
    ],
    preferredItemTypes: ['candidate', 'task'],
    defaultItemType: 'candidate',
  },
  {
    id: 'hr_onboarding',
    label: 'HR Onboarding',
    description: 'New-hire checklists with linked IT, HR & buddy subtasks.',
    suggestedName: 'HR — New Hire Onboarding',
    suggestedDescription: 'Pre-boarding paperwork, equipment provisioning, and first-month milestones',
    defaultVisibility: 'restricted',
    gamificationEnabled: false,
    columns: [
      { name: 'Pre-boarding', is_done_column: false },
      { name: 'Week 1', is_done_column: false },
      { name: '30-Day Check-in', is_done_column: false },
      { name: 'Complete', is_done_column: true },
    ],
    customFields: [
      {
        field_key: 'start_date',
        label: 'Start Date',
        field_type: 'date',
        show_on_card: true,
      },
      {
        field_key: 'equipment_shipped',
        label: 'Equipment Shipped',
        field_type: 'checkbox',
        show_on_card: true,
      },
    ],
    preferredItemTypes: ['onboarding', 'policy', 'task'],
    defaultItemType: 'onboarding',
  },
  {
    id: 'bizdev',
    label: 'Business Dev',
    description: 'Leads, Pitched, Negotiation & Closed Won deal pipeline.',
    suggestedName: 'Partner & Deal Pipeline',
    suggestedDescription: 'Publisher pitches, grants, licensing, and strategic partnerships',
    defaultVisibility: 'restricted',
    gamificationEnabled: false,
    columns: [
      { name: 'Leads', is_done_column: false },
      { name: 'Pitched', is_done_column: false },
      { name: 'Negotiation', is_done_column: false },
      { name: 'Closed Won', is_done_column: true },
    ],
    customFields: [],
    preferredItemTypes: ['deal', 'task'],
    defaultItemType: 'deal',
  },
  {
    id: 'custom',
    label: 'Blank Custom',
    description: 'Start minimal with To Do, In Progress & Done and customize freely.',
    suggestedName: '',
    suggestedDescription: '',
    defaultVisibility: 'org',
    gamificationEnabled: false,
    columns: [
      { name: 'To Do', is_done_column: false },
      { name: 'In Progress', is_done_column: false },
      { name: 'Done', is_done_column: true },
    ],
    customFields: [],
  },
];
