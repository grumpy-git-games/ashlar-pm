import { useCallback, useEffect, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  Check,
  Columns3,
  Copy,
  KeyRound,
  Lock,
  Plus,
  Settings,
  Trash2,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  Board,
  BoardIntakeToken,
  Column,
  OrgRole,
  TeamWithMembers,
} from '../types';

interface BoardSettingsModalProps {
  open: boolean;
  board: Board;
  columns: Column[];
  teams: TeamWithMembers[];
  userRole: OrgRole;
  togglingGamification: boolean;
  onToggleGamification: (enabled: boolean) => Promise<void>;
  onUpdateAllowedTeams: (teamIds: string[]) => Promise<void>;
  onColumnsChanged: () => Promise<void>;
  onClose: () => void;
}

export function BoardSettingsModal({
  open,
  board,
  columns,
  teams,
  userRole,
  togglingGamification,
  onToggleGamification,
  onUpdateAllowedTeams,
  onColumnsChanged,
  onClose,
}: BoardSettingsModalProps) {
  const isOrgAdmin = userRole === 'owner' || userRole === 'admin';

  // Intake tokens state
  const [tokens, setTokens] = useState<BoardIntakeToken[]>([]);
  const [loadingTokens, setLoadingTokens] = useState(false);
  const [label, setLabel] = useState('');
  const [creating, setCreating] = useState(false);
  const [revokingId, setRevokingId] = useState<string | null>(null);
  const [newPlaintextToken, setNewPlaintextToken] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  // Custom columns state
  const [newColumnName, setNewColumnName] = useState('');
  const [newColumnDone, setNewColumnDone] = useState(false);
  const [columnNameDrafts, setColumnNameDrafts] = useState<Record<string, string>>(
    {}
  );
  const [columnBusy, setColumnBusy] = useState(false);
  const [visibilityBusy, setVisibilityBusy] = useState(false);

  const [error, setError] = useState<string | null>(null);

  const loadTokens = useCallback(async () => {
    if (!isOrgAdmin) return;
    setLoadingTokens(true);
    setError(null);
    try {
      const list = await api.listIntakeTokens(board.id);
      setTokens(list);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to load intake tokens'
      );
    } finally {
      setLoadingTokens(false);
    }
  }, [board.id, isOrgAdmin]);

  useEffect(() => {
    if (!open) return;
    setNewPlaintextToken(null);
    setCopied(false);
    setError(null);
    const drafts: Record<string, string> = {};
    for (const c of columns) {
      drafts[c.id] = c.name;
    }
    setColumnNameDrafts(drafts);
    void loadTokens();
  }, [open, loadTokens, columns]);

  if (!open) return null;

  async function handleToggleAllowedTeam(teamId: string) {
    setVisibilityBusy(true);
    setError(null);
    try {
      const current = new Set(board.allowed_team_ids ?? []);
      if (current.has(teamId)) {
        current.delete(teamId);
      } else {
        current.add(teamId);
      }
      await onUpdateAllowedTeams(Array.from(current));
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to update board visibility'
      );
    } finally {
      setVisibilityBusy(false);
    }
  }

  async function handleMakeOrgWide() {
    setVisibilityBusy(true);
    setError(null);
    try {
      await onUpdateAllowedTeams([]);
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to update board visibility'
      );
    } finally {
      setVisibilityBusy(false);
    }
  }

  async function handleAddColumn(e: React.FormEvent) {
    e.preventDefault();
    if (!newColumnName.trim()) return;
    setColumnBusy(true);
    setError(null);
    try {
      await api.createColumn(board.id, {
        name: newColumnName.trim(),
        is_done_column: newColumnDone,
      });
      setNewColumnName('');
      setNewColumnDone(false);
      await onColumnsChanged();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to add column');
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleSaveColumnName(col: Column) {
    const draft = (columnNameDrafts[col.id] ?? col.name).trim();
    if (!draft || draft === col.name) return;
    setColumnBusy(true);
    setError(null);
    try {
      await api.updateColumn(col.id, { name: draft });
      await onColumnsChanged();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to rename column'
      );
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleToggleColumnDone(col: Column) {
    setColumnBusy(true);
    setError(null);
    try {
      await api.updateColumn(col.id, { is_done_column: !col.is_done_column });
      await onColumnsChanged();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update column'
      );
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleMoveColumn(col: Column, delta: number) {
    const target = Math.max(0, Math.min(columns.length - 1, col.position + delta));
    if (target === col.position) return;
    setColumnBusy(true);
    setError(null);
    try {
      await api.moveColumn(col.id, target);
      await onColumnsChanged();
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to move column');
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleDeleteColumn(colId: string) {
    setColumnBusy(true);
    setError(null);
    try {
      await api.deleteColumn(colId);
      await onColumnsChanged();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete column'
      );
    } finally {
      setColumnBusy(false);
    }
  }

  async function handleCreateToken(e: React.FormEvent) {
    e.preventDefault();
    if (!label.trim()) return;
    setCreating(true);
    setError(null);
    try {
      const created = await api.createIntakeToken(board.id, label.trim());
      setNewPlaintextToken(created.plaintext_token);
      setLabel('');
      setTokens((prev) => [created.token, ...prev]);
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to create intake token'
      );
    } finally {
      setCreating(false);
    }
  }

  async function handleRevoke(tokenId: string) {
    setRevokingId(tokenId);
    setError(null);
    try {
      await api.revokeIntakeToken(tokenId);
      setTokens((prev) =>
        prev.map((t) => (t.id === tokenId ? { ...t, is_active: false } : t))
      );
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to revoke intake token'
      );
    } finally {
      setRevokingId(null);
    }
  }

  async function handleCopy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }

  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/55 p-4">
      <div className="w-full max-w-2xl max-h-[90vh] overflow-y-auto rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] p-6 shadow-xl space-y-6">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Settings className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              Board Settings — {board.name}
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 dark:hover:bg-[#1E242B] dark:hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {error && (
          <div className="rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300">
            {error}
          </div>
        )}

        {/* Calm Health & Progress setting */}
        <div className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3.5 flex items-center justify-between gap-3">
          <div>
            <p className="text-xs font-semibold text-slate-900 dark:text-slate-100">
              Health &amp; Progress Bar
            </p>
            <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
              Display calm milestone completion and triage inbox health bars in the board header.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={board.gamification_enabled}
            disabled={togglingGamification}
            onClick={() => void onToggleGamification(!board.gamification_enabled)}
            className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors focus:outline-none focus:ring-2 focus:ring-[#C59B27]/60 disabled:opacity-60 ${
              board.gamification_enabled
                ? 'bg-[#C59B27] dark:bg-[#D4AF37]'
                : 'bg-slate-300 dark:bg-slate-600'
            }`}
          >
            <span
              className={`inline-block h-3.5 w-3.5 transform rounded-full bg-white dark:bg-[#1E242B] shadow-sm transition-transform ${
                board.gamification_enabled ? 'translate-x-4' : 'translate-x-1'
              }`}
            />
          </button>
        </div>

        {/* Board Visibility / Team Access (Owner / Admin) */}
        {isOrgAdmin && (
          <div className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5">
                <Lock className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
                <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  Board Visibility &amp; Team Access
                </h3>
              </div>
              {board.allowed_team_ids.length > 0 && (
                <button
                  type="button"
                  disabled={visibilityBusy}
                  onClick={() => void handleMakeOrgWide()}
                  className="text-[11px] font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:underline disabled:opacity-50"
                >
                  Make visible to everyone
                </button>
              )}
            </div>
            <p className="text-xs text-slate-500 dark:text-slate-400">
              {board.allowed_team_ids.length === 0
                ? 'Currently visible to all organization members. Select specific teams below to hide this board from other teams (Owners and Admins always keep access).'
                : 'Restricted: only members of the checked teams (plus org Owners and Admins) can view or edit this board.'}
            </p>
            {teams.length === 0 ? (
              <p className="text-xs text-slate-400">
                Create teams in Workspace &amp; Teams to restrict board visibility.
              </p>
            ) : (
              <div className="flex flex-wrap gap-2">
                {teams.map((t) => {
                  const checked = board.allowed_team_ids.includes(t.id);
                  return (
                    <label
                      key={t.id}
                      className={`inline-flex items-center gap-2 rounded-lg border px-3 py-1.5 text-xs cursor-pointer select-none transition-colors ${
                        checked
                          ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37] font-medium'
                          : 'border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] text-slate-700 dark:text-slate-200'
                      }`}
                    >
                      <input
                        type="checkbox"
                        disabled={visibilityBusy}
                        checked={checked}
                        onChange={() => void handleToggleAllowedTeam(t.id)}
                        className="h-3.5 w-3.5 rounded accent-[#C59B27]"
                      />
                      <span>{t.name}</span>
                    </label>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {/* Custom Columns Manager (Owner / Admin) */}
        <div className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
          <div className="flex items-center gap-1.5">
            <Columns3 className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
            <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
              Custom Columns
            </h3>
          </div>

          {!isOrgAdmin ? (
            <p className="text-xs text-slate-500 dark:text-slate-400">
              Only organization owners and admins can manage board columns and intake tokens.
            </p>
          ) : (
            <>
              <div className="space-y-1.5">
                {columns.map((col, idx) => (
                  <div
                    key={col.id}
                    className="flex flex-wrap items-center gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                  >
                    <input
                      type="text"
                      value={columnNameDrafts[col.id] ?? col.name}
                      onChange={(e) =>
                        setColumnNameDrafts((prev) => ({
                          ...prev,
                          [col.id]: e.target.value,
                        }))
                      }
                      onBlur={() => void handleSaveColumnName(col)}
                      className="flex-1 min-w-[140px] rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-2 py-1 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                    />

                    <label className="inline-flex items-center gap-1.5 text-[11px] text-slate-600 dark:text-slate-300 cursor-pointer select-none">
                      <input
                        type="checkbox"
                        disabled={columnBusy}
                        checked={col.is_done_column}
                        onChange={() => void handleToggleColumnDone(col)}
                        className="h-3.5 w-3.5 rounded accent-emerald-600"
                      />
                      <span>Done</span>
                    </label>

                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        disabled={columnBusy || idx === 0}
                        title="Move left"
                        onClick={() => void handleMoveColumn(col, -1)}
                        className="rounded p-1 text-slate-500 hover:bg-slate-200 dark:hover:bg-[#2A323D] disabled:opacity-30"
                      >
                        <ArrowUp className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        disabled={columnBusy || idx === columns.length - 1}
                        title="Move right"
                        onClick={() => void handleMoveColumn(col, 1)}
                        className="rounded p-1 text-slate-500 hover:bg-slate-200 dark:hover:bg-[#2A323D] disabled:opacity-30"
                      >
                        <ArrowDown className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        disabled={columnBusy}
                        title="Delete column (must be empty)"
                        onClick={() => void handleDeleteColumn(col.id)}
                        className="rounded p-1 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-40"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                ))}
              </div>

              <form onSubmit={handleAddColumn} className="flex flex-wrap items-center gap-2">
                <input
                  type="text"
                  required
                  value={newColumnName}
                  onChange={(e) => setNewColumnName(e.target.value)}
                  placeholder="New column name (e.g. Playtest QA)"
                  className="flex-1 min-w-[180px] rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                />
                <label className="inline-flex items-center gap-1.5 text-xs text-slate-600 dark:text-slate-300 cursor-pointer select-none">
                  <input
                    type="checkbox"
                    checked={newColumnDone}
                    onChange={(e) => setNewColumnDone(e.target.checked)}
                    className="h-3.5 w-3.5 rounded accent-emerald-600"
                  />
                  <span>Done column</span>
                </label>
                <button
                  type="submit"
                  disabled={columnBusy}
                  className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
                >
                  <Plus className="h-3.5 w-3.5" />
                  Add Column
                </button>
              </form>
            </>
          )}
        </div>

        {/* External Feedback Intake Tokens (Owner / Admin) */}
        {isOrgAdmin && (
          <div className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-5">
            <div className="flex items-center gap-1.5">
              <KeyRound className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                External Feedback Intake Tokens
              </h3>
            </div>
            <p className="text-xs text-slate-500 dark:text-slate-400">
              Generate Bearer tokens for in-game bug reporters or web forms to submit feedback directly to{' '}
              <code className="rounded bg-slate-100 dark:bg-[#1E242B] px-1 py-0.5 font-mono text-[11px]">
                POST /api/v1/intake
              </code>
              . Plaintext tokens are shown only once.
            </p>

            <form onSubmit={handleCreateToken} className="flex gap-2">
              <input
                type="text"
                required
                maxLength={100}
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                placeholder="Steam Playtest In-Game Reporter"
                className="flex-1 rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
              />
              <button
                type="submit"
                disabled={creating}
                className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
              >
                <Plus className="h-3.5 w-3.5" />
                {creating ? 'Creating…' : 'Create Token'}
              </button>
            </form>

            {newPlaintextToken && (
              <div className="rounded-lg border border-[#C59B27]/60 bg-[#C59B27]/10 dark:bg-[#D4AF37]/10 p-3 space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                    Copy this token now — it will not be shown again
                  </span>
                  <button
                    type="button"
                    onClick={() => void handleCopy(newPlaintextToken)}
                    className="inline-flex items-center gap-1 rounded-md border border-[#C59B27]/60 px-2 py-0.5 text-[11px] font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:bg-[#C59B27]/15"
                  >
                    {copied ? (
                      <>
                        <Check className="h-3 w-3" /> Copied
                      </>
                    ) : (
                      <>
                        <Copy className="h-3 w-3" /> Copy
                      </>
                    )}
                  </button>
                </div>
                <code className="block break-all rounded bg-white dark:bg-[#1E242B] p-2 font-mono text-[11px] text-slate-900 dark:text-slate-100 border border-slate-200 dark:border-slate-700">
                  {newPlaintextToken}
                </code>
              </div>
            )}

            <div className="space-y-1.5 pt-1">
              {loadingTokens ? (
                <p className="text-xs text-slate-500 dark:text-slate-400 py-3 text-center">
                  Loading tokens…
                </p>
              ) : tokens.length === 0 ? (
                <p className="rounded-lg border border-dashed border-slate-200 dark:border-slate-700 py-4 text-center text-xs text-slate-500 dark:text-slate-400">
                  No intake tokens created for this board yet.
                </p>
              ) : (
                tokens.map((tok) => (
                  <div
                    key={tok.id}
                    className="flex items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-xs font-medium text-slate-900 dark:text-slate-100 truncate">
                          {tok.label}
                        </span>
                        <span
                          className={`rounded-full px-1.5 py-0.5 text-[10px] font-semibold ${
                            tok.is_active
                              ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
                              : 'bg-slate-200 text-slate-600 dark:bg-slate-700 dark:text-slate-400'
                          }`}
                        >
                          {tok.is_active ? 'Active' : 'Revoked'}
                        </span>
                      </div>
                      <p className="text-[10px] font-mono text-slate-500 dark:text-slate-400">
                        Created {new Date(tok.created_at).toLocaleDateString()}
                      </p>
                    </div>

                    {tok.is_active && (
                      <button
                        type="button"
                        disabled={revokingId === tok.id}
                        onClick={() => void handleRevoke(tok.id)}
                        className="inline-flex items-center gap-1 rounded-md border border-red-300 dark:border-red-800/80 px-2 py-1 text-[11px] font-medium text-red-700 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50"
                      >
                        <Trash2 className="h-3 w-3" />
                        {revokingId === tok.id ? 'Revoking…' : 'Revoke'}
                      </button>
                    )}
                  </div>
                ))
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
