/**
 * Keeps a scrollable feed pinned to its bottom while the user is reading the end.
 *
 * @remarks
 * Scrolling once after new messages are set is not enough: avatars, images and
 * long text lay out after that moment, the feed grows, and the last message ends
 * up below the edge. Here a `ResizeObserver` watches the content instead, so every
 * growth is followed while the feed is pinned.
 *
 * The feed is pinned while the user is near the bottom. Scrolling up unpins it,
 * so new messages do not drag a reader away from the history they are reading;
 * the caller can show a "new messages" button and call {@link StickToBottom.pin}.
 */

/** Distance from the bottom, in pixels, that still counts as "at the bottom". */
export const NEAR_BOTTOM_PX = 80;

/**
 * Whether an element is scrolled to (or near) its bottom.
 *
 * @param el - Scrollable element.
 * @param threshold - Tolerance in pixels.
 * @returns `true` when the remaining scroll distance is within the threshold.
 */
export function isNearBottom(el: HTMLElement, threshold = NEAR_BOTTOM_PX): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight <= threshold;
}

/** Handle returned by {@link stickToBottom}. */
export interface StickToBottom {
  /** Whether the feed currently follows its bottom. */
  readonly pinned: boolean;
  /** Pins the feed and scrolls to the bottom now: chat opened, own message sent. */
  pin(): void;
  /** Stops observing; call when the feed is unmounted. */
  destroy(): void;
}

/** Options for {@link stickToBottom}. */
export interface StickToBottomOptions {
  /** Called when the pinned state changes, with the new value. */
  onPinnedChange?: (pinned: boolean) => void;
  /** Tolerance in pixels, see {@link NEAR_BOTTOM_PX}. */
  threshold?: number;
}

/**
 * Starts following the bottom of a scrollable element.
 *
 * @param viewport - The element that scrolls (ScrollArea's viewport).
 * @param options - Callback and tolerance.
 * @returns A handle to pin explicitly and to stop observing.
 * @remarks
 * The content is observed through the viewport's children: the viewport itself
 * keeps its size when messages are added, only its content grows. Starts pinned —
 * a feed opens at its end.
 */
export function stickToBottom(
  viewport: HTMLElement,
  options: StickToBottomOptions = {}
): StickToBottom {
  const threshold = options.threshold ?? NEAR_BOTTOM_PX;
  let pinned = true;

  const setPinned = (next: boolean) => {
    if (next === pinned) return;
    pinned = next;
    options.onPinnedChange?.(next);
  };

  const toBottom = () => {
    viewport.scrollTop = viewport.scrollHeight;
  };

  // A programmatic scroll fires `scroll` too; it lands at the bottom, so the
  // check below keeps the feed pinned rather than flipping it.
  const onScroll = () => setPinned(isNearBottom(viewport, threshold));
  viewport.addEventListener('scroll', onScroll, { passive: true });

  let observer: ResizeObserver | null = null;
  if (typeof ResizeObserver !== 'undefined') {
    observer = new ResizeObserver(() => {
      if (pinned) toBottom();
    });
    observer.observe(viewport);
    for (const child of Array.from(viewport.children)) observer.observe(child);
  }

  return {
    get pinned() {
      return pinned;
    },
    pin() {
      setPinned(true);
      toBottom();
    },
    destroy() {
      viewport.removeEventListener('scroll', onScroll);
      observer?.disconnect();
      observer = null;
    },
  };
}
