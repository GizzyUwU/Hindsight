// Settings > Appearance: light, dark, or the system's. Kept per computer in localStorage
// (app.html reads it before the first paint); every window of the app shares it, so the Byte
// popup turns with the dashboard.

export type ThemeChoice = 'light' | 'dark' | 'system';

const KEY = 'hs-theme';

function stored(): ThemeChoice {
  try {
    const v = localStorage.getItem(KEY);
    return v === 'light' || v === 'dark' ? v : 'system';
  } catch {
    return 'system';
  }
}

export const theme = $state({ choice: 'system' as ThemeChoice });

function systemDark(): boolean {
  return typeof matchMedia !== 'undefined' && matchMedia('(prefers-color-scheme: dark)').matches;
}

function apply(): void {
  const dark = theme.choice === 'dark' || (theme.choice === 'system' && systemDark());
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
}

export function setTheme(choice: ThemeChoice): void {
  theme.choice = choice;
  try {
    if (choice === 'system') localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, choice);
  } catch {
    // storage blocked: the choice holds for this window until it closes
  }
  apply();
}

/** Follow the system and the other windows; returns the stop function. */
export function watchTheme(): () => void {
  theme.choice = stored();
  // The browser preview (no Tauri) takes `?theme=light|dark` for a quick look at either.
  if (!('__TAURI_INTERNALS__' in window)) {
    const asked = new URLSearchParams(location.search).get('theme');
    if (asked === 'light' || asked === 'dark') theme.choice = asked;
  }
  apply();
  const media = matchMedia('(prefers-color-scheme: dark)');
  const onMedia = () => apply();
  const onStorage = (e: StorageEvent) => {
    if (e.key !== KEY && e.key !== null) return;
    theme.choice = stored();
    apply();
  };
  media.addEventListener('change', onMedia);
  window.addEventListener('storage', onStorage);
  return () => {
    media.removeEventListener('change', onMedia);
    window.removeEventListener('storage', onStorage);
  };
}
