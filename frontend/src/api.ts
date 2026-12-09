import type {
  AuthResponse,
  Board,
  BoardIntakeToken,
  BoardStateResponse,
  BurndownResponse,
  CreateIntakeTokenResponse,
  DemoResetResponse,
  FeedbackEntry,
  FeedbackStatus,
  Item,
  ItemType,
  Priority,
  Severity,
  Sprint,
  SprintStatus,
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

  listBoards(): Promise<Board[]> {
    return request<Board[]>('/api/v1/boards');
  },
  createBoard(payload: {
    name: string;
    description?: string;
    gamification_enabled?: boolean;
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
    }
  ): Promise<Board> {
    return request<Board>(`/api/v1/boards/${boardId}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    });
  },
  getBoardState(boardId: string): Promise<BoardStateResponse> {
    return request<BoardStateResponse>(`/api/v1/boards/${boardId}/state`);
  },

  createItem(
    boardId: string,
    payload: {
      column_id?: string;
      sprint_id?: string | null;
      item_type: ItemType;
      title: string;
      description?: string;
      priority: Priority;
      severity?: Severity | null;
      build_version?: string;
      story_points?: number | null;
      deal_value_cents?: number | null;
      deal_contact?: string | null;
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
      item_type?: ItemType;
      title?: string;
      description?: string | null;
      priority?: Priority;
      severity?: Severity | null;
      build_version?: string | null;
      story_points?: number | null;
      deal_value_cents?: number | null;
      deal_contact?: string | null;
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
};
