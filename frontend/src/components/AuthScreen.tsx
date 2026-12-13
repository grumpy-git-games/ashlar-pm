import { useEffect, useState } from 'react';
import { ArrowLeft, CheckCircle2, Eye, EyeOff } from 'lucide-react';
import ashlarBannerDark from '../assets/ashlar-banner-dark.jpg';
import ashlarBannerLight from '../assets/ashlar-banner-light.jpg';
import { api, ApiError } from '../api';
import type { AuthResponse } from '../types';

interface AuthScreenProps {
  inviteToken?: string | null;
  resetToken?: string | null;
  bootError?: string | null;
  onRetryBoot?: () => void;
  onAuthenticated: (auth: AuthResponse, inviteError?: string | null) => void;
  onClearInvite?: () => void;
  onClearReset?: () => void;
}

export function AuthScreen({
  inviteToken,
  resetToken,
  bootError,
  onRetryBoot,
  onAuthenticated,
  onClearInvite,
  onClearReset,
}: AuthScreenProps) {
  const [mode, setMode] = useState<
    'login' | 'register' | 'accept-invite' | 'forgot-password' | 'reset-password'
  >(resetToken ? 'reset-password' : inviteToken ? 'accept-invite' : 'login');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [displayName, setDisplayName] = useState('');
  const [organizationName, setOrganizationName] = useState('');
  const [tokenInput, setTokenInput] = useState(inviteToken ?? '');
  const [resetTokenInput, setResetTokenInput] = useState(resetToken ?? '');
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    if (resetToken) {
      setResetTokenInput(resetToken);
      setMode('reset-password');
      setError(null);
      setNotice(null);
    } else if (inviteToken) {
      setTokenInput(inviteToken);
      setMode('accept-invite');
    }
  }, [inviteToken, resetToken]);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setNotice(null);

    if (mode === 'forgot-password') {
      setSubmitting(true);
      try {
        const res = await api.forgotPassword(email.trim());
        if (res.smtp_configured) {
          setNotice(
            'If an account exists for that email, a one-time reset link has been queued for delivery.'
          );
        } else {
          setNotice(
            'SMTP email delivery is not configured on this server. Ask your Workspace Owner or Admin to generate a one-time password reset link in Workspace Settings → Members.'
          );
        }
      } catch (err) {
        setError(
          err instanceof ApiError
            ? err.message
            : 'Unable to reach server. Please try again.'
        );
      } finally {
        setSubmitting(false);
      }
      return;
    }

    if (mode === 'reset-password') {
      if (password.length < 8 || password.length > 128) {
        setError('New password must be between 8 and 128 characters.');
        return;
      }
      if (password !== confirmPassword) {
        setError('New password and confirmation do not match.');
        return;
      }
      setSubmitting(true);
      try {
        await api.resetPassword({
          token: resetTokenInput.trim(),
          new_password: password,
        });
        onClearReset?.();
        setResetTokenInput('');
        setPassword('');
        setConfirmPassword('');
        setMode('login');
        setNotice(
          'Password updated and all prior sessions signed out. Sign in with your new password.'
        );
      } catch (err) {
        setError(
          err instanceof ApiError
            ? err.message
            : 'Unable to reset password. Please check your reset link.'
        );
      } finally {
        setSubmitting(false);
      }
      return;
    }

    setSubmitting(true);
    try {
      let auth: AuthResponse;
      let inviteError: string | null = null;
      if (mode === 'accept-invite') {
        auth = await api.acceptInvite({
          token: tokenInput.trim(),
          display_name: displayName.trim(),
          password,
        });
        onClearInvite?.();
      } else if (mode === 'register') {
        auth = await api.register({
          email,
          password,
          display_name: displayName,
          organization_name: organizationName || undefined,
        });
      } else {
        auth = await api.login({ email, password });
        const pendingTok = (inviteToken ?? tokenInput).trim();
        if (pendingTok) {
          try {
            auth = await api.acceptInvite({ token: pendingTok });
            onClearInvite?.();
          } catch (invErr) {
            onClearInvite?.();
            inviteError =
              invErr instanceof ApiError
                ? `Signed in, but could not accept invite: ${invErr.message}`
                : 'Signed in, but could not accept invite.';
          }
        }
      }
      onAuthenticated(auth, inviteError);
    } catch (err) {
      if (err instanceof ApiError) {
        setError(err.message);
      } else {
        setError('Unable to reach server. Please try again.');
      }
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <main className="min-h-screen flex items-center justify-center p-6 bg-[#F8F9FA] dark:bg-[#1E242B]">
      <div className="w-full max-w-md overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] shadow-sm">
        <div className="border-b border-slate-200/80 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B]">
          <img
            src={ashlarBannerLight}
            alt="Ashlar — Project Management"
            className="block dark:hidden w-full h-44 object-cover object-center"
          />
          <img
            src={ashlarBannerDark}
            alt="Ashlar — Project Management"
            className="hidden dark:block w-full h-44 object-cover object-center"
          />
          <h1 className="sr-only">Ashlar</h1>
        </div>
        <div className="p-6 sm:p-8">
          {bootError && (
            <div
              role="alert"
              className="mb-4 flex items-center justify-between gap-2 rounded-lg border border-amber-300 dark:border-amber-700/70 bg-amber-50 dark:bg-amber-950/40 px-3 py-2 text-xs text-amber-800 dark:text-amber-200"
            >
              <span>{bootError}</span>
              {onRetryBoot && (
                <button
                  type="button"
                  onClick={onRetryBoot}
                  className="shrink-0 rounded-md border border-amber-400/70 px-2 py-0.5 font-medium hover:bg-amber-100 dark:hover:bg-amber-900/50"
                >
                  Retry
                </button>
              )}
            </div>
          )}

          <p className="text-center text-sm text-slate-600 dark:text-slate-300 mb-5">
            {mode === 'forgot-password'
              ? 'Request a one-time password reset link.'
              : mode === 'reset-password'
                ? 'Choose a new password for your Ashlar account.'
                : mode === 'accept-invite'
                  ? 'Accept your organization invitation to join the workspace.'
                  : mode === 'login'
                    ? 'Sign in to your workspace.'
                    : 'Create your account and initial project workspace.'}
          </p>

          {mode === 'forgot-password' || mode === 'reset-password' ? (
            <div className="mb-5 flex items-center justify-between text-xs">
              <button
                type="button"
                onClick={() => {
                  if (mode === 'reset-password') {
                    onClearReset?.();
                  }
                  setMode('login');
                  setError(null);
                  setNotice(null);
                }}
                className="inline-flex items-center gap-1 font-medium text-slate-600 dark:text-slate-300 hover:text-slate-900 dark:hover:text-slate-100"
              >
                <ArrowLeft className="h-3.5 w-3.5" />
                Back to Sign in
              </button>
              {mode === 'forgot-password' && (
                <button
                  type="button"
                  onClick={() => {
                    setMode('reset-password');
                    setError(null);
                    setNotice(null);
                  }}
                  className="font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                >
                  Have a reset token?
                </button>
              )}
            </div>
          ) : (
            <div className="grid grid-cols-3 gap-1 rounded-lg bg-slate-100 dark:bg-[#1E242B] p-1 mb-6">
              <button
                type="button"
                onClick={() => {
                  setMode('login');
                  setError(null);
                  setNotice(null);
                }}
                className={`rounded-md py-1.5 text-xs font-medium transition-colors ${
                  mode === 'login'
                    ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                    : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                }`}
              >
                Sign in
              </button>
              <button
                type="button"
                onClick={() => {
                  setMode('register');
                  setError(null);
                  setNotice(null);
                }}
                className={`rounded-md py-1.5 text-xs font-medium transition-colors ${
                  mode === 'register'
                    ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                    : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                }`}
              >
                Create workspace
              </button>
              <button
                type="button"
                onClick={() => {
                  setMode('accept-invite');
                  setError(null);
                  setNotice(null);
                }}
                className={`rounded-md py-1.5 text-xs font-medium transition-colors ${
                  mode === 'accept-invite'
                    ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                    : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                }`}
              >
                Accept invite
              </button>
            </div>
          )}

          {notice && (
            <div
              role="status"
              className="mb-4 flex items-start gap-2 rounded-lg border border-emerald-300 dark:border-emerald-700/70 bg-emerald-50 dark:bg-emerald-950/40 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-200"
            >
              <CheckCircle2 className="h-4 w-4 shrink-0 mt-0.5" />
              <span>{notice}</span>
            </div>
          )}

          {mode === 'accept-invite' && (
            <p className="mb-4 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2 text-[11px] text-slate-600 dark:text-slate-300">
              Already have an Ashlar account? Switch to{' '}
              <button
                type="button"
                onClick={() => {
                  setMode('login');
                  setError(null);
                }}
                className="font-semibold text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
              >
                Sign in
              </button>{' '}
              with your invite link or token to join automatically.
            </p>
          )}

          {mode === 'login' && (inviteToken || tokenInput.trim()) && (
            <p className="mb-4 rounded-lg border border-[#C59B27]/40 dark:border-[#D4AF37]/40 bg-[#C59B27]/10 dark:bg-[#D4AF37]/10 px-3 py-2 text-[11px] text-[#8c6b12] dark:text-[#D4AF37]">
              Your pending workspace invite will be accepted automatically once you sign in.
            </p>
          )}

          <form onSubmit={handleSubmit} className="space-y-4">
            {mode === 'accept-invite' && (
              <>
                <div>
                  <label
                    htmlFor="auth-invite-token"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Invite token
                  </label>
                  <input
                    id="auth-invite-token"
                    type="text"
                    required
                    value={tokenInput}
                    onChange={(e) => setTokenInput(e.target.value)}
                    placeholder="Paste your invitation token"
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 font-mono text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                  />
                </div>
                <div>
                  <label
                    htmlFor="auth-invite-display-name"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Display name
                  </label>
                  <input
                    id="auth-invite-display-name"
                    type="text"
                    required
                    autoComplete="name"
                    value={displayName}
                    onChange={(e) => setDisplayName(e.target.value)}
                    placeholder="Sam Rivera"
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                  />
                </div>
              </>
            )}

            {mode === 'register' && (
              <>
                <div>
                  <label
                    htmlFor="auth-register-display-name"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Display name
                  </label>
                  <input
                    id="auth-register-display-name"
                    type="text"
                    required
                    autoComplete="name"
                    value={displayName}
                    onChange={(e) => setDisplayName(e.target.value)}
                    placeholder="Alex Mercer"
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                  />
                </div>
                <div>
                  <label
                    htmlFor="auth-register-workspace-name"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                  >
                    Workspace name{' '}
                    <span className="font-normal text-slate-400">
                      (optional)
                    </span>
                  </label>
                  <input
                    id="auth-register-workspace-name"
                    type="text"
                    autoComplete="organization"
                    value={organizationName}
                    onChange={(e) => setOrganizationName(e.target.value)}
                    placeholder="Northstar Studio"
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                  />
                </div>
              </>
            )}

            {mode === 'reset-password' && (
              <div>
                <label
                  htmlFor="auth-reset-token"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Reset token
                </label>
                <input
                  id="auth-reset-token"
                  type="text"
                  required
                  value={resetTokenInput}
                  onChange={(e) => setResetTokenInput(e.target.value)}
                  placeholder="Paste your one-time password reset token"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 font-mono text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                />
              </div>
            )}

            {mode !== 'accept-invite' && mode !== 'reset-password' && (
              <div>
                <label
                  htmlFor="auth-email"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Email
                </label>
                <input
                  id="auth-email"
                  type="email"
                  required
                  autoComplete="email"
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                  placeholder="you@studio.dev"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                />
              </div>
            )}

            {mode !== 'forgot-password' && (
              <div>
                <div className="flex items-center justify-between mb-1">
                  <label
                    htmlFor="auth-password"
                    className="block text-xs font-medium text-slate-700 dark:text-slate-300"
                  >
                    {mode === 'reset-password' ? 'New password' : 'Password'}
                  </label>
                  {mode === 'login' && (
                    <button
                      type="button"
                      onClick={() => {
                        setMode('forgot-password');
                        setError(null);
                        setNotice(null);
                      }}
                      className="text-[11px] font-medium text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                    >
                      Forgot password?
                    </button>
                  )}
                </div>
                <div className="relative">
                  <input
                    id="auth-password"
                    type={showPassword ? 'text' : 'password'}
                    required
                    minLength={mode === 'login' ? undefined : 8}
                    maxLength={mode === 'login' ? undefined : 128}
                    autoComplete={
                      mode === 'login' ? 'current-password' : 'new-password'
                    }
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder={
                      mode === 'login'
                        ? 'Enter your password'
                        : 'Minimum 8 characters'
                    }
                    className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 pr-9 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                  />
                  <button
                    type="button"
                    onClick={() => setShowPassword((prev) => !prev)}
                    aria-label={showPassword ? 'Hide password' : 'Show password'}
                    title={showPassword ? 'Hide password' : 'Show password'}
                    className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                  >
                    {showPassword ? (
                      <EyeOff className="h-4 w-4" />
                    ) : (
                      <Eye className="h-4 w-4" />
                    )}
                  </button>
                </div>
              </div>
            )}

            {mode === 'reset-password' && (
              <div>
                <label
                  htmlFor="auth-confirm-password"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Confirm new password
                </label>
                <input
                  id="auth-confirm-password"
                  type={showPassword ? 'text' : 'password'}
                  required
                  minLength={8}
                  maxLength={128}
                  autoComplete="new-password"
                  value={confirmPassword}
                  onChange={(e) => setConfirmPassword(e.target.value)}
                  placeholder="Re-enter your new password"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                />
              </div>
            )}

            {error && (
              <div
                role="alert"
                className="rounded-lg border border-red-300 dark:border-red-700/70 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
              >
                {error}
              </div>
            )}

            <button
              type="submit"
              disabled={submitting}
              className="w-full rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] text-slate-950 font-medium py-2 text-sm transition-colors disabled:opacity-60"
            >
              {submitting
                ? 'Please wait…'
                : mode === 'forgot-password'
                  ? 'Request reset link'
                  : mode === 'reset-password'
                    ? 'Set new password'
                    : mode === 'accept-invite'
                      ? 'Join workspace'
                      : mode === 'login'
                        ? 'Sign in'
                        : 'Create workspace'}
            </button>
          </form>
        </div>
      </div>
    </main>
  );
}
