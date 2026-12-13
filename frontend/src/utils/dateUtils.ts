/**
 * Local-timezone date helpers for Ashlar due dates (`YYYY-MM-DD`).
 * Never use `new Date().toISOString().slice(0, 10)` for local-day comparisons
 * because UTC midnight rolls over early/late relative to the user's local clock.
 */

export function formatLocalDateIso(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, '0');
  const d = String(date.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

export function getLocalTodayIso(): string {
  return formatLocalDateIso(new Date());
}

export function parseLocalDateIso(iso: string): Date {
  const [yStr, mStr, dStr] = iso.split('-');
  const y = Number(yStr);
  const m = Number(mStr);
  const d = Number(dStr);
  return new Date(y, (m || 1) - 1, d || 1);
}

export function addDaysLocal(date: Date, days: number): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);
}

export function startOfWeekSunday(date: Date): Date {
  const day = date.getDay(); // 0 = Sun
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() - day);
}

export function isLocalOverdue(
  dueDate: string | null | undefined,
  isDoneColumn?: boolean,
  completedAt?: string | null
): boolean {
  if (!dueDate || isDoneColumn || completedAt) return false;
  return dueDate < getLocalTodayIso();
}

export function formatShortUpdated(isoTimestamp: string): string {
  const d = new Date(isoTimestamp);
  if (Number.isNaN(d.getTime())) return '—';
  return d.toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
  });
}
