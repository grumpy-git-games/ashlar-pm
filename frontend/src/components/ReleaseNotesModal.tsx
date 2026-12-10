import { useCallback, useEffect, useState } from 'react';
import { Check, Copy, Download, FileText, X } from 'lucide-react';
import { api, ApiError } from '../api';
import type { ReleaseNotesResponse, Sprint } from '../types';

interface ReleaseNotesModalProps {
  open: boolean;
  boardId: string;
  boardName: string;
  sprints: Sprint[];
  buildVersions: string[];
  onClose: () => void;
}

export function ReleaseNotesModal({
  open,
  boardId,
  boardName,
  sprints,
  buildVersions,
  onClose,
}: ReleaseNotesModalProps) {
  const [buildVersion, setBuildVersion] = useState('');
  const [sprintId, setSprintId] = useState('');
  const [notes, setNotes] = useState<ReleaseNotesResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);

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
        err instanceof ApiError ? err.message : 'Failed to generate release notes'
      );
    } finally {
      setLoading(false);
    }
  }, [boardId, buildVersion, sprintId]);

  useEffect(() => {
    if (!open) return;
    void loadNotes();
  }, [open, loadNotes]);

  if (!open) return null;

  async function handleCopy() {
    if (!notes) return;
    try {
      await navigator.clipboard.writeText(notes.markdown);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }

  function handleDownload() {
    if (!notes) return;
    const blob = new Blob([notes.markdown], { type: 'text/markdown;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    const suffix = buildVersion || sprintId || 'latest';
    a.href = url;
    a.download = `release-notes-${suffix}.md`;
    a.click();
    URL.revokeObjectURL(url);
  }

  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/55 p-4">
      <div className="w-full max-w-2xl max-h-[90vh] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] p-6 shadow-xl">
        <div className="flex items-center justify-between mb-4">
          <div className="flex items-center gap-2">
            <FileText className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              Release Notes — {boardName}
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

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 mb-4">
          <div>
            <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
              Build / Release Version
            </label>
            <select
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
            <label className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1">
              Sprint
            </label>
            <select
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
          <div className="mb-3 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300">
            {error}
          </div>
        )}

        {notes && (
          <div className="flex flex-wrap items-center gap-2 mb-3 text-[11px]">
            {notes.by_type && notes.by_type.length > 0 ? (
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
                  {notes.bugs.length} Bug {notes.bugs.length === 1 ? 'Fix' : 'Fixes'}
                </span>
                <span className="rounded-full bg-sky-100 dark:bg-sky-950/60 px-2.5 py-0.5 font-semibold text-sky-800 dark:text-sky-300">
                  {notes.tasks.length}{' '}
                  {notes.tasks.length === 1 ? 'Feature / Task' : 'Features & Tasks'}
                </span>
                {notes.deals.length > 0 && (
                  <span className="rounded-full bg-emerald-100 dark:bg-emerald-950/60 px-2.5 py-0.5 font-semibold text-emerald-800 dark:text-emerald-300">
                    {notes.deals.length} {notes.deals.length === 1 ? 'Deal' : 'Deals'}
                  </span>
                )}
              </>
            )}
          </div>
        )}

        <textarea
          readOnly
          rows={12}
          value={loading ? 'Generating release notes…' : (notes?.markdown ?? '')}
          className="w-full flex-1 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] p-3 font-mono text-xs text-slate-900 dark:text-slate-100 focus:outline-none"
        />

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
      </div>
    </div>
  );
}
