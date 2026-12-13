import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  ArrowUpRight,
  Inbox,
  Link2,
  Plus,
  Search,
  Trash2,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  Board,
  FeedbackEntry,
  FeedbackStatus,
  Item,
  ItemType,
  OrganizationItemType,
} from '../types';
import { resolveItemTypeMeta } from '../utils/itemMeta';
import { ConfirmAction } from './ConfirmAction';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { useToast } from './ToastProvider';

interface TriageDrawerProps {
  open: boolean;
  boardId: string;
  board?: Board | null;
  items: Item[];
  itemTypes?: OrganizationItemType[];
  onClose: () => void;
  onOpenItem?: (item: Item) => void;
  onMutated: () => Promise<void>;
}

export function TriageDrawer({
  open,
  boardId,
  board,
  items,
  itemTypes = [],
  onClose,
  onOpenItem,
  onMutated,
}: TriageDrawerProps) {
  const { pushToast } = useToast();
  const [statusTab, setStatusTab] = useState<FeedbackStatus>('untriaged');
  const [entries, setEntries] = useState<FeedbackEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const [showCreateForm, setShowCreateForm] = useState(false);
  const [source, setSource] = useState('playtest');
  const [reporterLabel, setReporterLabel] = useState('');
  const [summary, setSummary] = useState('');
  const [details, setDetails] = useState('');
  const [creating, setCreating] = useState(false);

  const [linkingEntryId, setLinkingEntryId] = useState<string | null>(null);
  const [cardQuery, setCardQuery] = useState('');

  // Reset all draft & entry state when switching boards to prevent cross-board leakage
  useEffect(() => {
    setEntries([]);
    setLinkingEntryId(null);
    setCardQuery('');
    setShowCreateForm(false);
    setReporterLabel('');
    setSummary('');
    setDetails('');
    setError(null);
  }, [boardId]);

  const loadEntries = useCallback(
    async (overrideStatus?: FeedbackStatus) => {
      const targetStatus = overrideStatus ?? statusTab;
      setLoading(true);
      setError(null);
      try {
        const data = await api.listFeedback(boardId, targetStatus);
        setEntries(data);
      } catch (err) {
        setError(
          err instanceof ApiError
            ? err.message
            : 'Failed to load feedback queue'
        );
      } finally {
        setLoading(false);
      }
    },
    [boardId, statusTab]
  );

  useEffect(() => {
    if (!open) return;
    void loadEntries();
  }, [open, loadEntries]);

  const itemsById = useMemo(() => {
    const map = new Map<string, Item>();
    for (const item of items) {
      map.set(item.id, item);
    }
    return map;
  }, [items]);

  // Derive promotion types dynamically from board's allowed/default card types
  const promotionTypeSlugs = useMemo<ItemType[]>(() => {
    const allowed =
      board?.allowed_item_types && board.allowed_item_types.length > 0
        ? board.allowed_item_types
        : itemTypes.length > 0
          ? itemTypes.map((t) => t.slug)
          : ['bug', 'task'];

    const ordered: string[] = [];
    if (board?.default_item_type && allowed.includes(board.default_item_type)) {
      ordered.push(board.default_item_type);
    }
    for (const slug of allowed) {
      if (!ordered.includes(slug)) {
        ordered.push(slug);
      }
    }
    return ordered.slice(0, 4);
  }, [board?.allowed_item_types, board?.default_item_type, itemTypes]);

  // Exclude archived items from Link Existing and track total count for truncation hint
  const { linkableItems, totalLinkableMatches } = useMemo(() => {
    const activeItems = items.filter((item) => !item.archived_at);
    const q = cardQuery.trim().toLowerCase();
    const matched = q
      ? activeItems.filter(
          (item) =>
            item.title.toLowerCase().includes(q) ||
            item.item_type.toLowerCase().includes(q) ||
            (item.build_version ?? '').toLowerCase().includes(q)
        )
      : activeItems;
    return {
      linkableItems: matched.slice(0, 8),
      totalLinkableMatches: matched.length,
    };
  }, [items, cardQuery]);

  async function handleCreate(e: React.FormEvent) {
    e.preventDefault();
    if (!summary.trim()) return;
    setCreating(true);
    setError(null);
    try {
      await api.createFeedback(boardId, {
        source,
        reporter_label: reporterLabel.trim() || undefined,
        summary: summary.trim(),
        details: details.trim() || undefined,
      });
      setSummary('');
      setDetails('');
      setReporterLabel('');
      setShowCreateForm(false);
      setStatusTab('untriaged');
      await Promise.all([loadEntries('untriaged'), onMutated()]);
      pushToast({ title: 'Feedback report added to queue', tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to log feedback'
      );
    } finally {
      setCreating(false);
    }
  }

  async function handlePromote(feedbackId: string, itemType: ItemType) {
    setBusyId(feedbackId);
    setError(null);
    try {
      const res = await api.promoteFeedback(feedbackId, { item_type: itemType });
      await Promise.all([loadEntries(), onMutated()]);
      const meta = resolveItemTypeMeta(itemType, itemTypes);
      const createdItem = res.item;
      pushToast({
        title: `Promoted to ${meta.label}`,
        description: createdItem?.title,
        tone: 'success',
        action:
          createdItem && onOpenItem
            ? {
                label: 'Open Card',
                onClick: () => {
                  onClose();
                  onOpenItem(createdItem);
                },
              }
            : undefined,
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to promote feedback'
      );
    } finally {
      setBusyId(null);
    }
  }

  async function handleLink(feedbackId: string, itemId: string) {
    setBusyId(feedbackId);
    setError(null);
    try {
      await api.linkFeedback(feedbackId, itemId);
      setLinkingEntryId(null);
      setCardQuery('');
      await Promise.all([loadEntries(), onMutated()]);
      const target = itemsById.get(itemId);
      pushToast({
        title: 'Feedback linked to card',
        description: target?.title,
        tone: 'success',
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to link feedback'
      );
    } finally {
      setBusyId(null);
    }
  }

  async function handleDismiss(feedbackId: string) {
    setBusyId(feedbackId);
    setError(null);
    try {
      await api.dismissFeedback(feedbackId);
      await Promise.all([loadEntries(), onMutated()]);
      pushToast({ title: 'Feedback dismissed', tone: 'info' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to dismiss feedback'
      );
    } finally {
      setBusyId(null);
    }
  }

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      variant="drawer"
      labelledBy="triage-drawer-title"
      panelClassName="flex h-full w-full max-w-lg flex-col border-l border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] shadow-2xl outline-none"
    >
      <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] px-5 py-4">
        <div className="flex items-center gap-2.5">
          <Inbox className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
          <div>
            <h2
              id="triage-drawer-title"
              className="text-sm font-semibold text-slate-900 dark:text-slate-100"
            >
              Feedback Triage Queue
            </h2>
            <p className="text-[11px] text-slate-500 dark:text-slate-400">
              Promote raw reports into cards or collate duplicates
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setShowCreateForm((prev) => !prev)}
            className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-2.5 py-1.5 text-xs font-semibold text-slate-950 transition-colors"
          >
            <Plus className="h-3.5 w-3.5" />
            Log Report
          </button>
          <ModalCloseButton onClick={onClose} />
        </div>
      </div>

      <div className="border-b border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] px-5 py-2.5">
        <div className="grid grid-cols-3 gap-1 rounded-lg bg-slate-100 dark:bg-[#1E242B] p-1">
          {(['untriaged', 'linked', 'dismissed'] as const).map((tab) => (
            <button
              key={tab}
              type="button"
              onClick={() => {
                setStatusTab(tab);
                setLinkingEntryId(null);
              }}
              className={`rounded-md py-1 text-xs font-medium capitalize transition-colors ${
                statusTab === tab
                  ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'
              }`}
            >
              {tab}
            </button>
          ))}
        </div>
      </div>

      {error && (
        <div
          role="alert"
          className="mx-4 mt-3 rounded-lg border border-red-300 dark:border-red-700/70 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
        >
          {error}
        </div>
      )}

      <div className="flex-1 overflow-y-auto p-4 space-y-3">
        {showCreateForm && (
          <form
            onSubmit={handleCreate}
            className="rounded-xl border border-[#C59B27]/50 bg-white dark:bg-[#2A323D] p-4 shadow-sm space-y-3"
          >
            <div className="flex items-center justify-between">
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-700 dark:text-slate-200">
                Log Feedback Report
              </h3>
              <button
                type="button"
                onClick={() => setShowCreateForm(false)}
                className="text-xs text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
              >
                Cancel
              </button>
            </div>

            <div className="grid grid-cols-2 gap-2.5">
              <div>
                <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
                  Source
                </label>
                <select
                  value={source}
                  onChange={(e) => setSource(e.target.value)}
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100"
                >
                  <option value="playtest">Playtest</option>
                  <option value="discord">Discord</option>
                  <option value="email">Email</option>
                  <option value="internal">Internal</option>
                </select>
              </div>

              <div>
                <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
                  Reporter (optional)
                </label>
                <input
                  type="text"
                  value={reporterLabel}
                  onChange={(e) => setReporterLabel(e.target.value)}
                  placeholder="@player42"
                  className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100"
                />
              </div>
            </div>

            <div>
              <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
                Summary
              </label>
              <input
                type="text"
                required
                value={summary}
                onChange={(e) => setSummary(e.target.value)}
                placeholder="Inventory scroll freezes on ultrawide monitors"
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100"
              />
            </div>

            <div>
              <label className="block text-[11px] font-medium text-slate-600 dark:text-slate-300 mb-1">
                Details (optional)
              </label>
              <textarea
                rows={2}
                value={details}
                onChange={(e) => setDetails(e.target.value)}
                placeholder="Raw quote, log snippet, or reproduction notes…"
                className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100"
              />
            </div>

            <div className="flex justify-end">
              <button
                type="submit"
                disabled={creating}
                className="rounded-lg bg-[#C59B27] dark:bg-[#D4AF37] px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
              >
                {creating ? 'Saving…' : 'Add to Queue'}
              </button>
            </div>
          </form>
        )}

        {loading ? (
          <p className="py-8 text-center text-xs text-slate-500 dark:text-slate-400">
            Loading reports…
          </p>
        ) : entries.length === 0 ? (
          <div className="rounded-xl border border-dashed border-slate-300 dark:border-slate-700 p-8 text-center">
            <p className="text-sm font-medium text-slate-700 dark:text-slate-200 mb-1">
              No {statusTab} feedback
            </p>
            <p className="text-xs text-slate-500 dark:text-slate-400">
              {statusTab === 'untriaged'
                ? 'Inbox is clear. Log a new report to start triaging.'
                : `Reports marked as ${statusTab} will appear here.`}
            </p>
          </div>
        ) : (
          entries.map((entry) => {
            const linkedCard = entry.linked_item_id
              ? itemsById.get(entry.linked_item_id)
              : undefined;
            const isBusy = busyId === entry.id;
            const isLinking = linkingEntryId === entry.id;

            return (
              <article
                key={entry.id}
                className="rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#2A323D] p-4 shadow-sm"
              >
                <div className="flex items-center justify-between gap-2 mb-1.5">
                  <div className="flex items-center gap-1.5">
                    <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-slate-600 dark:text-slate-300">
                      {entry.source}
                    </span>
                    {entry.reporter_label && (
                      <span className="text-[11px] font-medium text-slate-500 dark:text-slate-400">
                        {entry.reporter_label}
                      </span>
                    )}
                  </div>
                  <span className="text-[10px] text-slate-400">
                    {new Date(entry.created_at).toLocaleDateString()}
                  </span>
                </div>

                <h3 className="text-sm font-medium text-slate-900 dark:text-slate-100 leading-snug mb-1 break-words">
                  {entry.summary}
                </h3>
                {entry.details && (
                  <p className="text-xs text-slate-600 dark:text-slate-300 mb-3 whitespace-pre-wrap break-words">
                    {entry.details}
                  </p>
                )}

                {entry.status === 'untriaged' && (
                  <div className="space-y-2.5 pt-2 border-t border-slate-100 dark:border-slate-700/70">
                    <div className="flex flex-wrap items-center gap-1.5">
                      {promotionTypeSlugs.map((slug) => {
                        const meta = resolveItemTypeMeta(slug, itemTypes);
                        const TypeIcon = meta.icon;
                        return (
                          <button
                            key={slug}
                            type="button"
                            disabled={isBusy}
                            onClick={() => void handlePromote(entry.id, slug)}
                            className={`inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] font-semibold transition-colors disabled:opacity-50 ${meta.badgeClass}`}
                          >
                            <TypeIcon className="h-3 w-3 shrink-0" />
                            Promote {meta.label}
                          </button>
                        );
                      })}
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => {
                          setLinkingEntryId(isLinking ? null : entry.id);
                          setCardQuery('');
                        }}
                        className="inline-flex items-center gap-1 rounded-md bg-[#C59B27]/15 hover:bg-[#C59B27]/25 text-[#8c6b12] dark:text-[#D4AF37] px-2 py-1 text-[11px] font-semibold transition-colors disabled:opacity-50"
                      >
                        <Link2 className="h-3 w-3" />
                        Link Existing
                      </button>
                      <span className="ml-auto">
                        <ConfirmAction
                          compact
                          busy={isBusy}
                          confirmLabel="Dismiss"
                          onConfirm={() => handleDismiss(entry.id)}
                          triggerClassName="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-800 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-slate-200 disabled:opacity-50"
                          triggerLabel={
                            <>
                              <Trash2 className="h-3 w-3" />
                              Dismiss
                            </>
                          }
                        />
                      </span>
                    </div>

                    {isLinking && (
                      <div className="rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-2.5 space-y-2">
                        <div className="relative">
                          <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-400" />
                          <input
                            type="text"
                            autoFocus
                            value={cardQuery}
                            onChange={(e) => setCardQuery(e.target.value)}
                            placeholder="Search active board cards to collate onto…"
                            className="w-full rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#2A323D] pl-8 pr-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
                          />
                        </div>

                        <div className="max-h-40 overflow-y-auto space-y-1">
                          {linkableItems.length === 0 ? (
                            <p className="py-2 text-center text-[11px] text-slate-400">
                              No matching active cards on this board.
                            </p>
                          ) : (
                            linkableItems.map((card) => (
                              <button
                                key={card.id}
                                type="button"
                                disabled={isBusy}
                                onClick={() => void handleLink(entry.id, card.id)}
                                className="flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-xs hover:bg-slate-200/70 dark:hover:bg-[#2A323D] transition-colors"
                              >
                                <span className="truncate font-medium text-slate-800 dark:text-slate-200">
                                  {card.title}
                                </span>
                                <span className="shrink-0 rounded-full bg-[#C59B27]/15 px-1.5 py-0.5 text-[10px] font-semibold text-[#8c6b12] dark:text-[#D4AF37]">
                                  ×{card.feedback_count}
                                </span>
                              </button>
                            ))
                          )}
                        </div>
                        {totalLinkableMatches > linkableItems.length && (
                          <p className="text-[10px] text-slate-400 text-right">
                            Showing {linkableItems.length} of{' '}
                            {totalLinkableMatches} cards — refine search to filter
                          </p>
                        )}
                      </div>
                    )}
                  </div>
                )}

                {entry.status === 'linked' && (
                  <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-slate-100 dark:border-slate-700/70">
                    <span className="text-[11px] text-slate-600 dark:text-slate-300 truncate min-w-0">
                      Linked to:{' '}
                      {linkedCard && onOpenItem ? (
                        <button
                          type="button"
                          onClick={() => {
                            onClose();
                            onOpenItem(linkedCard);
                          }}
                          className="inline-flex items-center gap-0.5 font-semibold text-[#8c6b12] dark:text-[#D4AF37] hover:underline"
                        >
                          <span className="truncate">{linkedCard.title}</span>
                          <ArrowUpRight className="h-3 w-3 shrink-0" />
                        </button>
                      ) : (
                        <strong className="font-semibold text-slate-900 dark:text-slate-100">
                          {linkedCard ? linkedCard.title : 'Archived or deleted card'}
                        </strong>
                      )}
                    </span>
                    <ConfirmAction
                      compact
                      busy={isBusy}
                      confirmLabel="Unlink & Dismiss"
                      onConfirm={() => handleDismiss(entry.id)}
                      triggerClassName="shrink-0 rounded-md px-2 py-1 text-[11px] font-medium text-slate-500 hover:bg-slate-100 hover:text-red-600 dark:text-slate-400 dark:hover:bg-[#1E242B] dark:hover:text-red-400 disabled:opacity-50"
                      triggerLabel="Unlink & Dismiss"
                    />
                  </div>
                )}
              </article>
            );
          })
        )}
      </div>
    </ModalShell>
  );
}
