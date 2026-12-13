import { useCallback, useEffect, useState } from 'react';
import {
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Clock,
  Copy,
  KeyRound,
  Lock,
  Pencil,
  Plus,
  RefreshCw,
  RotateCcw,
  Send,
  Trash2,
  Webhook,
  XCircle,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  Board,
  OutboundChannel,
  OutboundDelivery,
  OutboundDeliveryStatus,
  OutboundEventType,
  OutboundProvider,
} from '../types';
import { ConfirmAction } from './ConfirmAction';
import { useToast } from './ToastProvider';

interface OutboundWebhooksPanelProps {
  scope: 'org' | 'board';
  board?: Board;
}

const PROVIDER_META: Record<
  OutboundProvider,
  { label: string; placeholder: string; hint: string }
> = {
  discord: {
    label: 'Discord',
    placeholder: 'https://discord.com/api/webhooks/1234567890/…',
    hint: 'Discord Channel Settings → Integrations → Webhooks → New Webhook → Copy Webhook URL.',
  },
  slack: {
    label: 'Slack',
    placeholder: 'https://hooks.slack.com/services/T00000/B00000/…',
    hint: 'Create a Slack Incoming Webhook for a channel and paste the https://hooks.slack.com/services/… URL.',
  },
  generic: {
    label: 'Generic Webhook (HMAC-SHA256)',
    placeholder: 'https://your-service.example.com/webhooks/ashlar',
    hint: 'Signed with X-Ashlar-Signature-256: sha256=<hex> over raw UTF-8 JSON body bytes.',
  },
};

const ALL_EVENT_OPTIONS: {
  value: OutboundEventType;
  label: string;
  orgOnly?: boolean;
}[] = [
  { value: 'item.assigned', label: 'Card Assigned' },
  { value: 'team.task_unassigned', label: 'Unassigned Team Task' },
  { value: 'item.comment_added', label: 'Card Comment' },
  { value: 'item.mentioned', label: '@Mention' },
  { value: 'board.message_posted', label: 'Board Note / Discussion' },
  { value: 'team.leader_assigned', label: 'Team Leader Updated' },
  { value: 'org.invite_created', label: 'Org Invite Created', orgOnly: true },
];

const DELIVERY_STATUS_STYLE: Record<
  OutboundDeliveryStatus,
  { badge: string; label: string }
> = {
  delivered: {
    badge:
      'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300',
    label: 'Delivered',
  },
  pending: {
    badge: 'bg-sky-100 text-sky-800 dark:bg-sky-950/60 dark:text-sky-300',
    label: 'Pending',
  },
  failed: {
    badge:
      'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300',
    label: 'Retrying',
  },
  dead_letter: {
    badge: 'bg-rose-100 text-rose-800 dark:bg-rose-950/60 dark:text-rose-300',
    label: 'Dead Letter',
  },
};

export function OutboundWebhooksPanel({
  scope,
  board,
}: OutboundWebhooksPanelProps) {
  const { pushToast } = useToast();
  const isBoardScope = scope === 'board' && Boolean(board);
  const eventOptions = ALL_EVENT_OPTIONS.filter(
    (opt) => !isBoardScope || !opt.orgOnly
  );

  const [channels, setChannels] = useState<OutboundChannel[]>([]);
  const [deliveries, setDeliveries] = useState<OutboundDelivery[]>([]);
  const [loading, setLoading] = useState(false);
  const [creating, setCreating] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Create form
  const [name, setName] = useState('');
  const [provider, setProvider] = useState<OutboundProvider>('discord');
  const [targetUrl, setTargetUrl] = useState('');
  const [selectedEvents, setSelectedEvents] = useState<OutboundEventType[]>([
    'item.assigned',
    'item.comment_added',
    'board.message_posted',
  ]);

  // Inline Edit mode for existing channel
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState('');
  const [editUrl, setEditUrl] = useState('');
  const [editEvents, setEditEvents] = useState<OutboundEventType[]>([]);
  const [savingEdit, setSavingEdit] = useState(false);

  // One-time secret display, live test feedback, & expandable error details
  const [revealedSecret, setRevealedSecret] = useState<{
    channelName: string;
    secret: string;
  } | null>(null);
  const [copiedSecret, setCopiedSecret] = useState(false);
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<{
    channelName: string;
    delivery: OutboundDelivery;
  } | null>(null);
  const [retryingId, setRetryingId] = useState<string | null>(null);
  const [expandedErrorIds, setExpandedErrorIds] = useState<Set<string>>(
    () => new Set()
  );

  const loadAll = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [chList, dlList] =
        scope === 'board' && board
          ? await Promise.all([
              api.listBoardChannels(board.id),
              api.listBoardDeliveries(board.id, { limit: 30 }),
            ])
          : await Promise.all([
              api.listOrgChannels(),
              api.listOrgDeliveries({ limit: 30 }),
            ]);
      setChannels(chList);
      setDeliveries(dlList);
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to load outbound webhooks'
      );
    } finally {
      setLoading(false);
    }
  }, [scope, board]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  function toggleEvent(ev: OutboundEventType) {
    setSelectedEvents((prev) =>
      prev.includes(ev) ? prev.filter((e) => e !== ev) : [...prev, ev]
    );
  }

  function toggleEditEvent(ev: OutboundEventType) {
    setEditEvents((prev) =>
      prev.includes(ev) ? prev.filter((e) => e !== ev) : [...prev, ev]
    );
  }

  function startEditChannel(ch: OutboundChannel) {
    setEditingId(ch.id);
    setEditName(ch.name);
    setEditUrl('');
    setEditEvents([...ch.event_types]);
    setError(null);
  }

  async function handleSaveEdit(ch: OutboundChannel) {
    if (!editName.trim() || editEvents.length === 0) {
      setError('Channel name and at least one subscribed event are required.');
      return;
    }
    setSavingEdit(true);
    setError(null);
    try {
      await api.updateOutboundChannel(ch.id, {
        name: editName.trim(),
        ...(editUrl.trim() ? { target_url: editUrl.trim() } : {}),
        event_types: editEvents,
      });
      setEditingId(null);
      setEditUrl('');
      await loadAll();
      pushToast({ title: `Updated webhook "${editName.trim()}"`, tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update webhook'
      );
    } finally {
      setSavingEdit(false);
    }
  }

  async function handleCreate(e: React.FormEvent) {
    e.preventDefault();
    if (!name.trim() || !targetUrl.trim() || selectedEvents.length === 0) {
      setError('Name, webhook URL, and at least one event type are required');
      return;
    }
    setCreating(true);
    setError(null);
    setRevealedSecret(null);
    try {
      const payload = {
        name: name.trim(),
        provider,
        target_url: targetUrl.trim(),
        event_types: selectedEvents,
      };
      const res =
        scope === 'board' && board
          ? await api.createBoardChannel(board.id, payload)
          : await api.createOrgChannel(payload);

      if (res.plaintext_signing_secret) {
        setRevealedSecret({
          channelName: res.channel.name,
          secret: res.plaintext_signing_secret,
        });
      }
      setName('');
      setTargetUrl('');
      await loadAll();
      pushToast({ title: `Added webhook "${res.channel.name}"`, tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to create webhook'
      );
    } finally {
      setCreating(false);
    }
  }

  async function handleToggleEnabled(ch: OutboundChannel) {
    setBusy(true);
    setError(null);
    try {
      await api.updateOutboundChannel(ch.id, { is_enabled: !ch.is_enabled });
      await loadAll();
      pushToast({
        title: ch.is_enabled
          ? `Paused webhook "${ch.name}"`
          : `Enabled webhook "${ch.name}"`,
        tone: 'info',
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update webhook'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleRotateSecret(ch: OutboundChannel) {
    setBusy(true);
    setError(null);
    try {
      const res = await api.updateOutboundChannel(ch.id, {
        rotate_signing_secret: true,
      });
      if (res.plaintext_signing_secret) {
        setRevealedSecret({
          channelName: res.channel.name,
          secret: res.plaintext_signing_secret,
        });
      }
      await loadAll();
      pushToast({
        title: `Rotated signing secret for "${ch.name}"`,
        tone: 'success',
      });
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to rotate signing secret'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleDelete(ch: OutboundChannel) {
    setBusy(true);
    setError(null);
    try {
      await api.deleteOutboundChannel(ch.id);
      if (editingId === ch.id) setEditingId(null);
      await loadAll();
      pushToast({ title: `Deleted webhook "${ch.name}"`, tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to delete webhook'
      );
    } finally {
      setBusy(false);
    }
  }

  async function handleTest(ch: OutboundChannel) {
    setTestingId(ch.id);
    setError(null);
    setTestResult(null);
    try {
      const delivery = await api.testOutboundChannel(ch.id);
      setTestResult({ channelName: ch.name, delivery });
      await loadAll();
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to send test ping'
      );
    } finally {
      setTestingId(null);
    }
  }

  async function handleRetry(deliveryId: string) {
    setRetryingId(deliveryId);
    setError(null);
    try {
      await api.retryOutboundDelivery(deliveryId);
      await loadAll();
      pushToast({ title: 'Delivery queued for retry', tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to retry delivery'
      );
    } finally {
      setRetryingId(null);
    }
  }

  async function handleCopySecret(secret: string) {
    try {
      await navigator.clipboard.writeText(secret);
      setCopiedSecret(true);
      pushToast({ title: 'Signing secret copied', tone: 'success' });
      setTimeout(() => setCopiedSecret(false), 2000);
    } catch {
      setCopiedSecret(false);
    }
  }

  function toggleExpandedError(id: string) {
    setExpandedErrorIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  const meta = PROVIDER_META[provider];

  return (
    <div className="space-y-5">
      {isBoardScope && board?.visibility === 'restricted' && (
        <div className="flex items-start gap-2.5 rounded-lg border border-[#C59B27]/45 bg-[#C59B27]/10 dark:bg-[#D4AF37]/10 px-3.5 py-2.5 text-xs text-slate-800 dark:text-slate-100">
          <Lock className="h-4 w-4 shrink-0 text-[#8c6b12] dark:text-[#D4AF37] mt-0.5" />
          <p className="leading-relaxed">
            <strong>Confidential Board Isolation:</strong> Events on this
            restricted board <strong>never</strong> fire org-wide webhooks. Only
            webhooks configured right here receive updates from this board, and
            non-member admins cannot view them.
          </p>
        </div>
      )}

      {!isBoardScope && (
        <p className="text-xs text-slate-500 dark:text-slate-400">
          Org-wide channels receive events from organization-visible boards and
          workspace events. Restricted / confidential boards (such as HR) are
          automatically excluded and use board-scoped webhooks instead.
        </p>
      )}

      {error && (
        <div
          role="alert"
          className="rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
        >
          {error}
        </div>
      )}

      {/* One-time HMAC Signing Secret banner */}
      {revealedSecret && (
        <div className="rounded-xl border border-emerald-300 dark:border-emerald-700 bg-emerald-50 dark:bg-emerald-950/35 p-3.5 space-y-2">
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-emerald-900 dark:text-emerald-200">
              <KeyRound className="h-3.5 w-3.5" />
              One-Time Signing Secret — {revealedSecret.channelName}
            </span>
            <button
              type="button"
              onClick={() => setRevealedSecret(null)}
              className="text-[11px] text-emerald-700 dark:text-emerald-300 hover:underline"
            >
              Dismiss
            </button>
          </div>
          <p className="text-[11px] text-emerald-800 dark:text-emerald-300">
            Copy this HMAC-SHA256 signing secret now. It is stored AES-256-GCM
            encrypted and will never be displayed again (verify via{' '}
            <code className="font-mono">X-Ashlar-Signature-256</code>).
          </p>
          <div className="flex items-center gap-2">
            <code className="flex-1 overflow-x-auto rounded border border-emerald-300/70 dark:border-emerald-800 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 font-mono text-[11px] text-slate-900 dark:text-slate-100">
              {revealedSecret.secret}
            </code>
            <button
              type="button"
              onClick={() => void handleCopySecret(revealedSecret.secret)}
              className="inline-flex items-center gap-1 rounded-lg bg-emerald-700 hover:bg-emerald-800 px-3 py-1.5 text-xs font-semibold text-white shrink-0"
            >
              {copiedSecret ? (
                <>
                  <Check className="h-3.5 w-3.5" />
                  Copied
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5" />
                  Copy
                </>
              )}
            </button>
          </div>
        </div>
      )}

      {/* Live Test Result feedback (full unwrapped error detail) */}
      {testResult && (
        <div
          role="status"
          className={`flex items-start justify-between gap-2 rounded-lg border px-3.5 py-2.5 text-xs ${
            testResult.delivery.status === 'delivered'
              ? 'border-emerald-300 dark:border-emerald-800 bg-emerald-50 dark:bg-emerald-950/30 text-emerald-800 dark:text-emerald-200'
              : 'border-amber-300 dark:border-amber-800 bg-amber-50 dark:bg-amber-950/30 text-amber-900 dark:text-amber-200'
          }`}
        >
          <div className="flex items-start gap-2 min-w-0">
            {testResult.delivery.status === 'delivered' ? (
              <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-600 dark:text-emerald-400 mt-0.5" />
            ) : (
              <XCircle className="h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400 mt-0.5" />
            )}
            <span className="break-words">
              Test ping to <strong>{testResult.channelName}</strong>:{' '}
              {testResult.delivery.status === 'delivered'
                ? `Delivered (HTTP ${testResult.delivery.last_http_status ?? 200})`
                : `${testResult.delivery.status} — ${testResult.delivery.last_error ?? 'delivery failed'}`}
            </span>
          </div>
          <button
            type="button"
            onClick={() => setTestResult(null)}
            className="text-[11px] underline shrink-0"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Add New Channel Form */}
      <form
        onSubmit={(e) => void handleCreate(e)}
        className="rounded-xl border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4 space-y-3"
      >
        <div className="flex items-center gap-1.5">
          <Webhook className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
          <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-600 dark:text-slate-300">
            Add {isBoardScope ? 'Board' : 'Org-Wide'} Webhook
          </h3>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <div>
            <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
              Channel Name
            </label>
            <input
              type="text"
              required
              maxLength={100}
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={
                isBoardScope ? '#hr-private-alerts' : '#studio-dev-alerts'
              }
              className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
            />
          </div>

          <div>
            <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
              Provider
            </label>
            <select
              value={provider}
              onChange={(e) => setProvider(e.target.value as OutboundProvider)}
              className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
            >
              <option value="discord">Discord Incoming Webhook</option>
              <option value="slack">Slack Incoming Webhook</option>
              <option value="generic">Generic JSON + HMAC-SHA256</option>
            </select>
          </div>
        </div>

        <div>
          <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
            Webhook URL
          </label>
          <input
            type="url"
            required
            value={targetUrl}
            onChange={(e) => setTargetUrl(e.target.value)}
            placeholder={meta.placeholder}
            className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1.5 text-xs font-mono text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
          />
          <p className="mt-1 text-[10px] text-slate-500 dark:text-slate-400">
            {meta.hint}
          </p>
        </div>

        <div>
          <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1.5">
            Subscribed Events
          </label>
          <div className="flex flex-wrap gap-1.5">
            {eventOptions.map((ev) => {
              const active = selectedEvents.includes(ev.value);
              return (
                <button
                  key={ev.value}
                  type="button"
                  onClick={() => toggleEvent(ev.value)}
                  className={`rounded-md border px-2 py-1 text-[11px] font-medium transition-colors ${
                    active
                      ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37]'
                      : 'border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] text-slate-600 dark:text-slate-300'
                  }`}
                >
                  {ev.label}
                </button>
              );
            })}
          </div>
        </div>

        <div className="flex justify-end">
          <button
            type="submit"
            disabled={
              creating ||
              !name.trim() ||
              !targetUrl.trim() ||
              selectedEvents.length === 0
            }
            className="inline-flex items-center gap-1.5 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3.5 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-50"
          >
            <Plus className="h-3.5 w-3.5" />
            {creating ? 'Adding…' : 'Add Webhook'}
          </button>
        </div>
      </form>

      {/* Configured Channels List */}
      <div className="space-y-2">
        <div className="flex items-center justify-between">
          <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
            Configured Channels ({channels.length})
          </h3>
          <button
            type="button"
            disabled={loading}
            onClick={() => void loadAll()}
            title="Refresh"
            aria-label="Refresh webhooks"
            className="rounded-md border border-slate-200 dark:border-slate-700 p-1 text-slate-500 hover:border-[#C59B27] hover:text-slate-800 dark:text-slate-300"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`}
            />
          </button>
        </div>

        {loading && channels.length === 0 ? (
          <p className="text-xs text-slate-400">Loading webhooks…</p>
        ) : channels.length === 0 ? (
          <p className="rounded-lg border border-dashed border-slate-300 dark:border-slate-700 p-4 text-center text-xs text-slate-500 dark:text-slate-400">
            No {isBoardScope ? 'board-scoped' : 'org-wide'} webhooks configured
            yet.
          </p>
        ) : (
          <div className="space-y-2">
            {channels.map((ch) => {
              const isEditing = editingId === ch.id;
              return (
                <div
                  key={ch.id}
                  className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3 space-y-2"
                >
                  {isEditing ? (
                    <div className="space-y-2.5">
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                        <div>
                          <label className="block text-[10px] font-medium text-slate-500 dark:text-slate-400 mb-1">
                            Channel Name
                          </label>
                          <input
                            type="text"
                            maxLength={100}
                            value={editName}
                            onChange={(e) => setEditName(e.target.value)}
                            className="w-full rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                          />
                        </div>
                        <div>
                          <label className="block text-[10px] font-medium text-slate-500 dark:text-slate-400 mb-1">
                            New Webhook URL (optional — leave blank to keep
                            current)
                          </label>
                          <input
                            type="url"
                            value={editUrl}
                            onChange={(e) => setEditUrl(e.target.value)}
                            placeholder={ch.target_url_masked}
                            className="w-full rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] px-2.5 py-1 text-xs font-mono text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                          />
                        </div>
                      </div>

                      <div>
                        <label className="block text-[10px] font-medium text-slate-500 dark:text-slate-400 mb-1">
                          Subscribed Events
                        </label>
                        <div className="flex flex-wrap gap-1.5">
                          {eventOptions.map((ev) => {
                            const active = editEvents.includes(ev.value);
                            return (
                              <button
                                key={ev.value}
                                type="button"
                                onClick={() => toggleEditEvent(ev.value)}
                                className={`rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors ${
                                  active
                                    ? 'border-[#C59B27] bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 text-[#8c6b12] dark:text-[#D4AF37]'
                                    : 'border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] text-slate-600 dark:text-slate-300'
                                }`}
                              >
                                {ev.label}
                              </button>
                            );
                          })}
                        </div>
                      </div>

                      <div className="flex justify-end gap-2 pt-1">
                        <button
                          type="button"
                          disabled={savingEdit}
                          onClick={() => setEditingId(null)}
                          className="rounded-md px-2.5 py-1 text-[11px] font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-[#2A323D]"
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          disabled={
                            savingEdit ||
                            !editName.trim() ||
                            editEvents.length === 0
                          }
                          onClick={() => void handleSaveEdit(ch)}
                          className="rounded-md bg-[#C59B27] dark:bg-[#D4AF37] px-3 py-1 text-[11px] font-semibold text-slate-950 disabled:opacity-50"
                        >
                          {savingEdit ? 'Saving…' : 'Save Changes'}
                        </button>
                      </div>
                    </div>
                  ) : (
                    <>
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                              {ch.name}
                            </span>
                            <span className="rounded bg-slate-200 dark:bg-[#2A323D] px-1.5 py-0.5 text-[10px] font-semibold uppercase text-slate-700 dark:text-slate-200">
                              {ch.provider}
                            </span>
                            {ch.has_signing_secret && (
                              <span className="rounded bg-emerald-100 dark:bg-emerald-950/50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-800 dark:text-emerald-300">
                                HMAC Signed
                              </span>
                            )}
                            {!ch.is_enabled && (
                              <span className="rounded bg-slate-300 dark:bg-slate-700 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300">
                                Paused
                              </span>
                            )}
                          </div>
                          <p className="font-mono text-[10px] text-slate-500 dark:text-slate-400 truncate mt-0.5">
                            {ch.target_url_masked}
                          </p>
                        </div>

                        <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => startEditChannel(ch)}
                            title="Edit webhook"
                            className="inline-flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27] px-2 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-40"
                          >
                            <Pencil className="h-3 w-3" />
                            Edit
                          </button>

                          <button
                            type="button"
                            disabled={
                              busy || !ch.is_enabled || testingId === ch.id
                            }
                            onClick={() => void handleTest(ch)}
                            className="inline-flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27] px-2 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-40"
                          >
                            <Send className="h-3 w-3 text-[#C59B27] dark:text-[#D4AF37]" />
                            {testingId === ch.id ? 'Sending…' : 'Send Test'}
                          </button>

                          {ch.provider === 'generic' && (
                            <ConfirmAction
                              compact
                              tone="warning"
                              busy={busy}
                              confirmMessage="Rotate HMAC secret? Receivers must update."
                              confirmLabel="Rotate"
                              onConfirm={() => handleRotateSecret(ch)}
                              triggerTitle="Rotate HMAC signing secret"
                              triggerClassName="inline-flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27] px-2 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-40"
                              triggerLabel={
                                <>
                                  <KeyRound className="h-3 w-3" />
                                  Rotate
                                </>
                              }
                            />
                          )}

                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => void handleToggleEnabled(ch)}
                            className="rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] hover:border-[#C59B27] px-2 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 disabled:opacity-40"
                          >
                            {ch.is_enabled ? 'Pause' : 'Enable'}
                          </button>

                          <ConfirmAction
                            compact
                            busy={busy}
                            confirmLabel="Delete"
                            onConfirm={() => handleDelete(ch)}
                            triggerTitle="Delete webhook"
                            triggerAriaLabel={`Delete webhook ${ch.name}`}
                            triggerClassName="rounded-md p-1 text-slate-400 hover:bg-red-50 dark:hover:bg-red-950/30 hover:text-red-500 disabled:opacity-40"
                            triggerLabel={<Trash2 className="h-3.5 w-3.5" />}
                          />
                        </div>
                      </div>

                      <div className="flex flex-wrap gap-1">
                        {ch.event_types.map((ev) => (
                          <span
                            key={ev}
                            className="rounded bg-white dark:bg-[#2A323D] border border-slate-200 dark:border-slate-700 px-1.5 py-0.5 font-mono text-[10px] text-slate-600 dark:text-slate-300"
                          >
                            {ev}
                          </span>
                        ))}
                      </div>
                    </>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Recent Outbound Delivery Log */}
      <div className="border-t border-slate-200 dark:border-slate-700 pt-4 space-y-2">
        <div className="flex items-center justify-between">
          <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
            Recent Delivery Log ({deliveries.length})
          </h3>
        </div>

        {deliveries.length === 0 ? (
          <p className="text-xs text-slate-500 dark:text-slate-400">
            No outbound deliveries logged yet. Trigger an event or click Send
            Test above.
          </p>
        ) : (
          <div className="space-y-1.5 max-h-64 overflow-y-auto pr-1">
            {deliveries.map((dl) => {
              const st = DELIVERY_STATUS_STYLE[dl.status];
              const canRetry =
                dl.status === 'dead_letter' && dl.delivery_kind === 'webhook';
              const errExpanded = expandedErrorIds.has(dl.id);
              return (
                <div
                  key={dl.id}
                  className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2 text-xs space-y-1"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span
                          className={`rounded px-1.5 py-0.5 text-[10px] font-semibold ${st.badge}`}
                        >
                          {st.label}
                        </span>
                        <span className="font-mono text-[10px] text-slate-600 dark:text-slate-300">
                          {dl.event_type}
                        </span>
                        <span className="text-[11px] font-medium text-slate-800 dark:text-slate-100 truncate">
                          {dl.recipient_summary}
                        </span>
                        {dl.last_http_status !== null && (
                          <span className="font-mono text-[10px] text-slate-400">
                            HTTP {dl.last_http_status}
                          </span>
                        )}
                      </div>
                      <div className="flex flex-wrap items-center gap-2 text-[10px] text-slate-400">
                        <span className="inline-flex items-center gap-1">
                          <Clock className="h-2.5 w-2.5" />
                          {new Date(dl.created_at).toLocaleString()}
                        </span>
                        <span>
                          Attempt {dl.attempt_count}/{dl.max_attempts}
                        </span>
                        {dl.status === 'failed' && dl.next_attempt_at && (
                          <span className="text-amber-700 dark:text-amber-300">
                            · Next retry:{' '}
                            {new Date(dl.next_attempt_at).toLocaleTimeString()}
                          </span>
                        )}
                        {dl.last_error && (
                          <button
                            type="button"
                            title={dl.last_error}
                            onClick={() => toggleExpandedError(dl.id)}
                            className="inline-flex items-center gap-0.5 text-rose-600 dark:text-rose-400 hover:underline max-w-xs"
                          >
                            <span className="truncate">· {dl.last_error}</span>
                            {errExpanded ? (
                              <ChevronUp className="h-3 w-3 shrink-0" />
                            ) : (
                              <ChevronDown className="h-3 w-3 shrink-0" />
                            )}
                          </button>
                        )}
                      </div>
                    </div>

                    {canRetry && (
                      <button
                        type="button"
                        disabled={retryingId === dl.id}
                        onClick={() => void handleRetry(dl.id)}
                        className="inline-flex items-center gap-1 rounded-md border border-[#C59B27]/60 bg-white dark:bg-[#2A323D] hover:bg-[#C59B27]/15 px-2.5 py-1 text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37] disabled:opacity-40 shrink-0"
                      >
                        <RotateCcw className="h-3 w-3" />
                        {retryingId === dl.id ? 'Retrying…' : 'Retry'}
                      </button>
                    )}
                  </div>

                  {dl.last_error && errExpanded && (
                    <pre className="whitespace-pre-wrap break-words rounded border border-rose-200 dark:border-rose-800/70 bg-rose-50/70 dark:bg-rose-950/30 p-2 font-mono text-[10px] text-rose-800 dark:text-rose-200">
                      {dl.last_error}
                    </pre>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
