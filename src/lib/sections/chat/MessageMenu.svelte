<!--
  Message actions: a menu at a screen point.

  Opened from the right mouse button (at the cursor) or from the "⋯" button on a
  message (under the button), so desktop and touch screens get the same actions.
  The menu is `position: fixed` and is moved back inside the window when it would
  overflow an edge — a message near the bottom opens its menu upwards.

  A click anywhere outside, Escape, or picking an item closes it.
-->
<script lang="ts" module>
  /** One menu item. */
  export interface MenuItem {
    label: string;
    onSelect: () => void;
    /** Shown in the destructive colour: deletion. */
    destructive?: boolean;
  }
</script>

<script lang="ts">
  import { i18n } from '$lib/i18n';

  let {
    x,
    y,
    items,
    onClose,
  }: { x: number; y: number; items: MenuItem[]; onClose: () => void } = $props();

  let menuEl = $state<HTMLDivElement | null>(null);
  let left = $state(0);
  let top = $state(0);

  /** Keeps the menu inside the window; re-run when the point or the items change. */
  $effect(() => {
    const margin = 8;
    let nx = x;
    let ny = y;
    if (menuEl) {
      const w = menuEl.offsetWidth;
      const h = menuEl.offsetHeight;
      if (nx + w + margin > window.innerWidth) nx = Math.max(margin, window.innerWidth - w - margin);
      if (ny + h + margin > window.innerHeight) ny = Math.max(margin, ny - h);
    }
    left = Math.max(margin, nx);
    top = Math.max(margin, ny);
  });

  $effect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  function pick(item: MenuItem) {
    onClose();
    item.onSelect();
  }
</script>

<!-- The backdrop catches the outside click; it is transparent and covers the window. -->
<button
  class="fixed inset-0 z-40 cursor-default"
  aria-label={i18n.t('Close')}
  onclick={onClose}
  oncontextmenu={(e) => {
    e.preventDefault();
    onClose();
  }}
></button>

<div
  bind:this={menuEl}
  role="menu"
  aria-label={i18n.t('Message actions')}
  class="fixed z-50 min-w-[11rem] rounded-md border border-border bg-card py-1 text-sm shadow-md"
  style="left: {left}px; top: {top}px"
>
  {#each items as item (item.label)}
    <button
      role="menuitem"
      onclick={() => pick(item)}
      class="block w-full px-3 py-2 text-left hover:bg-secondary {item.destructive ? 'text-destructive' : 'text-foreground'}"
    >
      {item.label}
    </button>
  {/each}
</div>
