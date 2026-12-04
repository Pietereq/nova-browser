<script lang="ts">
  import AddressBar from "./AddressBar.svelte";
  import CaptionButtons from "./CaptionButtons.svelte";
  import NavButtons from "./NavButtons.svelte";
  import { shell } from "../shell.svelte";

  /** False when the bar sits at the bottom: the caption buttons then stay in the strip above the page (D-027). */
  let { captions = true }: { captions?: boolean } = $props();
</script>

<div class="topbar">
  {#if captions && shell.macCaptions}<CaptionButtons />{/if}
  <NavButtons />
  <div class="addr"><AddressBar compact /></div>
  <span class="drag" data-tauri-drag-region></span>
  {#if captions && !shell.macCaptions}<CaptionButtons />{/if}
</div>

<style>
  .topbar { display: flex; align-items: center; gap: 2px; height: var(--topbar-h); padding-left: 6px; min-width: 0; }
  .addr { flex: 1 1 760px; max-width: 760px; min-width: 160px; margin-left: 6px; }
  .drag { flex: 1 1 24px; align-self: stretch; min-width: 24px; }
</style>
