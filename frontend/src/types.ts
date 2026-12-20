export type ItemType = string;
export type Priority = 'low' | 'medium' | 'high' | 'critical';
export type Severity = 'cosmetic' | 'minor' | 'major' | 'blocker';
export type FeedbackStatus = 'untriaged' | 'linked' | 'dismissed';
export type SprintStatus = 'planned' | 'active' | 'completed';
export type OrgRole = 'owner' | 'admin' | 'member';
export type BoardVisibility = 'org' | 'restricted';
export type BoardViewMode = 'kanban' | 'table' | 'calendar';
export type CustomFieldType = 'text' | 'number' | 'date' | 'select' | 'checkbox';
export type AccentColor =
  | 'slate'
  | 'rose'
  | 'sky'
  | 'emerald'
  | 'amber'
  | 'indigo'
  | 'violet'
  | 'orange'
  | 'brass';
export type ItemTypeIconName =
  | 'check-square'
  | 'bug'
  | 'briefcase'
  | 'user-plus'
  | 'clipboard-check'
  | 'shield-check'
  | 'file-text'
  | 'megaphone'
  | 'wrench'
  | 'flag'
  | 'calendar'
  | 'sparkles';
export type NotificationEventType =
  | 'team.task_unassigned'
  | 'item.assigned'
  | 'team.leader_assigned'
  | 'item.comment_added'
  | 'item.mentioned'
  | 'board.message_posted';

export interface UserSummary {
  id: string;
  email: string;
  display_name: string;
  color: AccentColor | null;
  created_at: string;
}

export interface OrganizationSummary {
  id: string;
  name: string;
  slug: string;
  created_at: string;
}

export interface OrganizationMembership {
  id: string;
  name: string;
  slug: string;
  role: OrgRole;
  created_at: string;
}

export interface OrgMember {
  user_id: string;
  email: string;
  display_name: string;
  role: OrgRole;
  color: AccentColor | null;
}

export interface OrganizationInvite {
  id: string;
  organization_id: string;
  email: string;
  role: 'admin' | 'member';
  invited_by: string | null;
  expires_at: string;
  accepted_at: string | null;
  created_at: string;
}

export interface CreateInviteResponse {
  invite: OrganizationInvite;
  plaintext_token: string;
  invite_path: string;
}

export interface AuthResponse {
  user: UserSummary;
  organization: OrganizationSummary;
  role: OrgRole;
  demo_mode?: boolean;
  default_board_id?: string;
}

export interface BoardCategory {
  id: string;
  organization_id: string;
  name: string;
  color: AccentColor;
  position: number;
  created_at: string;
}

export interface OrganizationItemType {
  id: string;
  organization_id: string;
  slug: string;
  label: string;
  color: AccentColor;
  icon: ItemTypeIconName;
  show_bug_fields: boolean;
  show_story_points: boolean;
  show_deal_fields: boolean;
  show_due_date: boolean;
  contact_field_label: string | null;
  is_system: boolean;
  position: number;
  created_at: string;
}

export interface BoardCustomField {
  id: string;
  organization_id: string;
  board_id: string;
  field_key: string;
  label: string;
  field_type: CustomFieldType;
  options: string[];
  required: boolean;
  show_on_card: boolean;
  position: number;
  created_at: string;
}

export interface InitialColumnInput {
  name: string;
  is_done_column?: boolean;
}

export interface CreateCustomFieldInput {
  field_key: string;
  label: string;
  field_type: CustomFieldType;
  options?: string[];
  required?: boolean;
  show_on_card?: boolean;
  position?: number;
}

export interface Board {
  id: string;
  organization_id: string;
  name: string;
  description: string | null;
  gamification_enabled: boolean;
  category_id: string | null;
  visibility: BoardVisibility;
  default_item_type: string | null;
  allowed_team_ids: string[];
  allowed_user_ids: string[];
  allowed_item_types: string[];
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
  parent_item_id: string | null;
  assignee_user_id: string | null;
  assignee_team_id: string | null;
  item_type: ItemType;
  title: string;
  description: string | null;
  priority: Priority;
  severity: Severity | null;
  build_version: string | null;
  story_points: number | null;
  deal_value_cents: number | null;
  deal_contact: string | null;
  due_date: string | null;
  color: AccentColor | null;
  custom_fields: Record<string, unknown>;
  position: number;
  feedback_count: number;
  created_by: string | null;
  completed_at: string | null;
  archived_at: string | null;
  created_at: string;
  updated_at: string;
  subtask_total: number;
  subtask_done: number;
  open_blocker_count: number;
  blocking_count: number;
}

export interface SubtaskItem {
  id: string;
  organization_id: string;
  board_id: string;
  column_id: string;
  column_name: string;
  is_done_column: boolean;
  parent_item_id: string | null;
  assignee_user_id: string | null;
  assignee_display_name: string | null;
  assignee_team_id: string | null;
  assignee_team_name: string | null;
  item_type: ItemType;
  title: string;
  priority: Priority;
  due_date: string | null;
  position: number;
  completed_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface SubtasksResponse {
  parent_item_id: string;
  subtask_total: number;
  subtask_done: number;
  subtasks: SubtaskItem[];
}

export interface BoardStateResponse {
  board: Board;
  columns: Column[];
  items: Item[];
  custom_fields: BoardCustomField[];
  item_types: OrganizationItemType[];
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

export interface TeamMemberSummary {
  user_id: string;
  email: string;
  display_name: string;
  color: AccentColor | null;
  org_role: OrgRole;
  team_role: string;
  can_manage_roster: boolean;
}

export interface TeamWithMembers {
  id: string;
  organization_id: string;
  name: string;
  description: string | null;
  team_type: string;
  parent_team_id: string | null;
  leader_user_id: string | null;
  color: AccentColor;
  created_at: string;
  members: TeamMemberSummary[];
  unassigned_triage_count: number;
}

export interface TeamTriageItem extends Item {
  board_name: string;
  column_name: string;
}

export interface NotificationRecord {
  id: string;
  organization_id: string;
  user_id: string;
  event_type: NotificationEventType;
  item_id: string | null;
  team_id: string | null;
  title: string;
  body: string | null;
  payload: Record<string, unknown>;
  read_at: string | null;
  created_at: string;
}

export interface ListNotificationsResponse {
  notifications: NotificationRecord[];
  unread_count: number;
}

export interface NotificationPreference {
  organization_id: string;
  user_id: string;
  event_type: NotificationEventType;
  in_app_enabled: boolean;
  email_enabled: boolean;
  chat_enabled: boolean;
  updated_at: string;
}

export interface ItemComment {
  id: string;
  organization_id: string;
  item_id: string;
  author_id: string | null;
  author_display_name: string | null;
  author_email: string | null;
  body: string;
  edited_at: string | null;
  deleted_at: string | null;
  deleted_by: string | null;
  is_deleted: boolean;
  created_at: string;
}

export interface ItemWatcher {
  user_id: string;
  display_name: string;
  email: string;
  created_at: string;
}

export interface ItemWatchersResponse {
  item_id: string;
  is_watching: boolean;
  watchers: ItemWatcher[];
}

export interface AttachmentRecord {
  id: string;
  organization_id: string;
  board_id: string;
  item_id: string | null;
  board_message_id: string | null;
  uploaded_by: string | null;
  uploaded_by_display_name: string | null;
  original_filename: string;
  content_type: string;
  size_bytes: number;
  sha256: string;
  deleted_at: string | null;
  deleted_by: string | null;
  created_at: string;
}

export interface CommunicationRevision {
  seq: number;
  id: string;
  organization_id: string;
  board_id: string;
  entity_type: 'item_comment' | 'board_message';
  entity_id: string;
  item_id: string | null;
  action: 'created' | 'edited' | 'deleted';
  actor_user_id: string | null;
  actor_display_name: string | null;
  actor_email: string | null;
  previous_body: string | null;
  new_body: string | null;
  reason: string | null;
  created_at: string;
}

export interface CommunicationAuditResponse {
  board_id: string;
  revisions: CommunicationRevision[];
  deleted_attachments: AttachmentRecord[];
  next_after_seq: number;
}

export interface BoardMessage {
  id: string;
  organization_id: string;
  board_id: string;
  parent_message_id: string | null;
  author_id: string | null;
  author_display_name: string | null;
  author_email: string | null;
  title: string | null;
  body: string;
  is_pinned: boolean;
  promoted_item_id: string | null;
  edited_at: string | null;
  deleted_at: string | null;
  deleted_by: string | null;
  is_deleted: boolean;
  created_at: string;
}

export interface BoardMessageWithAttachments extends BoardMessage {
  attachments: AttachmentRecord[];
}

export interface BoardMessageThread extends BoardMessageWithAttachments {
  replies: BoardMessageWithAttachments[];
}

export interface PromoteBoardMessageResponse {
  message: BoardMessage;
  item: Item;
}

export interface ReleaseNotesTypeGroup {
  item_type: string;
  label: string;
  items: Item[];
}

export interface ReleaseNotesResponse {
  board_id: string;
  board_name: string;
  build_version: string | null;
  sprint_id: string | null;
  sprint_name: string | null;
  bugs: Item[];
  tasks: Item[];
  deals: Item[];
  by_type: ReleaseNotesTypeGroup[];
  markdown: string;
}

export type OutboundProvider = 'discord' | 'slack' | 'generic';
export type OutboundDeliveryStatus =
  | 'pending'
  | 'delivered'
  | 'failed'
  | 'dead_letter';
export type OutboundEventType =
  | 'org.invite_created'
  | 'team.task_unassigned'
  | 'item.assigned'
  | 'team.leader_assigned'
  | 'item.comment_added'
  | 'item.mentioned'
  | 'board.message_posted';

export interface IntegrationsStatus {
  smtp_configured: boolean;
  public_base_url: string;
  allow_insecure_webhooks: boolean;
}

export interface OutboundChannel {
  id: string;
  organization_id: string;
  board_id: string | null;
  name: string;
  provider: OutboundProvider;
  target_url_masked: string;
  has_signing_secret: boolean;
  event_types: OutboundEventType[];
  is_enabled: boolean;
  created_by: string | null;
  created_at: string;
  updated_at: string;
}

export interface OutboundChannelMutationResponse {
  channel: OutboundChannel;
  plaintext_signing_secret?: string;
}

export interface OutboundDelivery {
  id: string;
  organization_id: string;
  board_id: string | null;
  channel_id: string | null;
  delivery_kind: 'webhook' | 'smtp_email';
  event_type: string;
  recipient_summary: string;
  status: OutboundDeliveryStatus;
  attempt_count: number;
  max_attempts: number;
  next_attempt_at: string;
  last_http_status: number | null;
  last_error: string | null;
  delivered_at: string | null;
  created_at: string;
}

export interface ActiveSessionSummary {
  id: string;
  user_agent: string | null;
  ip_address: string | null;
  created_at: string;
  last_seen_at: string;
  expires_at: string;
  is_current: boolean;
}

export interface RevokeOtherSessionsResponse {
  revoked_count: number;
}

export interface ChangePasswordResponse {
  status: string;
  revoked_sessions: number;
}

export interface ForgotPasswordResponse {
  status: string;
  smtp_configured: boolean;
}

export interface ResetPasswordResponse {
  status: string;
}

export interface PasswordResetLinkResponse {
  reset_path: string;
  expires_at: string;
}

export type SearchScope = 'all' | 'items' | 'comments' | 'messages';

export interface SearchItemHit {
  id: string;
  board_id: string;
  board_name: string;
  board_visibility: BoardVisibility;
  column_id: string;
  column_name: string;
  is_done_column: boolean;
  item_type: ItemType;
  title: string;
  priority: Priority;
  due_date: string | null;
  assignee_display_name: string | null;
  archived_at: string | null;
  snippet: string;
  updated_at: string;
}

export interface SearchCommentHit {
  id: string;
  item_id: string;
  item_title: string;
  board_id: string;
  board_name: string;
  author_display_name: string | null;
  snippet: string;
  created_at: string;
}

export interface SearchMessageHit {
  id: string;
  parent_message_id: string | null;
  board_id: string;
  board_name: string;
  title: string | null;
  author_display_name: string | null;
  is_pinned: boolean;
  snippet: string;
  created_at: string;
}

export interface SearchResponse {
  query: string;
  items: SearchItemHit[];
  comments: SearchCommentHit[];
  messages: SearchMessageHit[];
  total_hits: number;
}

export interface MyWorkItem {
  id: string;
  board_id: string;
  board_name: string;
  board_visibility: BoardVisibility;
  column_id: string;
  column_name: string;
  is_done_column: boolean;
  sprint_id: string | null;
  sprint_name: string | null;
  item_type: ItemType;
  title: string;
  priority: Priority;
  due_date: string | null;
  assignee_team_id: string | null;
  assignee_team_name: string | null;
  subtask_total: number;
  subtask_done: number;
  updated_at: string;
}

export interface MyWorkSummary {
  assigned_open: number;
  overdue_count: number;
  due_soon_count: number;
  watching_open: number;
  team_triage_count: number;
}

export interface MyWorkResponse {
  assigned_to_me: MyWorkItem[];
  watching: MyWorkItem[];
  team_triage_count: number;
  summary: MyWorkSummary;
}

export interface DependencyItem {
  id: string;
  board_id: string;
  column_id: string;
  column_name: string;
  is_done_column: boolean;
  item_type: ItemType;
  title: string;
  priority: Priority;
  color: AccentColor | null;
  archived_at: string | null;
  created_at: string;
}

export interface ItemDependenciesResponse {
  item_id: string;
  blockers: DependencyItem[];
  blocking: DependencyItem[];
  open_blocker_count: number;
}

export interface PresetSubtask {
  title: string;
  item_type?: ItemType;
  priority?: Priority;
  assignee_user_id?: string | null;
  assignee_team_id?: string | null;
}

export interface CardTemplate {
  id: string;
  organization_id: string;
  board_id: string;
  name: string;
  item_type: ItemType;
  title_template: string;
  description: string | null;
  priority: Priority;
  default_column_id: string | null;
  assignee_user_id: string | null;
  assignee_team_id: string | null;
  color: AccentColor | null;
  story_points: number | null;
  custom_fields: Record<string, unknown>;
  preset_subtasks: PresetSubtask[];
  created_by: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateCardTemplateInput {
  name: string;
  item_type: ItemType;
  title_template: string;
  description?: string | null;
  priority?: Priority;
  default_column_id?: string | null;
  assignee_user_id?: string | null;
  assignee_team_id?: string | null;
  color?: AccentColor | null;
  story_points?: number | null;
  custom_fields?: Record<string, unknown>;
  preset_subtasks?: PresetSubtask[];
}

export interface UpdateCardTemplateInput {
  name?: string;
  item_type?: ItemType;
  title_template?: string;
  description?: string | null;
  priority?: Priority;
  default_column_id?: string | null;
  assignee_user_id?: string | null;
  assignee_team_id?: string | null;
  color?: AccentColor | null;
  story_points?: number | null;
  custom_fields?: Record<string, unknown>;
  preset_subtasks?: PresetSubtask[];
}

export interface InstantiateCardTemplateResponse {
  item: Item;
  subtasks_created: number;
}

export type RecurringCadence = 'daily' | 'weekly' | 'monthly';

export interface RecurringRule {
  id: string;
  organization_id: string;
  board_id: string;
  card_template_id: string;
  name: string;
  cadence: RecurringCadence;
  interval_count: number;
  next_run_date: string;
  is_enabled: boolean;
  last_run_at: string | null;
  last_created_item_id: string | null;
  created_by: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateRecurringRuleInput {
  card_template_id: string;
  name: string;
  cadence: RecurringCadence;
  interval_count?: number;
  next_run_date: string;
  is_enabled?: boolean;
}

export interface UpdateRecurringRuleInput {
  name?: string;
  cadence?: RecurringCadence;
  interval_count?: number;
  next_run_date?: string;
  is_enabled?: boolean;
}
