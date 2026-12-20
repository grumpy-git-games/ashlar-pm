import type {
  AccentColor,
  ActiveSessionSummary,
  AttachmentRecord,
  AuthResponse,
  Board,
  BoardCategory,
  BoardCustomField,
  BoardIntakeToken,
  BoardMessage,
  BoardMessageThread,
  BoardStateResponse,
  BoardVisibility,
  BurndownResponse,
  CardTemplate,
  ChangePasswordResponse,
  Column,
  CommunicationAuditResponse,
  CreateCardTemplateInput,
  CreateCustomFieldInput,
  CreateIntakeTokenResponse,
  CreateInviteResponse,
  CreateRecurringRuleInput,
  DemoResetResponse,
  FeedbackEntry,
  FeedbackStatus,
  ForgotPasswordResponse,
  InitialColumnInput,
  InstantiateCardTemplateResponse,
  IntegrationsStatus,
  Item,
  ItemComment,
  ItemDependenciesResponse,
  ItemType,
  ItemTypeIconName,
  ItemWatchersResponse,
  ListNotificationsResponse,
  MyWorkResponse,
  NotificationEventType,
  NotificationPreference,
  NotificationRecord,
  OrganizationInvite,
  OrganizationItemType,
  OrganizationMembership,
  OrgMember,
  OrgRole,
  OutboundChannel,
  OutboundChannelMutationResponse,
  OutboundDelivery,
  OutboundDeliveryStatus,
  OutboundEventType,
  OutboundProvider,
  PasswordResetLinkResponse,
  Priority,
  PromoteBoardMessageResponse,
  RecurringRule,
  ReleaseNotesResponse,
  ResetPasswordResponse,
  RevokeOtherSessionsResponse,
  SearchResponse,
  SearchScope,
  Severity,
  Sprint,
  SprintStatus,
  SubtasksResponse,
  TeamTriageItem,
  TeamWithMembers,
  UpdateCardTemplateInput,
  UpdateRecurringRuleInput,
  UserSummary,
} from './types';

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

export interface FeedbackMutationResponse {
  feedback: FeedbackEntry;
  item?: Item;
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    credentials: 'same-origin',
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers ?? {}),
    },
    ...init,
  });

  if (res.status === 204) {
    return undefined as T;
  }

  const text = await res.text();
  let data: unknown = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = null;
    }
  }

  if (!res.ok) {
    const message =
      data && typeof data === 'object' && 'error' in data && typeof data.error === 'string'
        ? data.error
        : `Request failed (${res.status})`;
    throw new ApiError(res.status, message);
  }

  return data as T;
}

async function uploadMultipart<T>(path: string, file: File): Promise<T> {
  const form = new FormData();
  form.append('file', file, file.name);
  const res = await fetch(path, {
    method: 'POST',
    credentials: 'same-origin',
    body: form,
  });

  const text = await res.text();
  let data: unknown = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = null;
    }
  }
  if (!res.ok) {
    const message =
      data && typeof data === 'object' && 'error' in data && typeof data.error === 'string'
        ? data.error
        : `Upload failed (${res.status})`;
    throw new ApiError(res.status, message);
  }

  return data as T;
}

export const api = {
  me(): Promise<AuthResponse> {
    return request<AuthResponse>('/api/v1/auth/me');
  },
  register(payload: {
    email: string;
    password: string;
    display_name: string;
    organization_name?: string;
  }): Promise<AuthResponse> {
    return request<AuthResponse>('/api/v1/auth/register', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  login(payload: { email: string; password: string }): Promise<AuthResponse> {
    return request<AuthResponse>('/api/v1/auth/login', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  logout(): Promise<void> {
    return request<void>('/api/v1/auth/logout', { method: 'POST' });
  },
  updateProfile(
    displayName: string,
    color?: AccentColor | null
  ): Promise<UserSummary> {
    const body: Record<string, unknown> = { display_name: displayName };
    if (color !== undefined) {
      body.color = color;
    }
    return request<UserSummary>('/api/v1/auth/profile', {
      method: 'PATCH',
      body: JSON.stringify(body),
    });
  },
  changePassword(payload: {
    current_password: string;
    new_password: string;
    revoke_other_sessions?: boolean;
  }): Promise<ChangePasswordResponse> {
    return request<ChangePasswordResponse>('/api/v1/auth/change-password', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  forgotPassword(email: string): Promise<ForgotPasswordResponse> {
    return request<ForgotPasswordResponse>('/api/v1/auth/forgot-password', {
      method: 'POST',
      body: JSON.stringify({ email }),
    });
  },
  resetPassword(payload: {
    token: string;
    new_password: string;
  }): Promise<ResetPasswordResponse> {
    return request<ResetPasswordResponse>('/api/v1/auth/reset-password', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  listSessions(): Promise<ActiveSessionSummary[]> {
    return request<ActiveSessionSummary[]>('/api/v1/auth/sessions');
  },
  revokeSession(sessionId: string): Promise<void> {
    return request<void>(`/api/v1/auth/sessions/${sessionId}`, {
      method: 'DELETE',
    });
  },
  revokeOtherSessions(): Promise<RevokeOtherSessionsResponse> {
    return request<RevokeOtherSessionsResponse>(
      '/api/v1/auth/sessions/revoke-others',
      { method: 'POST' }
    );
  },
  switchOrg(organizationId: string): Promise<AuthResponse> {
    return request<AuthResponse>('/api/v1/auth/switch-org', {
      method: 'POST',
      body: JSON.stringify({ organization_id: organizationId }),
    });
  },
  acceptInvite(payload: {
    token: string;
    password?: string;
    display_name?: string;
  }): Promise<AuthResponse> {
    return request<AuthResponse>('/api/v1/auth/accept-invite', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  listOrgs(): Promise<OrganizationMembership[]> {
    return request<OrganizationMembership[]>('/api/v1/orgs');
  },
  listOrgMembers(): Promise<OrgMember[]> {
    return request<OrgMember[]>('/api/v1/org/members');
  },
  updateOrgMemberRole(userId: string, role: OrgRole): Promise<OrgMember> {
    return request<OrgMember>(`/api/v1/org/members/${userId}`, {
      method: 'PATCH',
      body: JSON.stringify({ role }),
    });
  },
  createMemberPasswordResetLink(
    userId: string
  ): Promise<PasswordResetLinkResponse> {
    return request<PasswordResetLinkResponse>(
      `/api/v1/org/members/${userId}/password-reset-link`,
      { method: 'POST' }
    );
  },
  removeOrgMember(userId: string): Promise<void> {
    return request<void>(`/api/v1/org/members/${userId}`, {
      method: 'DELETE',
    });
  },
  listOrgInvites(): Promise<OrganizationInvite[]> {
    return request<OrganizationInvite[]>('/api/v1/org/invites');
  },
  createOrgInvite(payload: {
    email: string;
    role: 'admin' | 'member';
    expires_in_days?: number;
  }): Promise<CreateInviteResponse> {
    return request<CreateInviteResponse>('/api/v1/org/invites', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  revokeOrgInvite(inviteId: string): Promise<void> {
    return request<void>(`/api/v1/org/invites/${inviteId}`, {
      method: 'DELETE',
    });
  },

  // Board Categories
  listBoardCategories(): Promise<BoardCategory[]> {
    return request<BoardCategory[]>('/api/v1/board-categories');
  },
  createBoardCategory(payload: {
    name: string;
    color?: AccentColor;
    position?: number;
  }): Promise<BoardCategory> {
    return request<BoardCategory>('/api/v1/board-categories', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateBoardCategory(
    categoryId: string,
    payload: { name?: string; color?: AccentColor; position?: number }
  ): Promise<BoardCategory> {
    return request<BoardCategory>(`/api/v1/board-categories/${categoryId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  deleteBoardCategory(categoryId: string): Promise<void> {
    return request<void>(`/api/v1/board-categories/${categoryId}`, {
      method: 'DELETE',
    });
  },

  // Customizable Organization Item Types
  listItemTypes(): Promise<OrganizationItemType[]> {
    return request<OrganizationItemType[]>('/api/v1/item-types');
  },
  createItemType(payload: {
    slug: string;
    label: string;
    color?: AccentColor;
    icon?: ItemTypeIconName;
    show_bug_fields?: boolean;
    show_story_points?: boolean;
    show_deal_fields?: boolean;
    show_due_date?: boolean;
    contact_field_label?: string;
    position?: number;
  }): Promise<OrganizationItemType> {
    return request<OrganizationItemType>('/api/v1/item-types', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateItemType(
    typeId: string,
    payload: {
      label?: string;
      color?: AccentColor;
      icon?: ItemTypeIconName;
      show_bug_fields?: boolean;
      show_story_points?: boolean;
      show_deal_fields?: boolean;
      show_due_date?: boolean;
      contact_field_label?: string | null;
      position?: number;
    }
  ): Promise<OrganizationItemType> {
    return request<OrganizationItemType>(`/api/v1/item-types/${typeId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  deleteItemType(typeId: string): Promise<void> {
    return request<void>(`/api/v1/item-types/${typeId}`, {
      method: 'DELETE',
    });
  },

  // Teams & Department Hierarchy
  listTeams(): Promise<TeamWithMembers[]> {
    return request<TeamWithMembers[]>('/api/v1/teams');
  },
  createTeam(payload: {
    name: string;
    description?: string;
    team_type?: string;
    parent_team_id?: string | null;
    leader_user_id?: string | null;
    color?: AccentColor;
  }): Promise<TeamWithMembers> {
    return request<TeamWithMembers>('/api/v1/teams', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateTeam(
    teamId: string,
    payload: {
      name?: string;
      description?: string | null;
      team_type?: string;
      parent_team_id?: string | null;
      leader_user_id?: string | null;
      color?: AccentColor;
    }
  ): Promise<TeamWithMembers> {
    return request<TeamWithMembers>(`/api/v1/teams/${teamId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  deleteTeam(teamId: string): Promise<void> {
    return request<void>(`/api/v1/teams/${teamId}`, {
      method: 'DELETE',
    });
  },
  addTeamMember(
    teamId: string,
    userId: string,
    options?: { team_role?: string; can_manage_roster?: boolean }
  ): Promise<TeamWithMembers> {
    return request<TeamWithMembers>(`/api/v1/teams/${teamId}/members`, {
      method: 'POST',
      body: JSON.stringify({ user_id: userId, ...options }),
    });
  },
  updateTeamMember(
    teamId: string,
    userId: string,
    payload: { team_role?: string; can_manage_roster?: boolean }
  ): Promise<TeamWithMembers> {
    return request<TeamWithMembers>(
      `/api/v1/teams/${teamId}/members/${userId}`,
      {
        method: 'PATCH',
        body: JSON.stringify(payload),
      }
    );
  },
  removeTeamMember(teamId: string, userId: string): Promise<void> {
    return request<void>(`/api/v1/teams/${teamId}/members/${userId}`, {
      method: 'DELETE',
    });
  },
  listTeamTriage(teamId: string): Promise<TeamTriageItem[]> {
    return request<TeamTriageItem[]>(`/api/v1/teams/${teamId}/triage`);
  },

  listNotifications(unreadOnly = false): Promise<ListNotificationsResponse> {
    const query = unreadOnly ? '?unread_only=true' : '';
    return request<ListNotificationsResponse>(`/api/v1/notifications${query}`);
  },
  markNotificationRead(notificationId: string): Promise<NotificationRecord> {
    return request<NotificationRecord>(
      `/api/v1/notifications/${notificationId}/read`,
      { method: 'POST' }
    );
  },
  markAllNotificationsRead(): Promise<{ updated: number }> {
    return request<{ updated: number }>('/api/v1/notifications/read-all', {
      method: 'POST',
    });
  },
  getNotificationPreferences(): Promise<NotificationPreference[]> {
    return request<NotificationPreference[]>('/api/v1/notifications/preferences');
  },
  updateNotificationPreferences(payload: {
    event_type: NotificationEventType;
    in_app_enabled?: boolean;
    email_enabled?: boolean;
    chat_enabled?: boolean;
  }): Promise<NotificationPreference[]> {
    return request<NotificationPreference[]>('/api/v1/notifications/preferences', {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },

  listBoards(): Promise<Board[]> {
    return request<Board[]>('/api/v1/boards');
  },
  createBoard(payload: {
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
  }): Promise<Board> {
    return request<Board>('/api/v1/boards', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateBoard(
    boardId: string,
    payload: {
      name?: string;
      description?: string;
      gamification_enabled?: boolean;
      category_id?: string | null;
      visibility?: BoardVisibility;
      allowed_team_ids?: string[];
      allowed_user_ids?: string[];
      allowed_item_types?: string[];
      default_item_type?: string | null;
    }
  ): Promise<Board> {
    return request<Board>(`/api/v1/boards/${boardId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  getBoardState(
    boardId: string,
    includeArchived = false
  ): Promise<BoardStateResponse> {
    const query = includeArchived ? '?include_archived=true' : '';
    return request<BoardStateResponse>(`/api/v1/boards/${boardId}/state${query}`);
  },
  getReleaseNotes(
    boardId: string,
    params?: { build_version?: string; sprint_id?: string }
  ): Promise<ReleaseNotesResponse> {
    const sp = new URLSearchParams();
    if (params?.build_version) sp.set('build_version', params.build_version);
    if (params?.sprint_id) sp.set('sprint_id', params.sprint_id);
    const qs = sp.toString() ? `?${sp.toString()}` : '';
    return request<ReleaseNotesResponse>(
      `/api/v1/boards/${boardId}/release-notes${qs}`
    );
  },

  // Per-board Custom Fields
  listBoardCustomFields(boardId: string): Promise<BoardCustomField[]> {
    return request<BoardCustomField[]>(`/api/v1/boards/${boardId}/custom-fields`);
  },
  createBoardCustomField(
    boardId: string,
    payload: CreateCustomFieldInput
  ): Promise<BoardCustomField> {
    return request<BoardCustomField>(`/api/v1/boards/${boardId}/custom-fields`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateCustomField(
    fieldId: string,
    payload: {
      label?: string;
      options?: string[];
      required?: boolean;
      show_on_card?: boolean;
      position?: number;
    }
  ): Promise<BoardCustomField> {
    return request<BoardCustomField>(`/api/v1/custom-fields/${fieldId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  deleteCustomField(fieldId: string): Promise<void> {
    return request<void>(`/api/v1/custom-fields/${fieldId}`, {
      method: 'DELETE',
    });
  },

  createColumn(
    boardId: string,
    payload: { name: string; is_done_column?: boolean }
  ): Promise<Column> {
    return request<Column>(`/api/v1/boards/${boardId}/columns`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateColumn(
    columnId: string,
    payload: { name?: string; is_done_column?: boolean }
  ): Promise<Column> {
    return request<Column>(`/api/v1/columns/${columnId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  moveColumn(columnId: string, targetPosition: number): Promise<Column> {
    return request<Column>(`/api/v1/columns/${columnId}/move`, {
      method: 'POST',
      body: JSON.stringify({ target_position: targetPosition }),
    });
  },
  deleteColumn(columnId: string): Promise<void> {
    return request<void>(`/api/v1/columns/${columnId}`, {
      method: 'DELETE',
    });
  },

  createItem(
    boardId: string,
    payload: {
      column_id?: string;
      sprint_id?: string | null;
      parent_item_id?: string | null;
      assignee_user_id?: string | null;
      assignee_team_id?: string | null;
      item_type?: ItemType;
      title: string;
      description?: string;
      priority?: Priority;
      severity?: Severity | null;
      build_version?: string;
      story_points?: number | null;
      deal_value_cents?: number | null;
      deal_contact?: string | null;
      due_date?: string | null;
      color?: AccentColor | null;
      custom_fields?: Record<string, unknown>;
    }
  ): Promise<Item> {
    return request<Item>(`/api/v1/boards/${boardId}/items`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateItem(
    itemId: string,
    payload: {
      sprint_id?: string | null;
      parent_item_id?: string | null;
      assignee_user_id?: string | null;
      assignee_team_id?: string | null;
      item_type?: ItemType;
      title?: string;
      description?: string | null;
      priority?: Priority;
      severity?: Severity | null;
      build_version?: string | null;
      story_points?: number | null;
      deal_value_cents?: number | null;
      deal_contact?: string | null;
      due_date?: string | null;
      color?: AccentColor | null;
      custom_fields?: Record<string, unknown>;
    }
  ): Promise<Item> {
    return request<Item>(`/api/v1/items/${itemId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  moveItem(
    itemId: string,
    payload: { target_column_id: string; target_position: number }
  ): Promise<Item> {
    return request<Item>(`/api/v1/items/${itemId}/move`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  archiveItem(itemId: string): Promise<Item> {
    return request<Item>(`/api/v1/items/${itemId}/archive`, { method: 'POST' });
  },
  restoreItem(itemId: string): Promise<Item> {
    return request<Item>(`/api/v1/items/${itemId}/restore`, { method: 'POST' });
  },
  deleteItem(itemId: string): Promise<void> {
    return request<void>(`/api/v1/items/${itemId}`, { method: 'DELETE' });
  },
  listItemFeedback(itemId: string): Promise<FeedbackEntry[]> {
    return request<FeedbackEntry[]>(`/api/v1/items/${itemId}/feedback`);
  },
  listItemSubtasks(itemId: string): Promise<SubtasksResponse> {
    return request<SubtasksResponse>(`/api/v1/items/${itemId}/subtasks`);
  },
  listItemComments(itemId: string): Promise<ItemComment[]> {
    return request<ItemComment[]>(`/api/v1/items/${itemId}/comments`);
  },
  createItemComment(
    itemId: string,
    payload:
      | string
      | {
          body: string;
          mentioned_user_ids?: string[];
          mentioned_team_ids?: string[];
        }
  ): Promise<ItemComment> {
    const bodyObj = typeof payload === 'string' ? { body: payload } : payload;
    return request<ItemComment>(`/api/v1/items/${itemId}/comments`, {
      method: 'POST',
      body: JSON.stringify(bodyObj),
    });
  },
  updateComment(commentId: string, body: string): Promise<ItemComment> {
    return request<ItemComment>(`/api/v1/comments/${commentId}`, {
      method: 'PATCH',
      body: JSON.stringify({ body }),
    });
  },
  deleteComment(commentId: string, reason?: string): Promise<void> {
    return request<void>(`/api/v1/comments/${commentId}`, {
      method: 'DELETE',
      body: reason ? JSON.stringify({ reason }) : undefined,
    });
  },

  // Card Watchers
  listItemWatchers(itemId: string): Promise<ItemWatchersResponse> {
    return request<ItemWatchersResponse>(`/api/v1/items/${itemId}/watchers`);
  },
  watchItem(itemId: string): Promise<ItemWatchersResponse> {
    return request<ItemWatchersResponse>(`/api/v1/items/${itemId}/watch`, {
      method: 'POST',
    });
  },
  unwatchItem(itemId: string): Promise<void> {
    return request<void>(`/api/v1/items/${itemId}/watch`, {
      method: 'DELETE',
    });
  },

  // Communication Audit Log
  getBoardCommunicationAudit(
    boardId: string,
    params?: {
      entity_type?: 'item_comment' | 'board_message';
      entity_id?: string;
      actor_user_id?: string;
      after_seq?: number;
      before_seq?: number;
      limit?: number;
    }
  ): Promise<CommunicationAuditResponse> {
    const sp = new URLSearchParams();
    if (params?.entity_type) sp.set('entity_type', params.entity_type);
    if (params?.entity_id) sp.set('entity_id', params.entity_id);
    if (params?.actor_user_id) sp.set('actor_user_id', params.actor_user_id);
    if (params?.after_seq !== undefined) {
      sp.set('after_seq', String(params.after_seq));
    }
    if (params?.before_seq !== undefined) {
      sp.set('before_seq', String(params.before_seq));
    }
    if (params?.limit !== undefined) sp.set('limit', String(params.limit));
    const qs = sp.toString() ? `?${sp.toString()}` : '';
    return request<CommunicationAuditResponse>(
      `/api/v1/boards/${boardId}/communication-audit${qs}`
    );
  },

  // Board Discussion / Notes Feed
  listBoardMessages(boardId: string): Promise<BoardMessageThread[]> {
    return request<BoardMessageThread[]>(`/api/v1/boards/${boardId}/messages`);
  },
  createBoardMessage(
    boardId: string,
    payload: {
      parent_message_id?: string | null;
      title?: string | null;
      body: string;
      is_pinned?: boolean;
      mentioned_user_ids?: string[];
      mentioned_team_ids?: string[];
    }
  ): Promise<BoardMessage> {
    return request<BoardMessage>(`/api/v1/boards/${boardId}/messages`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateBoardMessage(
    messageId: string,
    payload: {
      title?: string | null;
      body?: string;
      is_pinned?: boolean;
    }
  ): Promise<BoardMessage> {
    return request<BoardMessage>(`/api/v1/board-messages/${messageId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  deleteBoardMessage(messageId: string, reason?: string): Promise<void> {
    return request<void>(`/api/v1/board-messages/${messageId}`, {
      method: 'DELETE',
      body: reason ? JSON.stringify({ reason }) : undefined,
    });
  },
  promoteBoardMessage(
    messageId: string,
    payload: {
      item_type?: ItemType;
      column_id?: string;
      title?: string;
      description?: string;
      priority?: Priority;
      assignee_user_id?: string;
      assignee_team_id?: string;
    } = {}
  ): Promise<PromoteBoardMessageResponse> {
    return request<PromoteBoardMessageResponse>(
      `/api/v1/board-messages/${messageId}/promote`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      }
    );
  },

  // Self-Hosted Attachments
  listItemAttachments(itemId: string): Promise<AttachmentRecord[]> {
    return request<AttachmentRecord[]>(`/api/v1/items/${itemId}/attachments`);
  },
  uploadItemAttachment(itemId: string, file: File): Promise<AttachmentRecord> {
    return uploadMultipart<AttachmentRecord>(
      `/api/v1/items/${itemId}/attachments`,
      file
    );
  },
  listBoardMessageAttachments(messageId: string): Promise<AttachmentRecord[]> {
    return request<AttachmentRecord[]>(
      `/api/v1/board-messages/${messageId}/attachments`
    );
  },
  uploadBoardMessageAttachment(
    messageId: string,
    file: File
  ): Promise<AttachmentRecord> {
    return uploadMultipart<AttachmentRecord>(
      `/api/v1/board-messages/${messageId}/attachments`,
      file
    );
  },
  deleteAttachment(attachmentId: string): Promise<void> {
    return request<void>(`/api/v1/attachments/${attachmentId}`, {
      method: 'DELETE',
    });
  },
  attachmentDownloadUrl(attachmentId: string, includeDeleted = false): string {
    return includeDeleted
      ? `/api/v1/attachments/${attachmentId}/download?include_deleted=true`
      : `/api/v1/attachments/${attachmentId}/download`;
  },

  // Outbound Integrations (Discord, Slack, Generic Webhooks, Optional SMTP)
  getIntegrationsStatus(): Promise<IntegrationsStatus> {
    return request<IntegrationsStatus>('/api/v1/integrations/status');
  },
  listOrgChannels(): Promise<OutboundChannel[]> {
    return request<OutboundChannel[]>('/api/v1/outbound-channels');
  },
  createOrgChannel(payload: {
    name: string;
    provider: OutboundProvider;
    target_url: string;
    event_types: OutboundEventType[];
    signing_secret?: string;
    is_enabled?: boolean;
  }): Promise<OutboundChannelMutationResponse> {
    return request<OutboundChannelMutationResponse>('/api/v1/outbound-channels', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  listBoardChannels(boardId: string): Promise<OutboundChannel[]> {
    return request<OutboundChannel[]>(
      `/api/v1/boards/${boardId}/outbound-channels`
    );
  },
  createBoardChannel(
    boardId: string,
    payload: {
      name: string;
      provider: OutboundProvider;
      target_url: string;
      event_types: OutboundEventType[];
      signing_secret?: string;
      is_enabled?: boolean;
    }
  ): Promise<OutboundChannelMutationResponse> {
    return request<OutboundChannelMutationResponse>(
      `/api/v1/boards/${boardId}/outbound-channels`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      }
    );
  },
  updateOutboundChannel(
    channelId: string,
    payload: {
      name?: string;
      target_url?: string;
      event_types?: OutboundEventType[];
      is_enabled?: boolean;
      signing_secret?: string;
      rotate_signing_secret?: boolean;
    }
  ): Promise<OutboundChannelMutationResponse> {
    return request<OutboundChannelMutationResponse>(
      `/api/v1/outbound-channels/${channelId}`,
      {
        method: 'PATCH',
        body: JSON.stringify(payload),
      }
    );
  },
  deleteOutboundChannel(channelId: string): Promise<void> {
    return request<void>(`/api/v1/outbound-channels/${channelId}`, {
      method: 'DELETE',
    });
  },
  testOutboundChannel(channelId: string): Promise<OutboundDelivery> {
    return request<OutboundDelivery>(
      `/api/v1/outbound-channels/${channelId}/test`,
      {
        method: 'POST',
      }
    );
  },
  listOrgDeliveries(params?: {
    channel_id?: string;
    status?: OutboundDeliveryStatus;
    limit?: number;
  }): Promise<OutboundDelivery[]> {
    const sp = new URLSearchParams();
    if (params?.channel_id) sp.set('channel_id', params.channel_id);
    if (params?.status) sp.set('status', params.status);
    if (params?.limit !== undefined) sp.set('limit', String(params.limit));
    const qs = sp.toString() ? `?${sp.toString()}` : '';
    return request<OutboundDelivery[]>(`/api/v1/outbound-deliveries${qs}`);
  },
  listBoardDeliveries(
    boardId: string,
    params?: {
      channel_id?: string;
      status?: OutboundDeliveryStatus;
      limit?: number;
    }
  ): Promise<OutboundDelivery[]> {
    const sp = new URLSearchParams();
    if (params?.channel_id) sp.set('channel_id', params.channel_id);
    if (params?.status) sp.set('status', params.status);
    if (params?.limit !== undefined) sp.set('limit', String(params.limit));
    const qs = sp.toString() ? `?${sp.toString()}` : '';
    return request<OutboundDelivery[]>(
      `/api/v1/boards/${boardId}/outbound-deliveries${qs}`
    );
  },
  retryOutboundDelivery(deliveryId: string): Promise<OutboundDelivery> {
    return request<OutboundDelivery>(
      `/api/v1/outbound-deliveries/${deliveryId}/retry`,
      {
        method: 'POST',
      }
    );
  },

  listFeedback(
    boardId: string,
    status: FeedbackStatus | 'all' = 'untriaged'
  ): Promise<FeedbackEntry[]> {
    const query = status === 'all' ? '' : `?status=${encodeURIComponent(status)}`;
    return request<FeedbackEntry[]>(`/api/v1/boards/${boardId}/feedback${query}`);
  },
  createFeedback(
    boardId: string,
    payload: {
      source?: string;
      reporter_label?: string;
      summary: string;
      details?: string;
    }
  ): Promise<FeedbackEntry> {
    return request<FeedbackEntry>(`/api/v1/boards/${boardId}/feedback`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  promoteFeedback(
    feedbackId: string,
    payload: {
      item_type?: ItemType;
      priority?: Priority;
      severity?: Severity;
      assignee_user_id?: string;
      assignee_team_id?: string;
    } = {}
  ): Promise<FeedbackMutationResponse> {
    return request<FeedbackMutationResponse>(
      `/api/v1/feedback/${feedbackId}/promote`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      }
    );
  },
  linkFeedback(
    feedbackId: string,
    itemId: string
  ): Promise<FeedbackMutationResponse> {
    return request<FeedbackMutationResponse>(
      `/api/v1/feedback/${feedbackId}/link`,
      {
        method: 'POST',
        body: JSON.stringify({ item_id: itemId }),
      }
    );
  },
  dismissFeedback(feedbackId: string): Promise<FeedbackMutationResponse> {
    return request<FeedbackMutationResponse>(
      `/api/v1/feedback/${feedbackId}/dismiss`,
      {
        method: 'POST',
      }
    );
  },

  listSprints(boardId: string): Promise<Sprint[]> {
    return request<Sprint[]>(`/api/v1/boards/${boardId}/sprints`);
  },
  createSprint(
    boardId: string,
    payload: {
      name: string;
      goal?: string;
      status?: SprintStatus;
      start_date: string;
      end_date: string;
    }
  ): Promise<Sprint> {
    return request<Sprint>(`/api/v1/boards/${boardId}/sprints`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateSprint(
    sprintId: string,
    payload: {
      name?: string;
      goal?: string | null;
      status?: SprintStatus;
      start_date?: string;
      end_date?: string;
    }
  ): Promise<Sprint> {
    return request<Sprint>(`/api/v1/sprints/${sprintId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  getSprintBurndown(sprintId: string): Promise<BurndownResponse> {
    return request<BurndownResponse>(`/api/v1/sprints/${sprintId}/burndown`);
  },

  listIntakeTokens(boardId: string): Promise<BoardIntakeToken[]> {
    return request<BoardIntakeToken[]>(`/api/v1/boards/${boardId}/intake-tokens`);
  },
  createIntakeToken(
    boardId: string,
    label: string
  ): Promise<CreateIntakeTokenResponse> {
    return request<CreateIntakeTokenResponse>(
      `/api/v1/boards/${boardId}/intake-tokens`,
      {
        method: 'POST',
        body: JSON.stringify({ label }),
      }
    );
  },
  revokeIntakeToken(tokenId: string): Promise<void> {
    return request<void>(`/api/v1/intake-tokens/${tokenId}`, {
      method: 'DELETE',
    });
  },

  resetDemoData(): Promise<DemoResetResponse> {
    return request<DemoResetResponse>('/api/v1/demo/reset', {
      method: 'POST',
    });
  },
  switchDemoUser(userId: string): Promise<AuthResponse> {
    return request<AuthResponse>('/api/v1/demo/switch-user', {
      method: 'POST',
      body: JSON.stringify({ user_id: userId }),
    });
  },

  boardExportUrl(
    boardId: string,
    format: 'csv' | 'json',
    includeArchived = false
  ): string {
    const params = new URLSearchParams({ format });
    if (includeArchived) {
      params.set('include_archived', 'true');
    }
    return `/api/v1/boards/${boardId}/export?${params.toString()}`;
  },
  boardCommunicationAuditExportUrl(
    boardId: string,
    format: 'csv' | 'json',
    filters?: { entity_type?: string; actor_user_id?: string }
  ): string {
    const params = new URLSearchParams({ format });
    if (filters?.entity_type) {
      params.set('entity_type', filters.entity_type);
    }
    if (filters?.actor_user_id) {
      params.set('actor_user_id', filters.actor_user_id);
    }
    return `/api/v1/boards/${boardId}/communication-audit/export?${params.toString()}`;
  },

  search(params: {
    q: string;
    scope?: SearchScope;
    board_id?: string;
    include_archived?: boolean;
    limit?: number;
  }): Promise<SearchResponse> {
    const sp = new URLSearchParams();
    sp.set('q', params.q);
    if (params.scope && params.scope !== 'all') {
      sp.set('scope', params.scope);
    }
    if (params.board_id) {
      sp.set('board_id', params.board_id);
    }
    if (params.include_archived) {
      sp.set('include_archived', 'true');
    }
    if (params.limit !== undefined) {
      sp.set('limit', String(params.limit));
    }
    return request<SearchResponse>(`/api/v1/search?${sp.toString()}`);
  },

  getMyWork(params?: {
    include_done?: boolean;
    due_days?: number;
  }): Promise<MyWorkResponse> {
    const sp = new URLSearchParams();
    if (params?.include_done) {
      sp.set('include_done', 'true');
    }
    if (params?.due_days !== undefined) {
      sp.set('due_days', String(params.due_days));
    }
    const qs = sp.toString() ? `?${sp.toString()}` : '';
    return request<MyWorkResponse>(`/api/v1/my-work${qs}`);
  },

  listItemDependencies(itemId: string): Promise<ItemDependenciesResponse> {
    return request<ItemDependenciesResponse>(
      `/api/v1/items/${itemId}/dependencies`
    );
  },
  addItemDependency(
    itemId: string,
    blockerItemId: string
  ): Promise<ItemDependenciesResponse> {
    return request<ItemDependenciesResponse>(
      `/api/v1/items/${itemId}/dependencies`,
      {
        method: 'POST',
        body: JSON.stringify({ blocker_item_id: blockerItemId }),
      }
    );
  },
  removeItemDependency(itemId: string, blockerItemId: string): Promise<void> {
    return request<void>(
      `/api/v1/items/${itemId}/dependencies/${blockerItemId}`,
      { method: 'DELETE' }
    );
  },

  listCardTemplates(boardId: string): Promise<CardTemplate[]> {
    return request<CardTemplate[]>(`/api/v1/boards/${boardId}/card-templates`);
  },
  createCardTemplate(
    boardId: string,
    payload: CreateCardTemplateInput
  ): Promise<CardTemplate> {
    return request<CardTemplate>(`/api/v1/boards/${boardId}/card-templates`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateCardTemplate(
    templateId: string,
    payload: UpdateCardTemplateInput
  ): Promise<CardTemplate> {
    return request<CardTemplate>(`/api/v1/card-templates/${templateId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  deleteCardTemplate(templateId: string): Promise<void> {
    return request<void>(`/api/v1/card-templates/${templateId}`, {
      method: 'DELETE',
    });
  },
  instantiateCardTemplate(
    templateId: string,
    payload: {
      column_id?: string;
      sprint_id?: string;
      due_date?: string;
      title_override?: string;
    } = {}
  ): Promise<InstantiateCardTemplateResponse> {
    return request<InstantiateCardTemplateResponse>(
      `/api/v1/card-templates/${templateId}/instantiate`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      }
    );
  },

  listRecurringRules(boardId: string): Promise<RecurringRule[]> {
    return request<RecurringRule[]>(
      `/api/v1/boards/${boardId}/recurring-rules`
    );
  },
  createRecurringRule(
    boardId: string,
    payload: CreateRecurringRuleInput
  ): Promise<RecurringRule> {
    return request<RecurringRule>(`/api/v1/boards/${boardId}/recurring-rules`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateRecurringRule(
    ruleId: string,
    payload: UpdateRecurringRuleInput
  ): Promise<RecurringRule> {
    return request<RecurringRule>(`/api/v1/recurring-rules/${ruleId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  deleteRecurringRule(ruleId: string): Promise<void> {
    return request<void>(`/api/v1/recurring-rules/${ruleId}`, {
      method: 'DELETE',
    });
  },
  runRecurringRuleNow(
    ruleId: string
  ): Promise<InstantiateCardTemplateResponse> {
    return request<InstantiateCardTemplateResponse>(
      `/api/v1/recurring-rules/${ruleId}/run-now`,
      { method: 'POST' }
    );
  },
};
