import { useCallback, useEffect, useState } from 'react';
import { Check, Code2, Copy, Download, Eye, FileText } from 'lucide-react';
import { api, ApiError } from '../api';
import type { ReleaseNotesResponse, Sprint } from '../types';
import { SafeMarkdown } from '../utils/safeMarkdown';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { useToast } from './ToastProvider';

interface ReleaseNotesModalProps {
  open: boolean;
  boardId: string;
  boardName: string;
  sprints: Sprint[];
  buildVersions: string[];
  onClose: () => void;
}

function sanitizeFilenameSlug(input: string): string {
  const slug = input
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 60);
  return slug || 'latest';
}

export function ReleaseNotesModal({
  open,
  boardId,
  boardName,
  sprints,
  buildVersions,
  onClose,
}: ReleaseNotesModalProps) {
  const { pushToast } = useToast();
  const [buildVersion, setBuildVersion] = useState('');
  const [sprintId, setSprintId] = useState('');
  const [viewMode, setViewMode] = useState<'raw' | 'preview'>('raw');
  const [notes, setNotes] = useState<ReleaseNotesResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Reset filters when switching boards
  useEffect(() => {
    setBuildVersion('');
    setSprintId('');
    setNotes(null);
    setError(null);
  }, [boardId]);

  const loadNotes = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const data = await api.getReleaseNotes(boardId, {
        build_version: buildVersion || undefined,
        sprint_id: sprintId || undefined,
      });
      setNotes(data);
    } catch (err) {
      setError(
        err instanceof ApiError
          ? err.message
          : 'Failed to generate release notes'
      );
    } finally {
      setLoading(false);
    }
  }, [boardId, buildVersion, sprintId]);

  useEffect(() => {
    if (!open) return;
    void loadNotes();
  }, [open, loadNotes]);

  async function handleCopy() {
    if (!notes) return;
    try {
      await navigator.clipboard.writeText(notes.markdown);
      setCopied(true);
      pushToast({ title: 'Release notes copied to clipboard', tone: 'success' });
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }

  function handleDownload() {
    if (!notes) return;
    const blob = new Blob([notes.markdown], {
      type: 'text/markdown;charset=utf-8',
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    const selectedSprint = sprintId
      ? sprints.find((s) => s.id === sprintId)
      : undefined;
    const rawSuffix =
      buildVersion || selectedSprint?.name || boardName || 'latest';
    const suffix = sanitizeFilenameSlug(rawSuffix);
    a.href = url;
    a.download = `release-notes-${suffix}.md`;
    a.click();
    URL.revokeObjectURL(url);
    pushToast({
      title: `Downloaded release-notes-${suffix}.md`,
      tone: 'success',
    });
  }

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      labelledBy="release-notes-title"
      panelClassName="w-full max-w-2xl h-[min(82vh,720px)] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] p-5 sm:p-6 shadow-xl overflow-hidden outline-none"
    >
      <div className="shrink-0 flex items-center justify-between mb-4">
        <div className="flex items-center gap-2 min-w-0">
          <FileText className="h-4 w-4 shrink-0 text-[#C59B27] dark:text-[#D4AF37]" />
          <h2
            id="release-notes-title"
            className="text-base font-semibold text-slate-900 dark:text-slate-100 truncate"
          >
            Release Notes — {boardName}
          </h2>
        </div>
        <ModalCloseButton onClick={onClose} />
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 mb-4">
        <div>
          <label
            htmlFor="rn-build-version"
            className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
          >
            Build / Release Version
          </label>
          <select
            id="rn-build-version"
            value={buildVersion}
            onChange={(e) => setBuildVersion(e.target.value)}
            className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs font-mono text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
          >
            <option value="">All builds</option>
            {buildVersions.map((bv) => (
              <option key={bv} value={bv}>
                {bv}
              </option>
            ))}
          </select>
        </div>

        <div>
          <label
            htmlFor="rn-sprint"
            className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
          >
            Sprint
          </label>
          <select
            id="rn-sprint"
            value={sprintId}
            onChange={(e) => setSprintId(e.target.value)}
            className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
          >
            <option value="">All sprints</option>
            {sprints.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name} ({s.status})
              </option>
            ))}
          </select>
        </div>
      </div>

      {error && (
        <div
          role="alert"
          className="mb-3 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
        >
          {error}
        </div>
      )}

      <div className="flex flex-wrap items-center justify-between gap-2 mb-3">
        <div className="flex flex-wrap items-center gap-2 text-[11px]">
          {notes &&
            (notes.by_type && notes.by_type.length > 0 ? (
              notes.by_type.map((group) => (
                <span
                  key={group.item_type}
                  className="rounded-full bg-slate-100 dark:bg-[#1E242B] border border-slate-200 dark:border-slate-700 px-2.5 py-0.5 font-semibold text-slate-700 dark:text-slate-200"
                >
                  {group.items.length} {group.label}
                </span>
              ))
            ) : (
              <>
                <span className="rounded-full bg-rose-100 dark:bg-rose-950/60 px-2.5 py-0.5 font-semibold text-rose-800 dark:text-rose-300">
                  {notes.bugs.length} Bug{' '}
                  {notes.bugs.length === 1 ? 'Fix' : 'Fixes'}
                </span>
                <span className="rounded-full bg-sky-100 dark:bg-sky-950/60 px-2.5 py-0.5 font-semibold text-sky-800 dark:text-sky-300">
                  {notes.tasks.length}{' '}
                  {notes.tasks.length === 1
                    ? 'Feature / Task'
                    : 'Features & Tasks'}
                </span>
                {notes.deals.length > 0 && (
                  <span className="rounded-full bg-emerald-100 dark:bg-emerald-950/60 px-2.5 py-0.5 font-semibold text-emerald-800 dark:text-emerald-300">
                    {notes.deals.length}{' '}
                    {notes.deals.length === 1 ? 'Deal' : 'Deals'}
                  </span>
                )}
              </>
            ))}
        </div>

        <div className="inline-flex rounded-lg bg-slate-100 dark:bg-[#1E242B] p-0.5 text-[11px]">
          <button
            type="button"
            onClick={() => setViewMode('raw')}
            className={`inline-flex items-center gap-1 rounded-md px-2 py-1 font-medium transition-colors ${
              viewMode === 'raw'
                ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                : 'text-slate-500 dark:text-slate-400'
            }`}
          >
            <Code2 className="h-3 w-3" />
            Raw
          </button>
          <button
            type="button"
            onClick={() => setViewMode('preview')}
            className={`inline-flex items-center gap-1 rounded-md px-2 py-1 font-medium transition-colors ${
              viewMode === 'preview'
                ? 'bg-white dark:bg-[#2A323D] text-slate-900 dark:text-slate-100 shadow-sm'
                : 'text-slate-500 dark:text-slate-400'
            }`}
          >
            <Eye className="h-3 w-3" />
            Preview
          </button>
        </div>
      </div>

      {viewMode === 'preview' ? (
        <div className="w-full flex-1 min-h-[240px] max-h-[50vh] overflow-y-auto rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-4">
          {loading ? (
            <p className="text-xs text-slate-400">Generating release notes…</p>
          ) : (
            <SafeMarkdown text={notes?.markdown ?? ''} />
          )}
        </div>
      ) : (
        <textarea
          readOnly
          aria-label="Release notes Markdown"
          rows={12}
          value={loading ? 'Generating release notes…' : (notes?.markdown ?? '')}
          className="w-full flex-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3 font-mono text-xs text-slate-900 dark:text-slate-100 focus:outline-none"
        />
      )}

      <div className="mt-4 flex justify-end gap-2">
        <button
          type="button"
          disabled={!notes}
          onClick={handleDownload}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-600 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-[#1E242B] disabled:opacity-50"
        >
          <Download className="h-3.5 w-3.5" />
          Download .md
        </button>
        <button
          type="button"
          disabled={!notes}
          onClick={() => void handleCopy()}
          className="inline-flex items-center gap-1.5 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3.5 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-50"
        >
          {copied ? (
            <>
              <Check className="h-3.5 w-3.5" /> Copied
            </>
          ) : (
            <>
              <Copy className="h-3.5 w-3.5" /> Copy Markdown
            </>
          )}
        </button>
      </div>
    </ModalShell>
  );
}
