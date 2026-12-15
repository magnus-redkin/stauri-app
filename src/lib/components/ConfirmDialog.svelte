<!--
  A small confirmation dialog, with an optional checkbox.

  Used for deletions: a message can be deleted for everyone when status-go allows
  it, and for this profile only otherwise, so the dialog offers "Delete for
  everyone" as a tick rather than two menu items. Without the checkbox the
  dialog is a plain "are you sure?".

  The caller closes the dialog when the action finishes; the component only
  reports the answer.
-->
<script lang="ts">
  let {
    title,
    message = '',
    checkbox,
    confirmLabel,
    cancelLabel = 'Cancel',
    destructive = false,
    onConfirm,
    onCancel,
  }: {
    title: string;
    message?: string;
    /** Tick offered above the buttons; `checked` is its initial state. */
    checkbox?: { label: string; checked?: boolean };
    confirmLabel: string;
    cancelLabel?: string;
    /** Paints the confirm button in the destructive colour. */
    destructive?: boolean;
    onConfirm: (checked: boolean) => void;
    onCancel: () => void;
  } = $props();

  // The initial state of the tick is all this component needs from `checkbox`:
  // the answer is reported back on confirm, and the caller closes the dialog.
  // svelte-ignore state_referenced_locally
  let checked = $state(checkbox?.checked ?? false);

  function confirm() {
    onConfirm(checkbox ? checked : false);
  }

  $effect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onCancel();
      else if (e.key === 'Enter') confirm();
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
    class="w-full max-w-sm rounded-xl border border-border bg-card p-5 shadow-lg"
  >
    <h2 class="text-lg font-semibold text-foreground">{title}</h2>
    {#if message}
      <p class="mt-2 text-sm text-muted-foreground">{message}</p>
    {/if}

    {#if checkbox}
      <label class="mt-4 flex items-center gap-2 text-sm text-foreground">
        <input type="checkbox" bind:checked class="h-4 w-4 rounded border-input" />
        {checkbox.label}
      </label>
    {/if}

    <div class="mt-5 flex justify-end gap-2">
      <button
        onclick={onCancel}
        class="rounded-md border border-border px-4 py-2 text-sm hover:bg-secondary"
      >
        {cancelLabel}
      </button>
      <button
        onclick={confirm}
        class="rounded-md px-4 py-2 text-sm font-medium {destructive
          ? 'bg-destructive text-white'
          : 'bg-primary text-primary-foreground'}"
      >
        {confirmLabel}
      </button>
    </div>
  </div>
</div>
