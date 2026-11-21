// Thin wrappers over the Tauri commands in src-tauri/src/lib.rs.
// The webview never talks to the daemon directly: the Rust side holds the local API token.

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export type ByteMode = 'question' | 'note' | 'info';
export type ByteMood = 'wave' | 'happy' | 'nerd';

export interface BytePrompt {
  mode: ByteMode;
  id: string | null;
  text: string;
  mood: ByteMood;
  project: string | null;
}

export interface RecapProject {
  project: string | null;
  human_seconds: number;
  ai_assisted_seconds: number;
  unattended_seconds: number;
}

export interface Recap {
  date: string;
  human_seconds: number;
  ai_assisted_seconds: number;
  unattended_seconds: number;
  checkins: number;
  projects: RecapProject[];
}

/** True when running inside the Tauri webview (false in a plain browser `vite dev` tab). */
export const inTauri = (): boolean => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export const getBytePrompt = () => invoke<BytePrompt | null>('get_byte_prompt');
export const byteSubmit = (text: string) => invoke<void>('byte_submit', { text });
export const byteSkip = () => invoke<void>('byte_skip');
export const byteDismiss = () => invoke<void>('byte_dismiss');
export const getRecap = () => invoke<Recap>('get_recap');

export const onBytePrompt = (cb: (p: BytePrompt) => void): Promise<UnlistenFn> =>
  listen<BytePrompt>('byte:prompt', (e) => cb(e.payload));

/** `3725` -> `1 h 02 m`; `540` -> `9 m`; `0` -> `0 m`. */
export function formatDuration(seconds: number): string {
  const minutes = Math.floor(Math.max(0, seconds) / 60);
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h > 0 ? `${h} h ${String(m).padStart(2, '0')} m` : `${m} m`;
}
