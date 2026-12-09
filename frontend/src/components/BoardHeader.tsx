import { useMemo } from 'react';
import { Activity } from 'lucide-react';
import type { BoardStateResponse } from '../types';

interface BoardHeaderProps {
  boardState: BoardStateResponse;
  toggling: boolean;
  onToggleGamification: (enabled: boolean) => Promise<void>;
}

export function BoardHeader({
  boardState,
  toggling,
  onToggleGamification,
}: BoardHeaderProps) {
  const { board, columns, items, untriaged_feedback_count, total_feedback_count } =
    boardState;

  const { doneCount, totalItems, milestonePct, triagedCount, triagePct } =
    useMemo(() => {
      const doneColIds = new Set(
        columns.filter((c) => c.is_done_column).map((c) => c.id)
      );
      const total = items.length;
      const done = items.filter((i) => doneColIds.has(i.column_id)).length;
      const mPct = total === 0 ? 0 : Math.round((done / total) * 100);

      const triaged = Math.max(0, total_feedback_count - untriaged_feedback_count);
      const tPct =
        total_feedback_count === 0
          ? 100
          : Math.round((triaged / total_feedback_count) * 100);

      return {
        doneCount: done,
        totalItems: total,
        milestonePct: mPct,
        triagedCount: triaged,
        triagePct: tPct,
      };
    }, [columns, items, untriaged_feedback_count, total_feedback_count]);

  return (
    <div className="border-b border-slate-200/80 dark:border-slate-700/70 bg-white/70 dark:bg-[#232A33]/70">
      <div className="mx-auto max-w-[1600px] px-4 sm:px-6 py-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0">
            <h1 className="text-sm font-semibold text-slate-900 dark:text-slate-100 truncate">
              {board.name}
            </h1>
            {board.description && (
              <p className="text-xs text-slate-500 dark:text-slate-400 truncate">
                {board.description}
              </p>
            )}
          </div>

          <label className="inline-flex items-center gap-2.5 cursor-pointer select-none">
            <span className="inline-flex items-center gap-1.5 text-xs font-medium text-slate-600 dark:text-slate-300">
              <Activity className="h-3.5 w-3.5 text-[#C59B27] dark:text-[#D4AF37]" />
              Health &amp; Progress
            </span>
            <button
              type="button"
              role="switch"
              aria-checked={board.gamification_enabled}
              disabled={toggling}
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
          </label>
        </div>

        {board.gamification_enabled && (
          <div className="mt-3 grid grid-cols-1 md:grid-cols-2 gap-3 pt-3 border-t border-slate-200/70 dark:border-slate-700/60">
            <div className="rounded-lg border border-slate-200/80 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5">
              <div className="flex items-center justify-between text-xs mb-1.5">
                <span className="font-medium text-slate-700 dark:text-slate-200">
                  Milestone Progress
                </span>
                <span className="font-mono text-[11px] text-slate-600 dark:text-slate-300">
                  {doneCount} / {totalItems} done ({milestonePct}%)
                </span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700/80">
                <div
                  className="h-full rounded-full bg-[#C59B27] dark:bg-[#D4AF37] transition-all duration-300"
                  style={{ width: `${milestonePct}%` }}
                />
              </div>
            </div>

            <div className="rounded-lg border border-slate-200/80 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B] px-3.5 py-2.5">
              <div className="flex items-center justify-between text-xs mb-1.5">
                <span className="font-medium text-slate-700 dark:text-slate-200">
                  Triage Inbox Health
                </span>
                <span className="font-mono text-[11px] text-slate-600 dark:text-slate-300">
                  {untriaged_feedback_count === 0
                    ? `Inbox clear (${triagePct}%)`
                    : `${triagedCount} / ${total_feedback_count} triaged · ${untriaged_feedback_count} waiting`}
                </span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700/80">
                <div
                  className="h-full rounded-full bg-emerald-600 dark:bg-emerald-500 transition-all duration-300"
                  style={{ width: `${triagePct}%` }}
                />
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
