<script lang="ts">
  // Vertical layout, caption buttons "above the page": a thin draggable strip with the page title.
  import { shell } from "../shell.svelte";
  import AddressBar from "./AddressBar.svelte";
  import CaptionButtons from "./CaptionButtons.svelte";
  import NavButtons from "./NavButtons.svelte";
  // The hidden vertical sidebar holds the address field: it moves up here so it is always in reach (D-033).
  const address = $derived(shell.layout === "vertical" && shell.autoHide && !shell.focusMode);
</script>

<div class="strip" class:mac={shell.macCaptions}>
  {#if shell.macCaptions}<CaptionButtons />{/if}
  {#if shell.focusMode}
    <button class="exit" title={`Zakończ tryb skupienia${shell.keyHint("focusMode")}`} onclick={() => shell.toggleFocusMode()}>Zakończ tryb skupienia</button>
  {/if}
  {#if address}
    <NavButtons />
    <div class="addr" data-nova="strip-address"><AddressBar compact /></div>
    <span class="drag" data-tauri-drag-region></span>
  {:else}
  <span class="title" data-tauri-drag-region>{shell.page?.title || shell.page?.url || "Nowa karta"}</span>
  {/if}
  {#if !shell.macCaptions}<CaptionButtons />{/if}
</div>

<style>
  /* Bleeds over .main's right padding so the buttons sit flush in the window corner (Fitts, Snap Layouts). */
  .strip { display: flex; align-items: center; height: var(--caption-h); min-width: 0; margin-right: calc(-1 * var(--gap)); }
  .strip.mac { margin-right: 0; }
  .strip.mac .title { justify-content: center; }
  .addr { flex: 1 1 auto; min-width: 140px; margin-left: 4px; }
  .drag { flex: 0 0 14px; align-self: stretch; }
  .strip:has(.addr) { height: calc(var(--caption-h) + 6px); }
  .exit { flex: none; margin-left: 4px; padding: 3px 8px; border-radius: var(--radius-field); color: var(--muted); font-size: 12px; }
  .exit:hover { background: var(--hover); color: var(--text); }
  .title {
    flex: 1; align-self: stretch; display: flex; align-items: center; padding: 0 10px; min-width: 0;
    color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
</style>
