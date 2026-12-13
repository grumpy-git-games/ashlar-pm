import { BookOpen, Eye, FlaskConical, RotateCcw } from 'lucide-react';
import type { OrgMember } from '../types';
import { ConfirmAction } from './ConfirmAction';

interface DemoBannerProps {
  currentUserId: string;
  currentUserEmail: string;
  members: OrgMember[];
  switchingUser: boolean;
  resetting: boolean;
  onSwitchUser: (userId: string) => Promise<void>;
  onReset: () => Promise<void>;
  onOpenGuide: () => void;
}

const DEMO_OWNER_EMAIL = 'ashlar@example.com';

export function DemoBanner({
  currentUserId,
  currentUserEmail,
  members,
  switchingUser,
  resetting,
  onSwitchUser,
  onReset,
  onOpenGuide,
}: DemoBannerProps) {
  const canReset = currentUserEmail === DEMO_OWNER_EMAIL;

  return (
    <section
      aria-label="Demo sandbox controls"
      className="border-b border-[#C59B27]/40 bg-[#C59B27]/15 dark:bg-[#D4AF37]/15 text-slate-900 dark:text-slate-100"
    >
      <div className="mx-auto flex flex-wrap items-center justify-between gap-2 max-w-[1600px] px-4 sm:px-6 py-2">
        <div className="flex flex-wrap items-center gap-2 text-xs font-medium">
          <FlaskConical className="h-4 w-4 shrink-0 text-[#9a7615] dark:text-[#D4AF37]" />
          <strong className="font-semibold">
            Sandbox Demo Mode — Local Evaluation Workspace
          </strong>
          {members.length > 1 && (
            <label className="inline-flex items-center gap-1.5 rounded-lg border border-[#C59B27]/50 bg-white/90 dark:bg-[#1E242B] px-2 py-0.5 text-xs">
              <Eye className="h-3.5 w-3.5 text-[#9a7615] dark:text-[#D4AF37]" />
              <span className="text-[11px] font-medium text-slate-600 dark:text-slate-300">
                View as:
              </span>
              <select
                aria-label="Switch demo user perspective"
                disabled={switchingUser}
                value={currentUserId}
                onChange={(e) => void onSwitchUser(e.target.value)}
                className="bg-transparent text-xs font-semibold text-slate-900 dark:text-slate-100 focus:outline-none disabled:opacity-60"
              >
                {members.map((m) => (
                  <option
                    key={m.user_id}
                    value={m.user_id}
                    className="bg-white dark:bg-[#1E242B] text-slate-900 dark:text-slate-100"
                  >
                    {m.display_name} ({m.role})
                  </option>
                ))}
              </select>
            </label>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onOpenGuide}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300/80 dark:border-slate-600 bg-white/90 dark:bg-[#1E242B] hover:border-[#C59B27] px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 transition-colors"
          >
            <BookOpen className="h-3.5 w-3.5 text-[#9a7615] dark:text-[#D4AF37]" />
            <span>Overview &amp; Guide</span>
          </button>

          {canReset ? (
            <ConfirmAction
              compact
              tone="warning"
              busy={resetting}
              confirmMessage="Reset demo data?"
              confirmLabel="Reset"
              onConfirm={onReset}
              triggerClassName="inline-flex items-center gap-1.5 rounded-lg border border-[#C59B27]/60 bg-white/90 dark:bg-[#1E242B] hover:bg-[#C59B27] hover:text-slate-950 dark:hover:bg-[#D4AF37] dark:hover:text-slate-950 px-2.5 py-1 text-xs font-semibold text-[#8c6b12] dark:text-[#D4AF37] transition-colors disabled:opacity-60"
              triggerLabel={
                <>
                  <RotateCcw
                    className={`h-3.5 w-3.5 ${resetting ? 'animate-spin' : ''}`}
                  />
                  <span>{resetting ? 'Resetting…' : 'Reset Demo Data'}</span>
                </>
              }
            />
          ) : (
            <span className="text-[11px] text-slate-600 dark:text-slate-300">
              Switch to Ashlar Demo to reset
            </span>
          )}
        </div>
      </div>
    </section>
  );
}
