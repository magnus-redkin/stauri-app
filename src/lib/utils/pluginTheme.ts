/**
 * The theme contract between Stauri and a plugin UI running in an iframe.
 *
 * A plugin does not know any palette: it uses the same `var(--…)` tokens as
 * Stauri, and the host sends their values whenever the theme changes. A new
 * theme therefore reaches every plugin without a single change in it, which is
 * not true for a theme *name*: a plugin that switches on `"maroon" | "dark"`
 * silently falls back for the next theme added.
 *
 * Three paths exist because a plugin needs the theme at three different
 * moments:
 *
 * 1. `?theme=` in the frame URL — set when the iframe is created, read by the
 *    plugin's first script, so the first paint is already themed.
 * 2. {@link sendTheme} — a `postMessage` after the frame loads and on every
 *    theme change; this is the live path.
 * 3. `call({ function: 'theme' })` through the bridge — for a UI that mounts
 *    after the message has gone by, or reloads only part of itself.
 *
 * The message is data, never code: a frame that receives it sets CSS variables.
 */

import { invoke } from '@tauri-apps/api/core';
import { uiState } from '$lib/stores/uiStore.svelte';

/**
 * Protocol version of the message. A plugin checks it and ignores anything it
 * does not know, so both sides can change shape without breaking each other.
 */
export const THEME_PROTOCOL = 2;

/**
 * Tokens sent to a plugin. The names are the `@theme inline` keys of
 * `app.css`; a test keeps the two lists equal, so a new token is not silently
 * left out of the message.
 */
export const THEME_TOKENS = [
  'background',
  'foreground',
  'card',
  'card-foreground',
  'popover',
  'popover-foreground',
  'primary',
  'primary-foreground',
  'secondary',
  'secondary-foreground',
  'muted',
  'muted-foreground',
  'accent',
  'accent-foreground',
  'destructive',
  'destructive-foreground',
  'success',
  'success-foreground',
  'warning',
  'warning-foreground',
  'info',
  'info-foreground',
  'surface',
  'surface-raised',
  'overlay',
  'border',
  'input',
  'ring',
] as const;

/** The message a plugin receives. */
export interface ThemeMessage {
  protocol: typeof THEME_PROTOCOL;
  type: 'theme';
  /** The theme's name, for a plugin that wants its own extras on top. */
  theme: string;
  /** Token name (without `--`) to its computed value. */
  tokens: Record<string, string>;
}

/**
 * Reads the tokens as the document currently renders them.
 *
 * Computed values, not the stylesheet text: that is what makes the message
 * correct for whatever theme is applied, including a future one.
 */
export function themeMessage(): ThemeMessage {
  const tokens: Record<string, string> = {};
  if (typeof document !== 'undefined') {
    const style = getComputedStyle(document.documentElement);
    for (const name of THEME_TOKENS) {
      const value = style.getPropertyValue(`--${name}`).trim();
      if (value) tokens[name] = value;
    }
  }
  return { protocol: THEME_PROTOCOL, type: 'theme', theme: uiState.theme, tokens };
}

/** Adds `theme=<name>` to a frame URL, keeping whatever query it already has. */
export function withTheme(url: string, theme: string = uiState.theme): string {
  if (!url) return url;
  const hashAt = url.indexOf('#');
  const base = hashAt >= 0 ? url.slice(0, hashAt) : url;
  const hash = hashAt >= 0 ? url.slice(hashAt) : '';
  const separator = base.includes('?') ? '&' : '?';
  const without = base.replace(/([?&])theme=[^&]*&?/, '$1').replace(/[?&]$/, '');
  const separatorFixed = without.includes('?') ? '&' : '?';
  return `${without}${separatorFixed}theme=${encodeURIComponent(theme)}${hash}`;
}

/**
 * Posts the current theme into a plugin frame.
 *
 * `targetOrigin` is the frame's own origin rather than `*`: the message holds
 * nothing secret, but a frame that later navigates must not receive Stauri's
 * theme. A cross-origin `postMessage` to an unknown origin simply fails, and
 * the next theme change or the `theme` bridge call covers that frame.
 */
export function sendTheme(frame: HTMLIFrameElement, message: ThemeMessage = themeMessage()): boolean {
  const target = frame.contentWindow;
  if (!target) return false;
  let origin: string;
  try {
    origin = new URL(frame.src, window.location.href).origin;
  } catch {
    return false;
  }
  target.postMessage(message, origin);
  return true;
}

/**
 * Hands the current theme to the application process.
 *
 * The frames get theirs by `postMessage`, but the bridge (`api/call theme`) is
 * served from Rust, which cannot read CSS. This cache is what makes the bridge
 * answer for a UI that reloads after the message has gone by. Failure is not
 * fatal: the frame paths keep working.
 */
export async function publishTheme(): Promise<void> {
  try {
    await invoke('dapp_theme_push', { payload: JSON.stringify(themeMessage()) });
  } catch {
    // The Rust half answers `{}` until a push succeeds; the frame still gets
    // the message directly, so this is a degraded path, not a broken one.
  }
}
