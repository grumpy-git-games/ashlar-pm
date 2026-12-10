export type ItemType = 'task' | 'bug' | 'deal';
export type Priority = 'low' | 'medium' | 'high' | 'critical';
export type Severity = 'cosmetic' | 'minor' | 'major' | 'blocker';
export type FeedbackStatus = 'untriaged' | 'linked' | 'dismissed';
export type SprintStatus = 'planned' | 'active' | 'completed';

export interface UserSummary {
  id: string;
  email: string;
  display_name: string;
  created_at: string;
}

export interface OrganizationSummary {
  id: string;
  name: string;
  slug: string;
  created_at: string;
}

export interface AuthResponse {
  user: UserSummary;
  organization: OrganizationSummary;
  role: string;
  demo_mode?: boolean;
  default_board_id?: string;
}

export interface Board {
  id: string;
  organization_id: string;
  name: string;
  description: string | null;
  gamification_enabled: boolean;
  created_at: string;
}

export interface Column {
  id: string;
  board_id: string;
  organization_id: string;
  name: string;
  position: number;
  is_done_column: boolean;
}

export interface Item {
  id: string;
  organization_id: string;
  board_id: string;
  column_id: string;
  sprint_id: string | null;
  item_type: ItemType;
  title: string;
  description: string | null;
  priority: Priority;
  severity: Severity | null;
  build_version: string | null;
  story_points: number | null;
  deal_value_cents: number | null;
  deal_contact: string | null;
  position: number;
  feedback_count: number;
  created_by: string | null;
  completed_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface BoardStateResponse {
  board: Board;
  columns: Column[];
  items: Item[];
  untriaged_feedback_count: number;
  total_feedback_count: number;
}

export interface FeedbackEntry {
  id: string;
  organization_id: string;
  board_id: string;
  linked_item_id: string | null;
  status: FeedbackStatus;
  source: string;
  reporter_label: string | null;
  summary: string;
  details: string | null;
  created_at: string;
}

export interface Sprint {
  id: string;
  organization_id: string;
  board_id: string;
  name: string;
  goal: string | null;
  status: SprintStatus;
  start_date: string;
  end_date: string;
  created_at: string;
}

export interface BurndownDay {
  date: string;
  ideal_remaining_points: number;
  actual_remaining_points: number | null;
  ideal_remaining_items: number;
  actual_remaining_items: number | null;
  total_points: number | null;
  total_items: number | null;
}

export interface BurndownResponse {
  sprint: Sprint;
  total_points: number;
  remaining_points: number;
  total_items: number;
  remaining_items: number;
  days: BurndownDay[];
}

export interface BoardIntakeToken {
  id: string;
  organization_id: string;
  board_id: string;
  label: string;
  is_active: boolean;
  created_at: string;
}

export interface CreateIntakeTokenResponse {
  token: BoardIntakeToken;
  plaintext_token: string;
}

export interface DemoResetResponse {
  status: string;
  organization_id: string;
  boards_seeded: number;
}
