import { describe, it, expect, beforeEach } from 'vitest';
import { dappsState, selectProvider } from './dappsStore.svelte';
import { pluginsState } from './pluginsStore.svelte';

const NOTES = {
  id: 'notes',
  kind: 'plugin',
  name: 'Notes',
  version: '0.3.1',
  url: '',
  has_ui: true,
  permissions: ['notes'],
} as const;

beforeEach(() => {
  dappsState.active = null;
  pluginsState.selected = null;
  pluginsState.frameUrl = '';
});

describe('dappsStore: built-in providers', () => {
  it('selecting a provider closes the open plugin', () => {
    pluginsState.selected = NOTES as any;
    pluginsState.frameUrl = 'http://127.0.0.1:9/s/token/index.html';

    selectProvider('communities');

    // The panel renders a plugin before a provider: without the close, the click
    // changed state nobody could see and the button looked dead.
    expect(pluginsState.selected).toBeNull();
    expect(pluginsState.frameUrl).toBe('');
    expect(dappsState.active).toBe('communities');
  });

  it('switching between providers keeps working the same way', () => {
    selectProvider('communities');
    selectProvider('feed');

    expect(dappsState.active).toBe('feed');
  });
});
