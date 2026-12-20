import { useCallback, useEffect, useState } from 'react';
import {
  Eye,
  EyeOff,
  KeyRound,
  Laptop,
  LogOut,
  RefreshCw,
  Shield,
  Trash2,
  User,
  X,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  AccentColor,
  ActiveSessionSummary,
  AuthResponse,
  UserSummary,
} from '../types';
import { AccentColorPicker } from './AccentColorPicker';
import { ConfirmAction } from './ConfirmAction';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { useToast } from './ToastProvider';

interface AccountSecurityModalProps {
  open: boolean;
  auth: AuthResponse;
  onClose: () => void;
  onProfileUpdated: (user: UserSummary) => void;
}

export function AccountSecurityModal({
  open,
  auth,
  onClose,
  onProfileUpdated,
}: AccountSecurityModalProps) {
  const { pushToast } = useToast();
  const [error, setError] = useState<string | null>(null);

  // Profile state
  const [displayName, setDisplayName] = useState(auth.user.display_name);
  const [profileColor, setProfileColor] = useState<AccentColor | null>(
    auth.user.color ?? null
  );
  const [savingProfile, setSavingProfile] = useState(false);

  // Change password state
  const [currentPassword, setCurrentPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [revokeOtherSessions, setRevokeOtherSessions] = useState(true);
  const [showPasswords, setShowPasswords] = useState(false);
  const [savingPassword, setSavingPassword] = useState(false);

  // Active sessions state
  const [sessions, setSessions] = useState<ActiveSessionSummary[]>([]);
  const [loadingSessions, setLoadingSessions] = useState(false);
  const [sessionBusy, setSessionBusy] = useState(false);

  const loadSessions = useCallback(async () => {
    setLoadingSessions(true);
    try {
      const list = await api.listSessions();
      setSessions(list);
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to load active sessions'
      );
    } finally {
      setLoadingSessions(false);
    }
  }, []);

  useEffect(() => {
    if (!open) return;
    setDisplayName(auth.user.display_name);
    setProfileColor(auth.user.color ?? null);
    setError(null);
    setCurrentPassword('');
    setNewPassword('');
    setConfirmPassword('');
    setShowPasswords(false);
    setRevokeOtherSessions(true);
    void loadSessions();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, loadSessions]);

  useEffect(() => {
    setDisplayName(auth.user.display_name);
    setProfileColor(auth.user.color ?? null);
  }, [auth.user.display_name, auth.user.color]);

  async function handleSaveProfile(e: React.FormEvent) {
    e.preventDefault();
    const trimmed = displayName.trim();
    if (!trimmed) {
      setError('Display name is required.');
      return;
    }
    setSavingProfile(true);
    setError(null);
    try {
      const updated = await api.updateProfile(trimmed, profileColor);
      onProfileUpdated(updated);
      pushToast({ title: 'Profile updated', tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update profile'
      );
    } finally {
      setSavingProfile(false);
    }
  }

  async function handleChangePassword(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    if (newPassword.length < 8 || newPassword.length > 128) {
      setError('New password must be between 8 and 128 characters.');
      return;
    }
    if (newPassword !== confirmPassword) {
      setError('New password and confirmation do not match.');
      return;
    }
    setSavingPassword(true);
    try {
      const res = await api.changePassword({
        current_password: currentPassword,
        new_password: newPassword,
        revoke_other_sessions: revokeOtherSessions,
      });
      setCurrentPassword('');
      setNewPassword('');
      setConfirmPassword('');
      await loadSessions();
      pushToast({
        title: 'Password updated',
        description:
          res.revoked_sessions > 0
            ? `Signed out ${res.revoked_sessions} other active ${res.revoked_sessions === 1 ? 'session' : 'sessions'}.`
            : undefined,
        tone: 'success',
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update password'
      );
    } finally {
      setSavingPassword(false);
    }
  }

  async function handleRevokeSession(sessionId: string) {
    setSessionBusy(true);
    setError(null);
    try {
      await api.revokeSession(sessionId);
      setSessions((prev) => prev.filter((s) => s.id !== sessionId));
      pushToast({ title: 'Session signed out', tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to revoke session'
      );
    } finally {
      setSessionBusy(false);
    }
  }

  async function handleRevokeOtherSessions() {
    setSessionBusy(true);
    setError(null);
    try {
      const res = await api.revokeOtherSessions();
      await loadSessions();
      pushToast({
        title:
          res.revoked_count === 0
            ? 'No other sessions active'
            : `Signed out ${res.revoked_count} other ${res.revoked_count === 1 ? 'device' : 'devices'}`,
        tone: 'success',
      });
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to revoke other sessions'
      );
    } finally {
      setSessionBusy(false);
    }
  }

  const otherSessionCount = sessions.filter((s) => !s.is_current).length;

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      labelledBy="account-security-title"
      panelClassName="w-full max-w-2xl h-[min(82vh,700px)] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl overflow-hidden outline-none"
    >
      {/* Pinned Header */}
      <div className="shrink-0 flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-5 sm:px-6 py-4">
        <div className="flex items-center gap-2">
          <Shield className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
          <h2
            id="account-security-title"
            className="text-base font-semibold text-slate-900 dark:text-slate-100"
          >
            Account &amp; Security
          </h2>
        </div>
        <ModalCloseButton onClick={onClose} />
      </div>

      {/* Pinned Error Banner */}
      {error && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 border-b border-red-200 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-5 sm:px-6 py-2 text-xs text-red-700 dark:text-red-300"
        >
          <span>{error}</span>
          <button
            type="button"
            onClick={() => setError(null)}
            aria-label="Dismiss error"
            className="rounded p-0.5 text-red-500 hover:bg-red-100 dark:hover:bg-red-900/50"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      {/* Scrollable Body */}
      <div className="flex-1 overflow-y-auto p-5 sm:p-6 space-y-6">
        {/* Section 1: Profile */}
        <section className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3">
          <div className="flex items-center gap-2">
            <User className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
            <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-700 dark:text-slate-200">
              Profile
            </h3>
          </div>
          <form onSubmit={handleSaveProfile} className="space-y-3">
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label
                  htmlFor="account-email"
                  className="block text-[11px] font-medium text-slate-600 dark:text-slate-400 mb-1"
                >
                  Email
                </label>
                <input
                  id="account-email"
                  type="email"
                  readOnly
                  value={auth.user.email}
                  className="w-full rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-100 dark:bg-[#232A33] px-3 py-1.5 text-xs text-slate-500 dark:text-slate-400 cursor-not-allowed"
                />
              </div>
              <div>
                <label
                  htmlFor="account-display-name"
                  className="block text-[11px] font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Display name
                </label>
                <input
                  id="account-display-name"
                  type="text"
                  required
                  maxLength={100}
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                />
              </div>
            </div>
            <AccentColorPicker
              label="Your Accent Colour (avatars & assignment badges)"
              value={profileColor}
              onChange={setProfileColor}
              allowClear
              size="sm"
            />
            <div className="flex justify-end">
              <button
                type="submit"
                disabled={
                  savingProfile ||
                  !displayName.trim() ||
                  (displayName.trim() === auth.user.display_name &&
                    profileColor === (auth.user.color ?? null))
                }
                className="rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3.5 py-1.5 text-xs font-semibold text-slate-950 transition-colors disabled:opacity-50"
              >
                {savingProfile ? 'Saving…' : 'Save Profile'}
              </button>
            </div>
          </form>
        </section>

        {/* Section 2: Change Password */}
        <section className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <KeyRound className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-700 dark:text-slate-200">
                Change Password
              </h3>
            </div>
            {!auth.demo_mode && (
              <button
                type="button"
                onClick={() => setShowPasswords((prev) => !prev)}
                className="inline-flex items-center gap-1 text-[11px] font-medium text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200"
              >
                {showPasswords ? (
                  <>
                    <EyeOff className="h-3.5 w-3.5" />
                    Hide
                  </>
                ) : (
                  <>
                    <Eye className="h-3.5 w-3.5" />
                    Show
                  </>
                )}
              </button>
            )}
          </div>

          {auth.demo_mode ? (
            <p className="rounded-lg border border-amber-300/70 dark:border-amber-700/60 bg-amber-50/80 dark:bg-amber-950/30 px-3 py-2 text-xs text-amber-900 dark:text-amber-200">
              Demo sandbox passwords are locked while{' '}
              <code className="font-mono text-[11px]">SEED_DEMO_DATA=true</code>{' '}
              so trial credentials remain intact.
            </p>
          ) : (
            <form onSubmit={handleChangePassword} className="space-y-3">
              <div>
                <label
                  htmlFor="account-current-password"
                  className="block text-[11px] font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Current password
                </label>
                <input
                  id="account-current-password"
                  type={showPasswords ? 'text' : 'password'}
                  required
                  autoComplete="current-password"
                  value={currentPassword}
                  onChange={(e) => setCurrentPassword(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                />
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div>
                  <label
                    htmlFor="account-new-password"
                    className="block text-[11px] font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    New password
                  </label>
                  <input
                    id="account-new-password"
                    type={showPasswords ? 'text' : 'password'}
                    required
                    minLength={8}
                    maxLength={128}
                    autoComplete="new-password"
                    placeholder="Minimum 8 characters"
                    value={newPassword}
                    onChange={(e) => setNewPassword(e.target.value)}
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                  />
                </div>
                <div>
                  <label
                    htmlFor="account-confirm-password"
                    className="block text-[11px] font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Confirm new password
                  </label>
                  <input
                    id="account-confirm-password"
                    type={showPasswords ? 'text' : 'password'}
                    required
                    minLength={8}
                    maxLength={128}
                    autoComplete="new-password"
                    placeholder="Re-enter new password"
                    value={confirmPassword}
                    onChange={(e) => setConfirmPassword(e.target.value)}
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                  />
                </div>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                <label className="inline-flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300">
                  <input
                    type="checkbox"
                    checked={revokeOtherSessions}
                    onChange={(e) => setRevokeOtherSessions(e.target.checked)}
                    className="rounded border-slate-300 text-[#C59B27] focus:ring-[#C59B27]"
                  />
                  Sign out all other active devices
                </label>
                <button
                  type="submit"
                  disabled={
                    savingPassword ||
                    !currentPassword ||
                    !newPassword ||
                    !confirmPassword
                  }
                  className="rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3.5 py-1.5 text-xs font-semibold text-slate-950 transition-colors disabled:opacity-50"
                >
                  {savingPassword ? 'Updating…' : 'Update Password'}
                </button>
              </div>
            </form>
          )}
        </section>

        {/* Section 3: Active Sessions */}
        <section className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Laptop className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-700 dark:text-slate-200">
                Active Sessions ({sessions.length})
              </h3>
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                disabled={loadingSessions}
                onClick={() => void loadSessions()}
                title="Refresh sessions"
                aria-label="Refresh sessions"
                className="rounded-md border border-slate-200 dark:border-slate-700 p-1.5 text-slate-500 hover:border-[#C59B27] hover:text-slate-800 dark:text-slate-300"
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${loadingSessions ? 'animate-spin' : ''}`}
                />
              </button>
              {otherSessionCount > 0 && (
                <ConfirmAction
                  compact
                  busy={sessionBusy}
                  tone="danger"
                  confirmMessage={`Sign out ${otherSessionCount} other ${otherSessionCount === 1 ? 'device' : 'devices'}?`}
                  confirmLabel="Sign out all"
                  onConfirm={handleRevokeOtherSessions}
                  triggerLabel={
                    <>
                      <LogOut className="h-3 w-3" />
                      Sign out all other devices
                    </>
                  }
                />
              )}
            </div>
          </div>

          {loadingSessions ? (
            <p className="py-4 text-center text-xs text-slate-400">
              Loading active sessions…
            </p>
          ) : sessions.length === 0 ? (
            <p className="py-4 text-center text-xs text-slate-500 dark:text-slate-400">
              No active sessions found.
            </p>
          ) : (
            <div className="space-y-2">
              {sessions.map((s) => (
                <div
                  key={s.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] px-3 py-2.5"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <p className="text-xs font-medium text-slate-900 dark:text-slate-100 truncate max-w-[360px]">
                        {s.user_agent || 'Unknown browser or client'}
                      </p>
                      {s.is_current && (
                        <span className="rounded-full bg-[#C59B27]/20 dark:bg-[#D4AF37]/20 px-2 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                          Current session
                        </span>
                      )}
                    </div>
                    <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
                      IP: {s.ip_address || 'local'} · Last active{' '}
                      {new Date(s.last_seen_at).toLocaleString()} · Expires{' '}
                      {new Date(s.expires_at).toLocaleDateString()}
                    </p>
                  </div>
                  {!s.is_current && (
                    <ConfirmAction
                      compact
                      busy={sessionBusy}
                      confirmLabel="Revoke"
                      onConfirm={() => handleRevokeSession(s.id)}
                      triggerTitle="Sign out this session"
                      triggerAriaLabel="Sign out this session"
                      triggerClassName="inline-flex items-center gap-1 rounded-md border border-slate-200 dark:border-slate-600 px-2 py-1 text-[11px] font-medium text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50"
                      triggerLabel={
                        <>
                          <Trash2 className="h-3 w-3" />
                          Revoke
                        </>
                      }
                    />
                  )}
                </div>
              ))}
            </div>
          )}
        </section>
      </div>
    </ModalShell>
  );
}
