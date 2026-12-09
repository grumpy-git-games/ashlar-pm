import { useEffect, useState } from 'react';

interface HealthStatus {
  status: string;
  database: string;
}

export default function App() {
  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    fetch('/api/v1/health')
      .then((res) => res.json() as Promise<HealthStatus>)
      .then((data) => setHealth(data))
      .catch(() => setError('Backend unreachable'));
  }, []);

  return (
    <main className="min-h-screen flex items-center justify-center p-6 bg-[#F8F9FA] dark:bg-[#1E242B]">
      <div className="w-full max-w-md rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#2A323D] p-8 shadow-sm">
        <div className="flex items-center gap-3 mb-4">
          <span className="inline-block h-3 w-3 rounded-full bg-[#C59B27]" />
          <h1 className="text-xl font-semibold tracking-tight text-slate-900 dark:text-slate-100">
            Ashlar
          </h1>
        </div>
        <p className="text-sm text-slate-600 dark:text-slate-300 mb-4">
          Minimalist multi-tenant project management, bug tracking, and feedback triage.
        </p>
        <div className="rounded-lg bg-slate-100 dark:bg-[#1E242B] px-3 py-2 text-xs text-slate-700 dark:text-slate-300">
          {error ? (
            <span>Status: {error}</span>
          ) : health ? (
            <span>
              API: {health.status} · Database: {health.database}
            </span>
          ) : (
            <span>Checking backend health…</span>
          )}
        </div>
      </div>
    </main>
  );
}
