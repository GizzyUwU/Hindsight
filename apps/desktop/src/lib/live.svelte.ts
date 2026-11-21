// Live data from the daemon, shared by every dashboard page.
// Only today's recap and the daemon status are real so far; the rest comes from `mock.ts`.

import {
  getRecap,
  getSlackProfile,
  getStatus,
  inTauri,
  type DaemonStatus,
  type Recap,
  type SlackProfile
} from './api';

export const live = $state({
  /** Running inside the Tauri app (false in a plain browser preview). */
  inApp: false,
  loaded: false,
  recap: null as Recap | null,
  status: null as DaemonStatus | null,
  /** The signed-in user's Slack picture and name, when their Slack ID is known. */
  slack: null as SlackProfile | null,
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
    void loadSlack(status.slack_id ?? null);
  } catch (e) {
    live.error = String(e);
  } finally {
    live.loaded = true;
    live.updated = new Date();
  }
}

async function loadSlack(slackId: string | null): Promise<void> {
  if (!slackId) {
    live.slack = null;
    return;
  }
  if (live.slack?.slack_id === slackId) return;
  try {
    live.slack = await getSlackProfile(slackId);
  } catch {
    live.slack = null; // offline or unknown: fall back to the username and initial
  }
}

/** Start polling; returns the stop function. */
export function startPolling(everyMs = 30_000): () => void {
  void refresh();
  const id = setInterval(() => void refresh(), everyMs);
  return () => clearInterval(id);
}
