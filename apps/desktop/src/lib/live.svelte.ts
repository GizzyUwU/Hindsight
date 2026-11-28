// Live data from the daemon, shared by every dashboard page.
// In a plain browser preview there is no daemon, so pages show `mock.ts` instead.

import {
  getHistory,
  getRecap,
  getProfile,
  getStatus,
  inTauri,
  type DaemonStatus,
  type History,
  type Profile,
  type Recap
} from './api';
import { fromHistory, fromMock, type Dashboard } from './dashboard';

export const live = $state({
  /** Running inside the Tauri app (false in a plain browser preview). */
  inApp: false,
  loaded: false,
  recap: null as Recap | null,
  status: null as DaemonStatus | null,
  /** Every day since tracking started; null until the first load finishes. */
  history: null as History | null,
  historyError: null as string | null,
  /** The signed-in account's profile from the server; null signed out or before it loads. */
  profile: null as Profile | null,
  error: null as string | null,
  updated: null as Date | null
});

export async function refresh(): Promise<void> {
  live.inApp = inTauri();
  if (!live.inApp) {
    // Browser preview: `?daemon=off` shows the "not running" state.
    live.error =
      new URLSearchParams(location.search).get('daemon') === 'off'
        ? 'cannot reach the Hindsight daemon'
        : null;
    live.loaded = true;
    live.updated = new Date();
    return;
  }
  try {
    const [recap, status] = await Promise.all([getRecap(), getStatus()]);
    live.recap = recap;
    live.status = status;
    live.error = null;
    void loadProfile(status.logged_in);
    void loadHistory();
  } catch (e) {
    live.error = String(e);
  } finally {
    live.loaded = true;
    live.updated = new Date();
  }
}

let historyLoading = false;

/** History can take a few seconds the very first time (every day is rolled up once). */
export async function loadHistory(): Promise<void> {
  if (historyLoading) return;
  historyLoading = true;
  try {
    live.history = await getHistory();
    live.historyError = null;
  } catch (e) {
    live.historyError = String(e);
  } finally {
    historyLoading = false;
  }
}

/** What the pages show. Read it inside `$derived` so pages update as data arrives. Null while
 * history is loading or when it failed; `historyMessage()` says which. */
export function dashboard(): Dashboard | null {
  if (!live.inApp) return fromMock();
  return live.history ? fromHistory(live.history) : null;
}

/** What to show instead of a page while `dashboard()` is null. */
export function historyMessage(): string {
  const err = live.historyError;
  if (!err) return 'Rolling up your history… the first time takes a few seconds.';
  if (err.includes('404'))
    return 'The running daemon is older than this app and has no history yet. Restart it with the new build: cargo run -p hindsight-daemon -- run';
  return `Couldn’t load your history: ${err}`;
}

let profileAsked = 0;

/** The profile is asked for every 10 minutes, not on every poll: it only changes from
 * Settings (here or on the website), and Settings puts its answers in `live.profile` itself.
 * A failed ask is tried again after a minute; offline, the last profile stays. */
async function loadProfile(signedIn: boolean): Promise<void> {
  if (!signedIn) {
    live.profile = null;
    return;
  }
  if (Date.now() - profileAsked < (live.profile ? 600_000 : 60_000)) return;
  profileAsked = Date.now();
  try {
    live.profile = await getProfile();
  } catch {
    // the server unreachable: the name falls back to the username until the next try
  }
}

/** The display name, else the username; null when nothing is known yet. */
export function displayName(): string | null {
  const name = live.profile?.display_name?.trim();
  return name || live.profile?.username || live.status?.username || null;
}

/** Start polling; returns the stop function. */
export function startPolling(everyMs = 30_000): () => void {
  void refresh();
  const id = setInterval(() => void refresh(), everyMs);
  return () => clearInterval(id);
}
