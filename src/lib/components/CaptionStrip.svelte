<script lang="ts">
  // Vertical layout, caption buttons "above the page": a thin draggable strip with the page title.
  import { shell } from "../shell.svelte";
  import CaptionButtons from "./CaptionButtons.svelte";
</script>

<div class="strip" class:mac={shell.macCaptions}>
  {#if shell.macCaptions}<CaptionButtons />{/if}
  {#if shell.focusMode}
    <button class="exit" title={`Zakończ tryb skupienia${shell.keyHint("focusMode")}`} onclick={() => shell.toggleFocusMode()}>Zakończ tryb skupienia</button>
  {/if}
  <span class="title" data-tauri-drag-region>{shell.page?.title || shell.page?.url || "Nowa karta"}</span>
  {#if !shell.macCaptions}<CaptionButtons />{/if}
</div>

<style>
  /* Bleeds over .main's right padding so the buttons sit flush in the window corner (Fitts, Snap Layouts). */
  .strip { display: flex; align-items: center; height: var(--caption-h); min-width: 0; margin-right: calc(-1 * var(--gap)); }
  .strip.mac { margin-right: 0; }
  .strip.mac .title { justify-content: center; }
  .exit { flex: none; margin-left: 4px; padding: 3px 8px; border-radius: var(--radius-field); color: var(--muted); font-size: 12px; }
  .exit:hover { background: var(--hover); color: var(--text); }
  .title {
    flex: 1; align-self: stretch; display: flex; align-items: center; padding: 0 10px; min-width: 0;
    color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
</style>
