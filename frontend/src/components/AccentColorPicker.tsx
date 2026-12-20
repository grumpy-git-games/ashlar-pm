import { Check, X } from 'lucide-react';
import type { AccentColor } from '../types';
import { ACCENT_COLORS, getAccentDotClass } from '../utils/itemMeta';

interface AccentColorPickerProps {
  value: AccentColor | null;
  onChange: (color: AccentColor | null) => void;
  allowClear?: boolean;
  label?: string;
  size?: 'sm' | 'md';
}

export function AccentColorPicker({
  value,
  onChange,
  allowClear = true,
  label,
  size = 'md',
}: AccentColorPickerProps) {
  const swatchSize = size === 'sm' ? 'h-5 w-5' : 'h-6 w-6';
  const iconSize = size === 'sm' ? 'h-3 w-3' : 'h-3.5 w-3.5';

  return (
    <div className="space-y-1.5">
      {label && (
        <div className="flex items-center justify-between">
          <span className="text-xs font-medium text-slate-600 dark:text-slate-300">
            {label}
          </span>
          {value && (
            <span className="text-[11px] capitalize text-slate-500 dark:text-slate-400">
              {value}
            </span>
          )}
        </div>
      )}
      <div className="flex flex-wrap items-center gap-1.5">
        {allowClear && (
          <button
            type="button"
            title="Default / None"
            aria-label="Default / None"
            aria-pressed={value === null}
            onClick={() => onChange(null)}
            className={`inline-flex items-center justify-center rounded-full border transition-all ${swatchSize} ${
              value === null
                ? 'border-[#C59B27] bg-slate-100 text-slate-800 ring-2 ring-[#C59B27]/40 dark:border-[#D4AF37] dark:bg-slate-700 dark:text-slate-100'
                : 'border-slate-300 bg-white text-slate-400 hover:border-slate-400 dark:border-slate-600 dark:bg-[#1E242B] dark:hover:border-slate-500'
            }`}
          >
            <X className={iconSize} />
          </button>
        )}
        {ACCENT_COLORS.map((opt) => {
          const selected = value === opt.value;
          return (
            <button
              key={opt.value}
              type="button"
              title={opt.label}
              aria-label={opt.label}
              aria-pressed={selected}
              onClick={() => onChange(opt.value)}
              className={`inline-flex items-center justify-center rounded-full transition-all ${swatchSize} ${getAccentDotClass(
                opt.value
              )} ${
                selected
                  ? 'ring-2 ring-slate-900 ring-offset-2 ring-offset-[#F8F9FA] dark:ring-white dark:ring-offset-[#1E242B]'
                  : 'opacity-85 hover:opacity-100 hover:scale-105'
              }`}
            >
              {selected && <Check className={`${iconSize} text-white drop-shadow`} />}
            </button>
          );
        })}
      </div>
    </div>
  );
}
