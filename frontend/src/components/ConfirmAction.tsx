import { useState, type KeyboardEvent, type ReactNode } from 'react';

export interface ConfirmActionProps {
  onConfirm: () => void | Promise<void>;
  triggerLabel?: ReactNode;
  triggerClassName?: string;
  triggerTitle?: string;
  triggerAriaLabel?: string;
  confirmMessage?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: 'danger' | 'warning' | 'primary';
  disabled?: boolean;
  busy?: boolean;
  compact?: boolean;
  align?: 'inline' | 'stack';
}

export function ConfirmAction({
  onConfirm,
  triggerLabel,
  triggerClassName,
  triggerTitle,
  triggerAriaLabel,
  confirmMessage,
  confirmLabel = 'Confirm',
  cancelLabel = 'Cancel',
  tone = 'danger',
  disabled = false,
  busy = false,
  compact = false,
  align = 'inline',
}: ConfirmActionProps) {
  const [confirming, setConfirming] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  const isBusy = busy || submitting;

  async function handleConfirm() {
    setSubmitting(true);
    try {
      await onConfirm();
      setConfirming(false);
    } finally {
      setSubmitting(false);
    }
  }

  function handleKeyDown(e: KeyboardEvent<HTMLSpanElement>) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      setConfirming(false);
    }
  }

  if (!confirming) {
    return (
      <button
        type="button"
        disabled={disabled || isBusy}
        title={triggerTitle}
        aria-label={triggerAriaLabel}
        onClick={(e) => {
          e.stopPropagation();
          setConfirming(true);
        }}
        className={
          triggerClassName ??
          'inline-flex items-center gap-1 rounded-md border border-red-300 dark:border-red-700/70 px-2 py-1 text-xs font-medium text-red-700 dark:text-red-300 hover:bg-red-50 dark:hover:bg-red-950/40 disabled:opacity-50'
        }
      >
        {triggerLabel}
      </button>
    );
  }

  const confirmBtnClass =
    tone === 'danger'
      ? 'bg-red-600 hover:bg-red-700 text-white'
      : tone === 'warning'
        ? 'bg-amber-600 hover:bg-amber-700 text-white'
        : 'bg-[#C59B27] hover:bg-[#b58d20] dark:bg-[#D4AF37] dark:hover:bg-[#c5a028] text-slate-950';

  const wrapperClass =
    align === 'stack'
      ? 'inline-flex flex-col gap-1.5 rounded-lg border border-amber-300/80 dark:border-amber-700/60 bg-amber-50/80 dark:bg-amber-950/30 p-2 text-left'
      : `inline-flex flex-wrap items-center gap-1.5 rounded-lg border ${
          tone === 'danger'
            ? 'border-red-300/80 dark:border-red-700/60 bg-red-50/80 dark:bg-red-950/30'
            : 'border-amber-300/80 dark:border-amber-700/60 bg-amber-50/80 dark:bg-amber-950/30'
        } ${compact ? 'px-1.5 py-0.5' : 'px-2 py-1'}`;

  return (
    <span
      className={wrapperClass}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={handleKeyDown}
    >
      {confirmMessage && (
        <span
          className={`${compact ? 'text-[10px]' : 'text-[11px]'} font-medium ${
            tone === 'danger'
              ? 'text-red-800 dark:text-red-200'
              : 'text-amber-900 dark:text-amber-200'
          }`}
        >
          {confirmMessage}
        </span>
      )}
      <span className="inline-flex items-center gap-1">
        <button
          type="button"
          disabled={isBusy}
          onClick={() => void handleConfirm()}
          className={`rounded-md font-semibold transition-colors disabled:opacity-50 ${
            compact ? 'px-1.5 py-0.5 text-[10px]' : 'px-2 py-0.5 text-[11px]'
          } ${confirmBtnClass}`}
        >
          {isBusy ? 'Working…' : confirmLabel}
        </button>
        <button
          type="button"
          disabled={isBusy}
          onClick={() => setConfirming(false)}
          className={`rounded-md border border-slate-300 dark:border-slate-600 bg-white dark:bg-[#1E242B] font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-[#2A323D] disabled:opacity-50 ${
            compact ? 'px-1.5 py-0.5 text-[10px]' : 'px-2 py-0.5 text-[11px]'
          }`}
        >
          {cancelLabel}
        </button>
      </span>
    </span>
  );
}
