// @vitest-environment happy-dom
import { describe, it, expect, afterEach } from 'vitest';
import { normalizeTheme, loadUiPreferences, setTheme, uiState, THEMES } from './uiStore.svelte';

describe('themes', () => {
  afterEach(() => localStorage.removeItem('stauri-theme'));

  it('three themes: light, dark, dim', () => {
    expect(THEMES).toEqual(['light', 'dark', 'dim']);
  });

  it('a removed light theme becomes the light theme, not the default dark one', () => {
    expect(normalizeTheme('maroon')).toBe('light');
    expect(normalizeTheme('green')).toBe('light');
    expect(normalizeTheme('blue')).toBe('light');
  });

  it('current names pass through; nothing or garbage gives dark', () => {
    expect(normalizeTheme('dim')).toBe('dim');
    expect(normalizeTheme('light')).toBe('light');
    expect(normalizeTheme(null)).toBe('dark');
    expect(normalizeTheme('neon')).toBe('dark');
  });

  it('an old stored name is applied as its replacement and rewritten once', () => {
    localStorage.setItem('stauri-theme', 'maroon');
    loadUiPreferences();
    expect(uiState.theme).toBe('light');
    expect(document.documentElement.getAttribute('data-theme')).toBe('light');
    expect(localStorage.getItem('stauri-theme')).toBe('light');
  });

  it('setTheme applies and stores dim', () => {
    setTheme('dim');
    expect(document.documentElement.getAttribute('data-theme')).toBe('dim');
    expect(localStorage.getItem('stauri-theme')).toBe('dim');
  });
});
