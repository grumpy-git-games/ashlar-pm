import { useEffect, useState } from 'react';

export type ThemePreference = 'system' | 'light' | 'dark';

const STORAGE_KEY = 'ashlar_theme_preference';

function resolveIsDark(pref: ThemePreference): boolean {
  if (pref === 'dark') return true;
  if (pref === 'light') return false;
  return window.matchMedia('(prefers-color-scheme: dark)').matches;
}

export function useTheme() {
  const [preference, setPreference] = useState<ThemePreference>(() => {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored === 'light' || stored === 'dark' || stored === 'system') {
      return stored;
    }
    return 'system';
  });

  useEffect(() => {
    localStorage.setItem(STORAGE_KEY, preference);

    const apply = () => {
      const dark = resolveIsDark(preference);
      document.documentElement.classList.toggle('dark', dark);
    };

    apply();

    const media = window.matchMedia('(prefers-color-scheme: dark)');
    const listener = () => {
      if (preference === 'system') {
        apply();
      }
    };
    media.addEventListener('change', listener);
    return () => media.removeEventListener('change', listener);
  }, [preference]);

  return { preference, setPreference };
}
