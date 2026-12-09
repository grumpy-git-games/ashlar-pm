export type ItemType = 'task' | 'bug' | 'deal';
export type Priority = 'low' | 'medium' | 'high' | 'critical';
export type Severity = 'cosmetic' | 'minor' | 'major' | 'blocker';
export type FeedbackStatus = 'untriaged' | 'linked' | 'dismissed';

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
  item_type: ItemType;
  title: string;
  description: string | null;
  priority: Priority;
  severity: Severity | null;
  build_version: string | null;
  position: number;
  feedback_count: number;
  created_by: string | null;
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
