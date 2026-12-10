import { useEffect, useState } from 'react';
import ashlarBannerDark from '../assets/ashlar-banner-dark.jpg';
import ashlarBannerLight from '../assets/ashlar-banner-light.jpg';
import { api, ApiError } from '../api';
import type { AuthResponse } from '../types';

interface AuthScreenProps {
  inviteToken?: string | null;
  onAuthenticated: (auth: AuthResponse) => void;
  onClearInvite?: () => void;
}

export function AuthScreen({
  inviteToken,
  onAuthenticated,
  onClearInvite,
}: AuthScreenProps) {
  const [mode, setMode] = useState<'login' | 'register' | 'accept-invite'>(
    inviteToken ? 'accept-invite' : 'login'
  );
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [organizationName, setOrganizationName] = useState('');
  const [tokenInput, setTokenInput] = useState(inviteToken ?? '');
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    if (inviteToken) {
      setTokenInput(inviteToken);
      setMode('accept-invite');
    }
  }, [inviteToken]);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setSubmitting(true);
    try {
      let auth: AuthResponse;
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
        if (inviteToken) {
          try {
            auth = await api.acceptInvite({ token: inviteToken });
            onClearInvite?.();
          } catch (invErr) {
            setError(
              invErr instanceof ApiError
                ? invErr.message
                : 'Signed in, but could not accept invite'
            );
          }
        }
      }
      onAuthenticated(auth);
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
        <p className="text-center text-sm text-slate-600 dark:text-slate-300 mb-5">
          {mode === 'accept-invite'
            ? 'Accept your organization invitation to join the workspace.'
            : mode === 'login'
              ? 'Sign in to your workspace.'
              : 'Create your account and initial project workspace.'}
        </p>

        <div
          className={`grid ${inviteToken ? 'grid-cols-3' : 'grid-cols-2'} gap-1 rounded-lg bg-slate-100 dark:bg-[#1E242B] p-1 mb-6`}
        >
          {inviteToken && (
            <button
              type="button"
              onClick={() => {
                setMode('accept-invite');
                setError(null);
              }}
              className={`rounded-md py-1.5 text-xs font-medium transition-colors ${
                mode === 'accept-invite'
                  ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
              }`}
            >
              Accept invite
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              setMode('login');
              setError(null);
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
            }}
            className={`rounded-md py-1.5 text-xs font-medium transition-colors ${
              mode === 'register'
                ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
            }`}
          >
            Create workspace
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-4">
          {mode === 'accept-invite' && (
            <>
              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Invite Token
                </label>
                <input
                  type="text"
                  required
                  value={tokenInput}
                  onChange={(e) => setTokenInput(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 font-mono text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                />
              </div>
              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Display name
                </label>
                <input
                  type="text"
                  required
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
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Display name
                </label>
                <input
                  type="text"
                  required
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  placeholder="Alex Mercer"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                />
              </div>
              <div>
                <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                  Workspace name
                </label>
                <input
                  type="text"
                  value={organizationName}
                  onChange={(e) => setOrganizationName(e.target.value)}
                  placeholder="Northstar Studio"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
                />
              </div>
            </>
          )}

          {mode !== 'accept-invite' && (
            <div>
              <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
                Email
              </label>
              <input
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

          <div>
            <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
              Password
            </label>
            <input
              type="password"
              required
              minLength={8}
              autoComplete={
                mode === 'login' ? 'current-password' : 'new-password'
              }
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              placeholder="Minimum 8 characters"
              className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-2 text-sm text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none focus:ring-1 focus:ring-[#C59B27]"
            />
          </div>

          {error && (
            <div className="rounded-lg border border-red-300 dark:border-red-700/70 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300">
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
