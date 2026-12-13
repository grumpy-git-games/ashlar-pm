import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Archive,
  Calendar,
  FileText,
  Loader2,
  Lock,
  MessageSquare,
  MessageSquareText,
  Pin,
  Search,
  User,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type {
  OrganizationItemType,
  Priority,
  SearchCommentHit,
  SearchItemHit,
  SearchMessageHit,
  SearchResponse,
  SearchScope,
} from '../types';
import { formatShortUpdated, isLocalOverdue } from '../utils/dateUtils';
import { resolveItemTypeMeta } from '../utils/itemMeta';
import { ModalCloseButton, ModalShell } from './ModalShell';

type FlattenedHit =
  | { kind: 'item'; hit: SearchItemHit }
  | { kind: 'comment'; hit: SearchCommentHit }
  | { kind: 'message'; hit: SearchMessageHit };

interface GlobalSearchModalProps {
  open: boolean;
  organizationId: string;
  userId: string;
  activeBoardId: string | null;
  activeBoardName: string | null;
  orgItemTypes: OrganizationItemType[];
  onClose: () => void;
  onSelectItem: (hit: SearchItemHit) => void;
  onSelectComment: (hit: SearchCommentHit) => void;
  onSelectMessage: (hit: SearchMessageHit) => void;
}

const PRIORITY_BADGE: Record<Priority, string> = {
  low: 'bg-slate-100 text-slate-700 dark:bg-slate-700/70 dark:text-slate-300',
  medium:
    'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300',
  high: 'bg-orange-100 text-orange-800 dark:bg-orange-950/60 dark:text-orange-300',
  critical: 'bg-red-100 text-red-800 dark:bg-red-950/70 dark:text-red-300',
};

const SCOPE_OPTIONS: { id: SearchScope; label: string }[] = [
  { id: 'all', label: 'All' },
  { id: 'items', label: 'Cards' },
  { id: 'comments', label: 'Comments' },
  { id: 'messages', label: 'Board Notes' },
];

export function GlobalSearchModal({
  open,
  organizationId,
  userId,
  activeBoardId,
  activeBoardName,
  orgItemTypes,
  onClose,
  onSelectItem,
  onSelectComment,
  onSelectMessage,
}: GlobalSearchModalProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const searchSeqRef = useRef(0);
  const itemRefs = useRef<Map<number, HTMLButtonElement>>(new Map());

  const [query, setQuery] = useState('');
  const [scope, setScope] = useState<SearchScope>('all');
  const [currentBoardOnly, setCurrentBoardOnly] = useState(false);
  const [includeArchived, setIncludeArchived] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [results, setResults] = useState<SearchResponse | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);

  // Reset ALL state on organization or user switch (prevents HR hit leakage across demo switches)
  useEffect(() => {
    searchSeqRef.current += 1;
    setQuery('');
    setResults(null);
    setError(null);
    setLoading(false);
    setActiveIndex(0);
    setScope('all');
    setCurrentBoardOnly(false);
    setIncludeArchived(false);
  }, [organizationId, userId]);

  useEffect(() => {
    if (!open) {
      searchSeqRef.current += 1;
      setLoading(false);
      setError(null);
      setResults(null);
      setActiveIndex(0);
      return;
    }
    const raf = window.requestAnimationFrame(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [open]);

  // If user no longer has an active board, uncheck currentBoardOnly
  useEffect(() => {
    if (!activeBoardId && currentBoardOnly) {
      setCurrentBoardOnly(false);
    }
  }, [activeBoardId, currentBoardOnly]);

  // Debounced search (200ms) with strict sequence guard
  useEffect(() => {
    if (!open) return;
    const trimmed = query.trim();
    if (trimmed.length < 2) {
      searchSeqRef.current += 1;
      setResults(null);
      setError(null);
      setLoading(false);
      setActiveIndex(0);
      return;
    }

    const seq = ++searchSeqRef.current;
    setLoading(true);
    setError(null);

    const timer = window.setTimeout(() => {
      void api
        .search({
          q: trimmed,
          scope,
          board_id:
            currentBoardOnly && activeBoardId ? activeBoardId : undefined,
          include_archived: includeArchived,
          limit: 20,
        })
        .then((res) => {
          if (searchSeqRef.current !== seq) return;
          setResults(res);
          setActiveIndex(0);
        })
        .catch((err) => {
          if (searchSeqRef.current !== seq) return;
          setResults(null);
          setError(
            err instanceof ApiError ? err.message : 'Search failed. Please retry.'
          );
        })
        .finally(() => {
          if (searchSeqRef.current === seq) {
            setLoading(false);
          }
        });
    }, 200);

    return () => {
      window.clearTimeout(timer);
    };
  }, [open, query, scope, currentBoardOnly, activeBoardId, includeArchived]);

  const flatHits = useMemo<FlattenedHit[]>(() => {
    if (!results) return [];
    const list: FlattenedHit[] = [];
    for (const hit of results.items) list.push({ kind: 'item', hit });
    for (const hit of results.comments) list.push({ kind: 'comment', hit });
    for (const hit of results.messages) list.push({ kind: 'message', hit });
    return list;
  }, [results]);

  // Keep activeIndex in bounds and scroll highlighted row into view
  useEffect(() => {
    if (flatHits.length === 0) {
      setActiveIndex(0);
      return;
    }
    if (activeIndex >= flatHits.length) {
      setActiveIndex(0);
      return;
    }
    const el = itemRefs.current.get(activeIndex);
    el?.scrollIntoView({ block: 'nearest' });
  }, [activeIndex, flatHits.length]);

  function activateHit(entry: FlattenedHit) {
    onClose();
    if (entry.kind === 'item') {
      onSelectItem(entry.hit);
    } else if (entry.kind === 'comment') {
      onSelectComment(entry.hit);
    } else {
      onSelectMessage(entry.hit);
    }
  }

  function handleKeyDown(e: React.KeyboardEvent) {
    if (flatHits.length === 0) return;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActiveIndex((prev) => (prev + 1) % flatHits.length);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActiveIndex((prev) => (prev - 1 + flatHits.length) % flatHits.length);
    } else if (e.key === 'Enter' && e.target === inputRef.current) {
      if (loading || results?.query !== query.trim()) return;
      const target = flatHits[activeIndex];
      if (target) {
        e.preventDefault();
        activateHit(target);
      }
    }
  }

  const trimmedQuery = query.trim();
  const itemStartIdx = 0;
  const commentStartIdx = results ? results.items.length : 0;
  const messageStartIdx = results
    ? results.items.length + results.comments.length
    : 0;

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      labelledBy="global-search-title"
      backdropClassName="fixed inset-0 z-50 flex items-start justify-center bg-slate-950/60 backdrop-blur-[1px] px-3 pt-12 sm:pt-20 pb-6 overflow-y-auto"
      panelClassName="w-full max-w-2xl rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-2xl overflow-hidden outline-none"
    >
      <div onKeyDown={handleKeyDown} className="flex flex-col">
        {/* Search Input Header */}
        <div className="flex items-center gap-2.5 border-b border-slate-200 dark:border-slate-700 px-4 py-3">
          <Search className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37] shrink-0" />
          <label htmlFor="global-search-input" id="global-search-title" className="sr-only">
            Global workspace search
          </label>
          <input
            ref={inputRef}
            id="global-search-input"
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search cards, comments, and board notes across accessible boards…"
            autoComplete="off"
            spellCheck={false}
            className="w-full bg-transparent text-sm text-slate-900 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none"
          />
          {loading && (
            <Loader2 className="h-4 w-4 animate-spin text-[#C59B27] dark:text-[#D4AF37] shrink-0" />
          )}
          <ModalCloseButton onClick={onClose} ariaLabel="Close search" />
        </div>

        {/* Scope Pills & Options */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200/80 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#232A33] px-4 py-2">
          <div
            role="tablist"
            aria-label="Search scope"
            className="flex flex-wrap items-center gap-1"
          >
            {SCOPE_OPTIONS.map((opt) => {
              const active = scope === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => setScope(opt.id)}
                  className={`rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                    active
                      ? 'bg-[#C59B27] dark:bg-[#D4AF37] text-slate-950 font-semibold'
                      : 'text-slate-600 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-[#1E242B]'
                  }`}
                >
                  {opt.label}
                </button>
              );
            })}
          </div>

          <div className="flex flex-wrap items-center gap-3 text-xs text-slate-600 dark:text-slate-300">
            {activeBoardId && (
              <label className="inline-flex items-center gap-1.5 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={currentBoardOnly}
                  onChange={(e) => setCurrentBoardOnly(e.target.checked)}
                  className="h-3.5 w-3.5 rounded accent-[#C59B27]"
                />
                <span className="truncate max-w-[160px]" title={activeBoardName ?? undefined}>
                  Current board only
                </span>
              </label>
            )}
            {(scope === 'all' || scope === 'items' || scope === 'comments') && (
              <label className="inline-flex items-center gap-1.5 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={includeArchived}
                  onChange={(e) => setIncludeArchived(e.target.checked)}
                  className="h-3.5 w-3.5 rounded accent-[#C59B27]"
                />
                <span>Archived</span>
              </label>
            )}
          </div>
        </div>

        {/* Results Body */}
        <div className="max-h-[60vh] overflow-y-auto p-2">
          {error && (
            <div
              role="alert"
              className="m-2 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
            >
              {error}
            </div>
          )}

          {!error && trimmedQuery.length < 2 && (
            <div className="px-4 py-10 text-center space-y-1.5">
              <p className="text-xs font-medium text-slate-600 dark:text-slate-300">
                Type at least 2 characters to search across your accessible boards.
              </p>
              <p className="text-[11px] text-slate-400 dark:text-slate-500">
                Supports full-text words, build versions (e.g. v0.9.1), contacts, card comments, and board notes.
              </p>
            </div>
          )}

          {!error && trimmedQuery.length >= 2 && !loading && results && flatHits.length === 0 && (
            <div className="px-4 py-10 text-center space-y-1">
              <p className="text-xs font-medium text-slate-700 dark:text-slate-200">
                No matches for &ldquo;{results.query}&rdquo;
              </p>
              <p className="text-[11px] text-slate-500 dark:text-slate-400">
                Try fewer words, switch scope to All, or disable &ldquo;Current board only&rdquo;.
              </p>
            </div>
          )}

          {results && flatHits.length > 0 && (
            <div className="space-y-3">
              {/* Cards Section */}
              {results.items.length > 0 && (
                <div>
                  <div className="flex items-center gap-1.5 px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    <FileText className="h-3 w-3 text-[#C59B27] dark:text-[#D4AF37]" />
                    <span>Cards ({results.items.length})</span>
                  </div>
                  <div className="space-y-1">
                    {results.items.map((item, offset) => {
                      const idx = itemStartIdx + offset;
                      const selected = idx === activeIndex;
                      const typeInfo = resolveItemTypeMeta(
                        item.item_type,
                        orgItemTypes
                      );
                      const TypeIcon = typeInfo.icon;
                      const overdue = isLocalOverdue(
                        item.due_date,
                        item.is_done_column,
                        null
                      );

                      return (
                        <button
                          key={`item:${item.id}`}
                          ref={(el) => {
                            if (el) itemRefs.current.set(idx, el);
                            else itemRefs.current.delete(idx);
                          }}
                          type="button"
                          onMouseEnter={() => setActiveIndex(idx)}
                          onFocus={() => setActiveIndex(idx)}
                          onClick={() => activateHit({ kind: 'item', hit: item })}
                          className={`w-full rounded-lg border px-3 py-2 text-left transition-colors ${
                            selected
                              ? 'border-[#C59B27] bg-[#C59B27]/10 dark:bg-[#D4AF37]/15'
                              : 'border-transparent hover:bg-slate-50 dark:hover:bg-[#1E242B]/70'
                          }`}
                        >
                          <div className="flex flex-wrap items-center gap-1.5 mb-1">
                            <span className="inline-flex items-center gap-1 rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300">
                              {item.board_visibility === 'restricted' && (
                                <Lock className="h-2.5 w-2.5 text-[#C59B27] dark:text-[#D4AF37]" />
                              )}
                              {item.board_name}
                            </span>
                            <span
                              className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${
                                item.is_done_column
                                  ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
                                  : 'bg-slate-100 text-slate-600 dark:bg-slate-700/70 dark:text-slate-300'
                              }`}
                            >
                              {item.column_name}
                            </span>
                            <span
                              className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${typeInfo.badgeClass}`}
                            >
                              <TypeIcon className="h-2.5 w-2.5" />
                              {typeInfo.label}
                            </span>
                            <span
                              className={`rounded px-1.5 py-0.5 text-[10px] font-semibold capitalize ${PRIORITY_BADGE[item.priority]}`}
                            >
                              {item.priority}
                            </span>
                            {item.archived_at && (
                              <span className="inline-flex items-center gap-0.5 rounded bg-slate-200 dark:bg-slate-700 px-1.5 py-0.5 text-[10px] text-slate-600 dark:text-slate-300">
                                <Archive className="h-2.5 w-2.5" />
                                Archived
                              </span>
                            )}
                          </div>
                          <div className="text-xs sm:text-sm font-semibold text-slate-900 dark:text-slate-100 truncate">
                            {item.title}
                          </div>
                          {item.snippet && item.snippet !== item.title && (
                            <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400 line-clamp-1">
                              {item.snippet}
                            </p>
                          )}
                          <div className="mt-1 flex flex-wrap items-center gap-2 text-[10px] text-slate-500 dark:text-slate-400">
                            {item.assignee_display_name && (
                              <span className="inline-flex items-center gap-1">
                                <User className="h-2.5 w-2.5" />
                                {item.assignee_display_name}
                              </span>
                            )}
                            {item.due_date && (
                              <span
                                className={`inline-flex items-center gap-1 font-mono ${
                                  overdue
                                    ? 'text-rose-700 dark:text-rose-400 font-semibold'
                                    : ''
                                }`}
                              >
                                <Calendar className="h-2.5 w-2.5" />
                                {item.due_date}
                              </span>
                            )}
                            <span className="ml-auto font-mono">
                              {formatShortUpdated(item.updated_at)}
                            </span>
                          </div>
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              {/* Comments Section */}
              {results.comments.length > 0 && (
                <div>
                  <div className="flex items-center gap-1.5 px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    <MessageSquare className="h-3 w-3 text-[#C59B27] dark:text-[#D4AF37]" />
                    <span>Comments ({results.comments.length})</span>
                  </div>
                  <div className="space-y-1">
                    {results.comments.map((comment, offset) => {
                      const idx = commentStartIdx + offset;
                      const selected = idx === activeIndex;
                      return (
                        <button
                          key={`comment:${comment.id}`}
                          ref={(el) => {
                            if (el) itemRefs.current.set(idx, el);
                            else itemRefs.current.delete(idx);
                          }}
                          type="button"
                          onMouseEnter={() => setActiveIndex(idx)}
                          onFocus={() => setActiveIndex(idx)}
                          onClick={() =>
                            activateHit({ kind: 'comment', hit: comment })
                          }
                          className={`w-full rounded-lg border px-3 py-2 text-left transition-colors ${
                            selected
                              ? 'border-[#C59B27] bg-[#C59B27]/10 dark:bg-[#D4AF37]/15'
                              : 'border-transparent hover:bg-slate-50 dark:hover:bg-[#1E242B]/70'
                          }`}
                        >
                          <div className="flex items-center justify-between gap-2 mb-0.5">
                            <div className="flex items-center gap-1.5 min-w-0">
                              <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300 shrink-0">
                                {comment.board_name}
                              </span>
                              <span className="text-xs font-semibold text-slate-900 dark:text-slate-100 truncate">
                                {comment.item_title}
                              </span>
                            </div>
                            <span className="text-[10px] text-slate-500 dark:text-slate-400 shrink-0">
                              {comment.author_display_name ?? 'Member'} ·{' '}
                              {formatShortUpdated(comment.created_at)}
                            </span>
                          </div>
                          <p className="text-[11px] text-slate-600 dark:text-slate-300 line-clamp-2">
                            {comment.snippet}
                          </p>
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              {/* Board Notes Section */}
              {results.messages.length > 0 && (
                <div>
                  <div className="flex items-center gap-1.5 px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    <MessageSquareText className="h-3 w-3 text-[#C59B27] dark:text-[#D4AF37]" />
                    <span>Board Notes ({results.messages.length})</span>
                  </div>
                  <div className="space-y-1">
                    {results.messages.map((msg, offset) => {
                      const idx = messageStartIdx + offset;
                      const selected = idx === activeIndex;
                      return (
                        <button
                          key={`msg:${msg.id}`}
                          ref={(el) => {
                            if (el) itemRefs.current.set(idx, el);
                            else itemRefs.current.delete(idx);
                          }}
                          type="button"
                          onMouseEnter={() => setActiveIndex(idx)}
                          onFocus={() => setActiveIndex(idx)}
                          onClick={() =>
                            activateHit({ kind: 'message', hit: msg })
                          }
                          className={`w-full rounded-lg border px-3 py-2 text-left transition-colors ${
                            selected
                              ? 'border-[#C59B27] bg-[#C59B27]/10 dark:bg-[#D4AF37]/15'
                              : 'border-transparent hover:bg-slate-50 dark:hover:bg-[#1E242B]/70'
                          }`}
                        >
                          <div className="flex items-center justify-between gap-2 mb-0.5">
                            <div className="flex items-center gap-1.5 min-w-0">
                              <span className="rounded bg-slate-100 dark:bg-[#1E242B] px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:text-slate-300 shrink-0">
                                {msg.board_name}
                              </span>
                              {msg.is_pinned && (
                                <Pin className="h-3 w-3 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
                              )}
                              <span className="text-xs font-semibold text-slate-900 dark:text-slate-100 truncate">
                                {msg.title ??
                                  (msg.parent_message_id
                                    ? 'Discussion Reply'
                                    : 'Board Note')}
                              </span>
                            </div>
                            <span className="text-[10px] text-slate-500 dark:text-slate-400 shrink-0">
                              {msg.author_display_name ?? 'Member'} ·{' '}
                              {formatShortUpdated(msg.created_at)}
                            </span>
                          </div>
                          <p className="text-[11px] text-slate-600 dark:text-slate-300 line-clamp-2">
                            {msg.snippet}
                          </p>
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
          )}
        </div>

        {/* Keyboard Hint Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#232A33] px-4 py-2 text-[11px] text-slate-500 dark:text-slate-400">
          <div className="flex items-center gap-3">
            <span className="inline-flex items-center gap-1">
              <kbd className="rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-1 py-0.5 font-mono text-[10px]">
                ↑↓
              </kbd>
              Navigate
            </span>
            <span className="inline-flex items-center gap-1">
              <kbd className="rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-1 py-0.5 font-mono text-[10px]">
                ↵
              </kbd>
              Open
            </span>
            <span className="inline-flex items-center gap-1">
              <kbd className="rounded border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-1 py-0.5 font-mono text-[10px]">
                Esc
              </kbd>
              Close
            </span>
          </div>
          {results && (
            <span className="font-mono text-[10px]">
              {results.total_hits}{' '}
              {results.total_hits === 1 ? 'result' : 'results'}
            </span>
          )}
        </div>
      </div>
    </ModalShell>
  );
}
