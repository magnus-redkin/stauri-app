<!--
  A modal list to pick one entry from, with a search field.

  Shared by "Forward to" in a chat and "To" in the wallet, so both look and behave
  the same. The dialog stays open while `onPick` runs and shows "Sending..." on the
  picked row; the caller closes it when done.

  A disabled entry is listed with its hint rather than hidden: a contact who shared
  no address should be visibly there, with the reason, not silently missing.
-->
<script lang="ts" module>
  /** One row of the list. */
  export interface PickItem {
    id: string;
    title: string;
    /** Second line: community, account name, address. */
    subtitle?: string;
    /** Why the row cannot be picked; shown instead of being clickable. */
    hint?: string;
    disabled?: boolean;
    /** Heading of the group the row belongs to; consecutive rows share one heading. */
    group?: string;
  }
</script>

<script lang="ts">
  import { i18n } from '$lib/i18n';

  let {
    title,
    items,
    preview = '',
    emptyText,
    busyText,
    loading = false,
    onPick,
    onClose,
  }: {
    title: string;
    items: PickItem[];
    /** Text shown above the list, e.g. the message being forwarded. */
    preview?: string;
    emptyText: string;
    /** Shown on the picked row while `onPick` runs. */
    busyText?: string;
    /** More rows are on their way; shown under the list. */
    loading?: boolean;
    onPick: (item: PickItem) => void | Promise<void>;
    onClose: () => void;
  } = $props();

  let query = $state('');
  let busyId = $state<string | null>(null);

  const shown = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return items;
    return items.filter(
      (it) => it.title.toLowerCase().includes(q) || (it.subtitle ?? '').toLowerCase().includes(q)
    );
  });

  async function pick(item: PickItem) {
    if (busyId || item.disabled) return;
    busyId = item.id;
    try {
      await onPick(item);
    } finally {
      busyId = null;
    }
  }

  $effect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !busyId) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
</script>

<div class="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
  <div
    role="dialog"
    aria-modal="true"
    aria-label={title}
    class="flex max-h-[80vh] w-full max-w-md flex-col rounded-xl border border-border bg-card p-5 shadow-lg"
  >
    <h2 class="text-lg font-semibold text-foreground">{title}</h2>
    {#if preview}
      <p class="mt-2 line-clamp-3 whitespace-pre-wrap break-words rounded-md bg-secondary/50 px-3 py-2 text-sm text-muted-foreground">
        {preview}
      </p>
    {/if}

    <input
      bind:value={query}
      placeholder={i18n.t('Search')}
      class="mt-3 rounded-md border border-input bg-background px-3 py-2 text-sm text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
    />

    <div class="mt-3 min-h-0 flex-1 overflow-y-auto">
      {#if shown.length === 0 && !loading}
        <p class="py-4 text-sm italic text-muted-foreground">{emptyText}</p>
      {:else}
        <ul>
          {#each shown as item, i (item.id)}
            {#if item.group && item.group !== shown[i - 1]?.group}
              <li class="px-2 pb-1 pt-3 text-xs font-semibold uppercase tracking-wide text-muted-foreground first:pt-0">
                {item.group}
              </li>
            {/if}
            <li class="border-b border-border/60 last:border-b-0">
              <button
                onclick={() => pick(item)}
                disabled={!!busyId || item.disabled}
                class="flex w-full items-center justify-between gap-2 px-2 py-2.5 text-left hover:bg-secondary disabled:cursor-default disabled:hover:bg-transparent {item.disabled ? 'opacity-60' : 'disabled:opacity-50'}"
              >
                <span class="min-w-0">
                  <span class="block truncate text-sm text-foreground">{item.title}</span>
                  {#if item.subtitle}
                    <span class="block truncate font-mono text-xs text-muted-foreground">{item.subtitle}</span>
                  {/if}
                  {#if item.hint}
                    <span class="block truncate text-xs italic text-muted-foreground">{item.hint}</span>
                  {/if}
                </span>
                {#if busyId === item.id && busyText}
                  <span class="shrink-0 text-xs text-muted-foreground">{busyText}</span>
                {/if}
              </button>
            </li>
          {/each}
        </ul>
        {#if loading}
          <p class="py-2 text-xs italic text-muted-foreground">{i18n.t('Loading...')}</p>
        {/if}
      {/if}
    </div>

    <div class="mt-4 flex justify-end">
      <button
        onclick={onClose}
        disabled={!!busyId}
        class="rounded-md border border-border px-4 py-2 text-sm hover:bg-secondary disabled:opacity-50"
      >
        {i18n.t('Cancel')}
      </button>
    </div>
  </div>
</div>
