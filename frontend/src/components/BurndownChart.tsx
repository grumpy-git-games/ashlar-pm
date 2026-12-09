import { useState } from 'react';
import type { BurndownResponse } from '../types';

interface BurndownChartProps {
  burndown: BurndownResponse;
}

type MetricMode = 'points' | 'items';

function shortDate(iso: string): string {
  const parts = iso.split('-');
  if (parts.length !== 3) return iso;
  return `${parts[1]}/${parts[2]}`;
}

export function BurndownChart({ burndown }: BurndownChartProps) {
  const [mode, setMode] = useState<MetricMode>(
    burndown.total_points > 0 ? 'points' : 'items'
  );

  const days = burndown.days;
  const width = 640;
  const height = 210;
  const padLeft = 42;
  const padRight = 18;
  const padTop = 16;
  const padBottom = 30;
  const plotW = width - padLeft - padRight;
  const plotH = height - padTop - padBottom;

  const idealValues = days.map((d) =>
    mode === 'points' ? d.ideal_remaining_points : d.ideal_remaining_items
  );
  const actualValues = days.map((d) =>
    mode === 'points' ? d.actual_remaining_points : d.actual_remaining_items
  );

  const maxVal = Math.max(
    1,
    ...idealValues,
    ...actualValues.filter((v): v is number => v !== null)
  );
  const yMax = Math.ceil(maxVal * 1.1);

  const xAt = (idx: number) =>
    days.length <= 1
      ? padLeft + plotW / 2
      : padLeft + (idx / (days.length - 1)) * plotW;
  const yAt = (val: number) => padTop + plotH - (val / yMax) * plotH;

  const idealPointsAttr = idealValues
    .map((val, idx) => `${xAt(idx).toFixed(1)},${yAt(val).toFixed(1)}`)
    .join(' ');

  const actualCoords = actualValues
    .map((val, idx) =>
      val === null
        ? null
        : { idx, val, x: xAt(idx), y: yAt(val), date: days[idx].date, ideal: idealValues[idx] }
    )
    .filter((pt): pt is NonNullable<typeof pt> => pt !== null);

  const actualPointsAttr = actualCoords
    .map((pt) => `${pt.x.toFixed(1)},${pt.y.toFixed(1)}`)
    .join(' ');

  const yTicks = [0, 0.25, 0.5, 0.75, 1].map((ratio) => ({
    val: Math.round(yMax * ratio),
    y: yAt(yMax * ratio),
  }));

  const xTickIndices =
    days.length <= 6
      ? days.map((_, i) => i)
      : Array.from(
          new Set([
            0,
            Math.floor((days.length - 1) * 0.25),
            Math.floor((days.length - 1) * 0.5),
            Math.floor((days.length - 1) * 0.75),
            days.length - 1,
          ])
        );

  return (
    <div className="mt-3 rounded-xl border border-slate-200/90 dark:border-slate-700/80 bg-[#F8F9FA] dark:bg-[#1E242B] p-4">
      <div className="flex flex-wrap items-start justify-between gap-3 mb-3">
        <div>
          <div className="flex items-center gap-2">
            <h2 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
              {burndown.sprint.name} — Burndown
            </h2>
            <span className="rounded-full bg-[#C59B27]/15 dark:bg-[#D4AF37]/20 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-[#8c6b12] dark:text-[#D4AF37]">
              {burndown.sprint.status}
            </span>
          </div>
          <p className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5">
            {burndown.sprint.start_date} → {burndown.sprint.end_date}
            {burndown.sprint.goal ? ` · ${burndown.sprint.goal}` : ''}
          </p>
        </div>

        <div className="flex items-center gap-3">
          <div className="flex items-center gap-3 text-[11px] text-slate-600 dark:text-slate-300">
            <span className="inline-flex items-center gap-1.5">
              <span className="h-0.5 w-4 border-t-2 border-dashed border-slate-400 dark:border-slate-500" />
              Ideal
            </span>
            <span className="inline-flex items-center gap-1.5">
              <span className="h-0.5 w-4 bg-[#C59B27] dark:bg-[#D4AF37]" />
              Actual
            </span>
          </div>

          <div className="inline-flex rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] p-0.5 text-[11px]">
            <button
              type="button"
              onClick={() => setMode('points')}
              className={`rounded-md px-2 py-0.5 font-medium transition-colors ${
                mode === 'points'
                  ? 'bg-[#C59B27] dark:bg-[#D4AF37] text-slate-950'
                  : 'text-slate-600 dark:text-slate-300 hover:text-slate-900 dark:hover:text-slate-100'
              }`}
            >
              Points ({burndown.remaining_points}/{burndown.total_points})
            </button>
            <button
              type="button"
              onClick={() => setMode('items')}
              className={`rounded-md px-2 py-0.5 font-medium transition-colors ${
                mode === 'items'
                  ? 'bg-[#C59B27] dark:bg-[#D4AF37] text-slate-950'
                  : 'text-slate-600 dark:text-slate-300 hover:text-slate-900 dark:hover:text-slate-100'
              }`}
            >
              Items ({burndown.remaining_items}/{burndown.total_items})
            </button>
          </div>
        </div>
      </div>

      {days.length === 0 ? (
        <p className="py-6 text-center text-xs text-slate-500 dark:text-slate-400">
          No sprint date range available.
        </p>
      ) : (
        <svg
          viewBox={`0 0 ${width} ${height}`}
          role="img"
          aria-label={`${burndown.sprint.name} burndown chart`}
          className="w-full h-48 overflow-visible"
        >
          {/* Horizontal gridlines & Y ticks */}
          {yTicks.map((tick, i) => (
            <g key={i}>
              <line
                x1={padLeft}
                x2={width - padRight}
                y1={tick.y}
                y2={tick.y}
                className="stroke-slate-200 dark:stroke-slate-700/80"
                strokeWidth="1"
              />
              <text
                x={padLeft - 8}
                y={tick.y + 3.5}
                textAnchor="end"
                className="fill-slate-500 dark:fill-slate-400 text-[10px] font-mono"
              >
                {tick.val}
              </text>
            </g>
          ))}

          {/* X-axis date labels */}
          {xTickIndices.map((idx) => (
            <text
              key={idx}
              x={xAt(idx)}
              y={height - 8}
              textAnchor="middle"
              className="fill-slate-500 dark:fill-slate-400 text-[10px] font-mono"
            >
              {shortDate(days[idx].date)}
            </text>
          ))}

          {/* Ideal burndown line */}
          <polyline
            fill="none"
            points={idealPointsAttr}
            className="stroke-slate-400 dark:stroke-slate-500"
            strokeWidth="2"
            strokeDasharray="5 4"
          />

          {/* Actual remaining line */}
          {actualCoords.length > 1 && (
            <polyline
              fill="none"
              points={actualPointsAttr}
              className="stroke-[#C59B27] dark:stroke-[#D4AF37]"
              strokeWidth="2.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          )}

          {/* Actual snapshot points */}
          {actualCoords.map((pt) => (
            <circle
              key={pt.date}
              cx={pt.x}
              cy={pt.y}
              r="3.5"
              className="fill-[#C59B27] dark:fill-[#D4AF37] stroke-white dark:stroke-[#1E242B]"
              strokeWidth="1.5"
            >
              <title>
                {`${pt.date}: Actual ${pt.val} ${mode}, Ideal ${pt.ideal} ${mode}`}
              </title>
            </circle>
          ))}
        </svg>
      )}
    </div>
  );
}
