/**
 * Svelte action: a textarea grows with its text, up to a limit, then scrolls.
 *
 * @example
 * ```svelte
 * <textarea rows="1" bind:value={text} use:autoGrow={text}></textarea>
 * ```
 *
 * @remarks
 * The parameter is the bound value. It is there so the height also follows a
 * change made in code — the field is cleared after sending, or filled with the
 * text of a message being edited — which fires no `input` event.
 *
 * The height is computed from `scrollHeight` after collapsing the field to
 * `auto`: that is the height the text needs. With `box-sizing: border-box` (what
 * Tailwind sets) the borders are added on top, since `scrollHeight` excludes them.
 */

/** Rows the field grows to before it starts scrolling. */
export const AUTO_GROW_MAX_ROWS = 8;

/** Fallback when the computed `line-height` is `normal`. */
const FALLBACK_LINE_PX = 20;

/**
 * Sets the field's height for its current text.
 *
 * @param node - The textarea.
 * @param maxRows - Rows before scrolling starts.
 */
export function fitTextarea(node: HTMLTextAreaElement, maxRows = AUTO_GROW_MAX_ROWS): void {
  const style = getComputedStyle(node);
  const px = (v: string) => parseFloat(v) || 0;
  const line = px(style.lineHeight) || FALLBACK_LINE_PX;
  const padding = px(style.paddingTop) + px(style.paddingBottom);
  const borders = px(style.borderTopWidth) + px(style.borderBottomWidth);
  const max = line * maxRows + padding + borders;

  node.style.height = 'auto';
  const needed = node.scrollHeight + borders;
  node.style.height = `${Math.min(needed, max)}px`;
  node.style.overflowY = needed > max ? 'auto' : 'hidden';
}

/**
 * The action itself.
 *
 * @param node - The textarea.
 * @param _value - The bound value; only its changes matter.
 */
export function autoGrow(node: HTMLTextAreaElement, _value?: string) {
  const onInput = () => fitTextarea(node);
  node.addEventListener('input', onInput);
  fitTextarea(node);
  return {
    update() {
      // The bound value may reach the DOM in the same flush, after this call.
      queueMicrotask(() => fitTextarea(node));
    },
    destroy() {
      node.removeEventListener('input', onInput);
    },
  };
}
