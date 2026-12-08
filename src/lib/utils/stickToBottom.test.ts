// @vitest-environment happy-dom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { isNearBottom, stickToBottom } from './stickToBottom';

/** A viewport whose geometry the test controls; happy-dom does no layout. */
function fakeViewport(scrollHeight: number, clientHeight: number, scrollTop = 0) {
  const el = document.createElement('div');
  el.appendChild(document.createElement('div'));
  let height = scrollHeight;
  let top = scrollTop;
  Object.defineProperty(el, 'scrollHeight', { get: () => height });
  Object.defineProperty(el, 'clientHeight', { get: () => clientHeight });
  Object.defineProperty(el, 'scrollTop', {
    get: () => top,
    // A real browser clamps scrollTop to the scrollable range.
    set: (v: number) => {
      top = Math.max(0, Math.min(v, height - clientHeight));
    },
  });
  return {
    el,
    grow(by: number) {
      height += by;
    },
    scrollTo(v: number) {
      el.scrollTop = v;
      el.dispatchEvent(new Event('scroll'));
    },
  };
}

/** Captures ResizeObserver callbacks so a test can fire "the content grew". */
let resizeCallbacks: Array<() => void> = [];
class FakeResizeObserver {
  constructor(cb: () => void) {
    resizeCallbacks.push(cb);
  }
  observe() {}
  disconnect() {}
}
const fireResize = () => resizeCallbacks.forEach((cb) => cb());

describe('isNearBottom', () => {
  it('true at the bottom and within the threshold, false above it', () => {
    expect(isNearBottom(fakeViewport(1000, 400, 600).el)).toBe(true);
    expect(isNearBottom(fakeViewport(1000, 400, 550).el)).toBe(true);
    expect(isNearBottom(fakeViewport(1000, 400, 100).el)).toBe(false);
  });
});

describe('stickToBottom', () => {
  beforeEach(() => {
    resizeCallbacks = [];
    vi.stubGlobal('ResizeObserver', FakeResizeObserver);
  });
  afterEach(() => vi.unstubAllGlobals());

  it('follows the content while pinned: late images do not hide the last message', () => {
    const v = fakeViewport(1000, 400, 600);
    const stick = stickToBottom(v.el);
    v.grow(300); // an avatar loaded after the messages were set
    fireResize();
    expect(v.el.scrollTop).toBe(900);
    expect(stick.pinned).toBe(true);
    stick.destroy();
  });

  it('does not drag a reader who scrolled up', () => {
    const v = fakeViewport(1000, 400, 600);
    const onPinnedChange = vi.fn();
    const stick = stickToBottom(v.el, { onPinnedChange });
    v.scrollTo(100);
    expect(stick.pinned).toBe(false);
    expect(onPinnedChange).toHaveBeenLastCalledWith(false);

    v.grow(300); // a new message arrived
    fireResize();
    expect(v.el.scrollTop).toBe(100);
    stick.destroy();
  });

  it('pin() returns to the bottom and resumes following', () => {
    const v = fakeViewport(1000, 400, 600);
    const onPinnedChange = vi.fn();
    const stick = stickToBottom(v.el, { onPinnedChange });
    v.scrollTo(100);
    stick.pin();
    expect(v.el.scrollTop).toBe(600);
    expect(stick.pinned).toBe(true);
    expect(onPinnedChange).toHaveBeenLastCalledWith(true);

    v.grow(200);
    fireResize();
    expect(v.el.scrollTop).toBe(800);
    stick.destroy();
  });

  it('scrolling back near the bottom pins again', () => {
    const v = fakeViewport(1000, 400, 600);
    const stick = stickToBottom(v.el);
    v.scrollTo(100);
    v.scrollTo(560);
    expect(stick.pinned).toBe(true);
    stick.destroy();
  });

  it('works without ResizeObserver: pin() still scrolls', () => {
    vi.stubGlobal('ResizeObserver', undefined);
    const v = fakeViewport(1000, 400, 0);
    const stick = stickToBottom(v.el);
    stick.pin();
    expect(v.el.scrollTop).toBe(600);
    stick.destroy();
  });
});
