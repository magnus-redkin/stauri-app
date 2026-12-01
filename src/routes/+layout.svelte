<script lang="ts">
  import "../app.css";
  import { onMount } from "svelte";
  import { uiState } from "$lib/stores/uiStore.svelte";
  import { publishTheme } from "$lib/utils/pluginTheme";
  let { children } = $props();

  // The plugin bridge answers `theme` from Rust, which cannot read CSS: the
  // document pushes the computed tokens whenever the theme changes. The dApps
  // section may not even be open, so this lives at the root.
  $effect(() => {
    void uiState.theme;
    void publishTheme();
  });

  /**
   * Suppresses the webview's built-in context menu (Back, Reload, Inspect).
   *
   * Reloading the webview loses the login session: afterwards the password is no
   * longer accepted ("Login timeout: no response from backend") and signing in
   * only works after restarting the app.
   *
   * @remarks
   * The listener runs in the capture phase so it fires before component handlers.
   * Input fields and editable regions are exempt: on Android a long press there
   * opens the "Paste" menu, without which no text (invite key, address) can be
   * pasted. The listener itself only handles the event, it does not provide a
   * context menu of its own.
   */
  onMount(() => {
    const block = (e: Event) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest('input, textarea, [contenteditable="true"], [contenteditable=""]')) {
        return;
      }
      e.preventDefault();
    };
    document.addEventListener("contextmenu", block, true);
    return () => document.removeEventListener("contextmenu", block, true);
  });
</script>

{@render children()}
