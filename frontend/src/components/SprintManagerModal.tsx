import { useEffect, useState } from 'react';
import { Calendar, CheckCircle2, Play, Plus } from 'lucide-react';
import { api, ApiError } from '../api';
import type { Sprint, SprintStatus } from '../types';
import { ConfirmAction } from './ConfirmAction';
import { ModalCloseButton, ModalShell } from './ModalShell';
import { useToast } from './ToastProvider';

interface SprintManagerModalProps {
  open: boolean;
  boardId: string;
  sprints: Sprint[];
  onClose: () => void;
  onChanged: (selectedSprintId?: string) => Promise<void>;
}

function defaultDateRange(): { start: string; end: string } {
  const now = new Date();
  const end = new Date(now);
  end.setDate(end.getDate() + 13);
  const fmt = (d: Date) => {
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, '0');
    const day = String(d.getDate()).padStart(2, '0');
    return `${y}-${m}-${day}`;
  };
  return { start: fmt(now), end: fmt(end) };
}

const STATUS_BADGE: Record<SprintStatus, string> = {
  active:
    'bg-[#C59B27]/20 text-[#8c6b12] dark:bg-[#D4AF37]/20 dark:text-[#D4AF37]',
  planned: 'bg-sky-100 text-sky-800 dark:bg-sky-950/60 dark:text-sky-300',
  completed:
    'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300',
};

export function SprintManagerModal({
  open,
  boardId,
  sprints,
  onClose,
  onChanged,
}: SprintManagerModalProps) {
  const { pushToast } = useToast();
  const defaults = defaultDateRange();
  const [name, setName] = useState('');
  const [goal, setGoal] = useState('');
  const [startDate, setStartDate] = useState(defaults.start);
  const [endDate, setEndDate] = useState(defaults.end);
  const [status, setStatus] = useState<SprintStatus>('planned');
  const [creating, setCreating] = useState(false);
  const [updatingSprintId, setUpdatingSprintId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Reset form & error whenever modal opens or board changes
  useEffect(() => {
    if (!open) return;
    const nextRange = defaultDateRange();
    setName('');
    setGoal('');
    setStartDate(nextRange.start);
    setEndDate(nextRange.end);
    setStatus('planned');
    setError(null);
  }, [open, boardId]);

  async function handleCreate(e: React.FormEvent) {
    e.preventDefault();
    if (!name.trim()) return;
    if (endDate < startDate) {
      setError('End date must be on or after the start date.');
      return;
    }
    setCreating(true);
    setError(null);
    try {
      const created = await api.createSprint(boardId, {
        name: name.trim(),
        goal: goal.trim() || undefined,
        status,
        start_date: startDate,
        end_date: endDate,
      });
      setName('');
      setGoal('');
      setStatus('planned');
      await onChanged(created.id);
      pushToast({ title: `Created sprint "${created.name}"`, tone: 'success' });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to create sprint'
      );
    } finally {
      setCreating(false);
    }
  }

  async function handleStatusChange(
    sprint: Sprint,
    nextStatus: SprintStatus
  ) {
    setUpdatingSprintId(sprint.id);
    setError(null);
    try {
      await api.updateSprint(sprint.id, { status: nextStatus });
      await onChanged(sprint.id);
      pushToast({
        title:
          nextStatus === 'active'
            ? `Activated "${sprint.name}"`
            : `Completed "${sprint.name}"`,
        tone: 'success',
      });
    } catch (err) {
      setError(
        err instanceof ApiError ? err.message : 'Failed to update sprint'
      );
    } finally {
      setUpdatingSprintId(null);
    }
  }

  return (
    <ModalShell
      open={open}
      onRequestClose={onClose}
      labelledBy="sprint-manager-title"
      panelClassName="w-full max-w-xl h-[min(82vh,680px)] flex flex-col rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] shadow-xl overflow-hidden outline-none"
    >
      <div className="shrink-0 flex items-center justify-between border-b border-slate-200 dark:border-slate-700 px-5 sm:px-6 py-4">
        <div className="flex items-center gap-2">
          <Calendar className="h-4 w-4 text-[#C59B27] dark:text-[#D4AF37]" />
          <h2
            id="sprint-manager-title"
            className="text-base font-semibold text-slate-900 dark:text-slate-100"
          >
            Manage Sprints
          </h2>
        </div>
        <ModalCloseButton onClick={onClose} />
      </div>

      <div className="flex-1 overflow-y-auto px-5 sm:px-6 py-4">

      {error && (
        <div
          role="alert"
          className="mb-4 rounded-lg border border-red-300 dark:border-red-800 bg-red-50 dark:bg-red-950/40 px-3 py-2 text-xs text-red-700 dark:text-red-300"
        >
          {error}
        </div>
      )}

      <div className="space-y-2 mb-6">
        <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
          Board Sprints
        </h3>
        {sprints.length === 0 ? (
          <p className="rounded-lg border border-dashed border-slate-200 dark:border-slate-700 py-4 text-center text-xs text-slate-500 dark:text-slate-400">
            No sprints yet. Create one below to track burndown.
          </p>
        ) : (
          <div className="space-y-2">
            {sprints.map((sprint) => {
              const rowBusy = updatingSprintId === sprint.id;
              return (
                <div
                  key={sprint.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 dark:border-slate-700 bg-[#F8F9FA] dark:bg-[#1E242B] px-3 py-2.5"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="text-xs font-semibold text-slate-900 dark:text-slate-100 truncate">
                        {sprint.name}
                      </span>
                      <span
                        className={`rounded-full px-2 py-0.5 text-[10px] font-semibold capitalize ${STATUS_BADGE[sprint.status]}`}
                      >
                        {sprint.status}
                      </span>
                    </div>
                    <p className="text-[11px] font-mono text-slate-500 dark:text-slate-400 mt-0.5">
                      {sprint.start_date} → {sprint.end_date}
                    </p>
                    {sprint.goal && (
                      <p className="text-[11px] text-slate-500 dark:text-slate-400 truncate mt-0.5">
                        {sprint.goal}
                      </p>
                    )}
                  </div>

                  <div className="flex items-center gap-1.5">
                    {sprint.status === 'planned' && (
                      <button
                        type="button"
                        disabled={Boolean(updatingSprintId)}
                        onClick={() => void handleStatusChange(sprint, 'active')}
                        className="inline-flex items-center gap-1 rounded-md border border-[#C59B27]/60 px-2 py-1 text-[11px] font-semibold text-[#8c6b12] dark:text-[#D4AF37] hover:bg-[#C59B27]/15 disabled:opacity-50"
                      >
                        <Play className="h-3 w-3" />
                        {rowBusy ? 'Activating…' : 'Activate'}
                      </button>
                    )}
                    {sprint.status === 'active' && (
                      <ConfirmAction
                        compact
                        tone="warning"
                        busy={rowBusy}
                        disabled={Boolean(updatingSprintId) && !rowBusy}
                        confirmMessage="Mark sprint completed?"
                        confirmLabel="Complete"
                        onConfirm={() =>
                          handleStatusChange(sprint, 'completed')
                        }
                        triggerClassName="inline-flex items-center gap-1 rounded-md border border-emerald-500/50 px-2 py-1 text-[11px] font-semibold text-emerald-700 dark:text-emerald-400 hover:bg-emerald-500/10 disabled:opacity-50"
                        triggerLabel={
                          <>
                            <CheckCircle2 className="h-3 w-3" />
                            Complete
                          </>
                        }
                      />
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      <form
        onSubmit={handleCreate}
        className="space-y-3 border-t border-slate-200 dark:border-slate-700 pt-4"
      >
        <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
          New Sprint
        </h3>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div className="sm:col-span-2">
            <label
              htmlFor="sprint-name"
              className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
            >
              Name
            </label>
            <input
              id="sprint-name"
              type="text"
              required
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Sprint 5 — Beta Polish"
              className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
            />
          </div>

          <div>
            <label
              htmlFor="sprint-status"
              className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
            >
              Initial Status
            </label>
            <select
              id="sprint-status"
              value={status}
              onChange={(e) => setStatus(e.target.value as SprintStatus)}
              className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
            >
              <option value="planned">Planned</option>
              <option value="active">Active</option>
            </select>
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <div>
            <label
              htmlFor="sprint-start-date"
              className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
            >
              Start Date
            </label>
            <input
              id="sprint-start-date"
              type="date"
              required
              value={startDate}
              onChange={(e) => {
                const nextStart = e.target.value;
                setStartDate(nextStart);
                if (endDate && nextStart && endDate < nextStart) {
                  setEndDate(nextStart);
                }
              }}
              className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
            />
          </div>
          <div>
            <label
              htmlFor="sprint-end-date"
              className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
            >
              End Date
            </label>
            <input
              id="sprint-end-date"
              type="date"
              required
              min={startDate}
              value={endDate}
              onChange={(e) => setEndDate(e.target.value)}
              className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-2.5 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
            />
          </div>
        </div>

        <div>
          <label
            htmlFor="sprint-goal"
            className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
          >
            Sprint Goal (optional)
          </label>
          <input
            id="sprint-goal"
            type="text"
            value={goal}
            onChange={(e) => setGoal(e.target.value)}
            placeholder="Lock vertical slice build for publisher showcase"
            className="w-full rounded-lg border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-[#C59B27] focus:outline-none"
          />
        </div>

        <div className="flex justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg px-3 py-1.5 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-[#1E242B]"
          >
            Close
          </button>
          <button
            type="submit"
            disabled={creating}
            className="inline-flex items-center gap-1 rounded-lg bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] px-3.5 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-60"
          >
            <Plus className="h-3.5 w-3.5" />
            {creating ? 'Creating…' : 'Create Sprint'}
          </button>
        </div>
      </form>
      </div>
    </ModalShell>
  );
}
