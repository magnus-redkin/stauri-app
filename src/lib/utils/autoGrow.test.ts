// @vitest-environment happy-dom
import { describe, it, expect } from 'vitest';
import { fitTextarea } from './autoGrow';

/** A textarea whose text needs `needed` pixels; happy-dom does no layout. */
function textarea(needed: number) {
  const el = document.createElement('textarea');
  el.style.lineHeight = '20px';
  el.style.paddingTop = '8px';
  el.style.paddingBottom = '8px';
  el.style.borderTopWidth = '1px';
  el.style.borderBottomWidth = '1px';
  el.style.borderStyle = 'solid';
  document.body.appendChild(el);
  let height = needed;
  Object.defineProperty(el, 'scrollHeight', { get: () => height });
  return {
    el,
    setNeeded(v: number) {
      height = v;
    },
  };
}

describe('fitTextarea', () => {
  it('one line: the height the text needs, borders included', () => {
    const t = textarea(36); // 20 line + 16 padding
    fitTextarea(t.el);
    expect(t.el.style.height).toBe('38px');
    expect(t.el.style.overflowY).toBe('hidden');
  });

  it('grows with the text', () => {
    const t = textarea(36);
    fitTextarea(t.el);
    t.setNeeded(96); // four lines
    fitTextarea(t.el);
    expect(t.el.style.height).toBe('98px');
  });

  it('stops at the row limit and scrolls past it', () => {
    const t = textarea(1000);
    fitTextarea(t.el, 8);
    // 8 rows * 20 + 16 padding + 2 borders
    expect(t.el.style.height).toBe('178px');
    expect(t.el.style.overflowY).toBe('auto');
  });

  it('shrinks back when the text is cleared', () => {
    const t = textarea(400);
    fitTextarea(t.el);
    t.setNeeded(36);
    fitTextarea(t.el);
    expect(t.el.style.height).toBe('38px');
  });
});
