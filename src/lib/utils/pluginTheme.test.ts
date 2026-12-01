import { describe, it, expect, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { THEME_TOKENS, themeMessage, withTheme, sendTheme } from './pluginTheme';

// Read from disk rather than `?raw`: the test setup turns CSS imports into an
// empty module, and this test is about the stylesheet's actual text.
const css = readFileSync('src/app.css', 'utf8'); // vitest runs from the project root

/** The token names `app.css` exposes to Tailwind, read from the stylesheet. */
function cssTokens(): string[] {
  const start = css.indexOf('@theme inline {');
  const block = css.slice(start, css.indexOf('\n}', start));
  return [...block.matchAll(/--color-[a-z-]+:\s*var\(--([a-z-]+)\)/g)].map((m) => m[1]);
}

describe('the theme contract', () => {
  it('sends exactly the tokens the stylesheet defines', () => {
    // A token added to `app.css` but missing here would silently stay behind in
    // every plugin; a name here that the sheet dropped would send emptiness.
    expect([...cssTokens()].sort()).toEqual([...THEME_TOKENS].sort());
  });

  it('names the protocol and the theme', () => {
    const message = themeMessage();
    expect(message.protocol).toBe(2);
    expect(message.type).toBe('theme');
    expect(typeof message.theme).toBe('string');
    expect(typeof message.tokens).toBe('object');
  });

  it('adds the theme to a URL that has no query', () => {
    expect(withTheme('http://127.0.0.1:9000/s/tok/index.html', 'dark')).toBe(
      'http://127.0.0.1:9000/s/tok/index.html?theme=dark',
    );
  });

  it('keeps the other query parameters', () => {
    expect(withTheme('http://127.0.0.1:9000/s/tok/index.html?v=1', 'blue')).toBe(
      'http://127.0.0.1:9000/s/tok/index.html?v=1&theme=blue',
    );
  });

  it('replaces a theme that is already there and keeps the hash', () => {
    expect(withTheme('http://127.0.0.1:9000/s/tok/index.html?theme=old#top', 'green')).toBe(
      'http://127.0.0.1:9000/s/tok/index.html?theme=green#top',
    );
  });

  it('posts to the frame origin, not to every origin', () => {
    const postMessage = vi.fn();
    const frame = {
      src: 'http://127.0.0.1:9000/s/tok/index.html',
      contentWindow: { postMessage },
    } as unknown as HTMLIFrameElement;
    const message = {
      protocol: 2 as const,
      type: 'theme' as const,
      theme: 'dark',
      tokens: { background: '#222336' },
    };
    expect(sendTheme(frame, message)).toBe(true);
    expect(postMessage).toHaveBeenCalledWith(message, 'http://127.0.0.1:9000');
  });

  it('does nothing for a frame that has no window', () => {
    const frame = { src: 'http://127.0.0.1:9000/', contentWindow: null } as unknown as HTMLIFrameElement;
    expect(sendTheme(frame)).toBe(false);
  });
});
