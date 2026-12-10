import { BookOpen, FlaskConical, RotateCcw } from 'lucide-react';

interface DemoBannerProps {
  resetting: boolean;
  onReset: () => Promise<void>;
  onOpenGuide: () => void;
}

export function DemoBanner({
  resetting,
  onReset,
  onOpenGuide,
}: DemoBannerProps) {
  return (
    <div
      role="status"
      className="border-b border-[#C59B27]/40 bg-[#C59B27]/15 dark:bg-[#D4AF37]/15 text-slate-900 dark:text-slate-100"
    >
      <div className="mx-auto flex flex-wrap items-center justify-between gap-2 max-w-[1600px] px-4 sm:px-6 py-2">
        <div className="flex items-center gap-2 text-xs font-medium">
          <FlaskConical className="h-4 w-4 shrink-0 text-[#9a7615] dark:text-[#D4AF37]" />
          <span>
            <strong className="font-semibold">
              Sandbox Demo Mode — Local Evaluation Workspace
            </strong>
            <span className="hidden md:inline text-slate-700 dark:text-slate-300">
              {' '}
              · Includes example teammates, roles, teams &amp; triage data strictly inside your local PostgreSQL instance.
            </span>
          </span>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onOpenGuide}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300/80 dark:border-slate-600 bg-white/90 dark:bg-[#1E242B] hover:border-[#C59B27] px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
          >
            <BookOpen className="h-3.5 w-3.5 text-[#9a7615] dark:text-[#D4AF37]" />
            <span>Overview &amp; Guide</span>
          </button>

          <button
            type="button"
            disabled={resetting}
            onClick={() => void onReset()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-[#C59B27]/60 bg-white/90 dark:bg-[#1E242B] hover:bg-[#C59B27] hover:text-slate-950 dark:hover:bg-[#D4AF37] dark:hover:text-slate-950 px-2.5 py-1 text-xs font-semibold text-[#8c6b12] dark:text-[#D4AF37] transition-colors disabled:opacity-60"
          >
            <RotateCcw className={`h-3.5 w-3.5 ${resetting ? 'animate-spin' : ''}`} />
            <span>{resetting ? 'Resetting…' : 'Reset Demo Data'}</span>
          </button>
        </div>
      </div>
    </div>
  );
}
