<script lang="ts">
  // Vertical layout, caption buttons "above the page": a thin draggable strip with the page title.
  import { shell } from "../shell.svelte";
  import CaptionButtons from "./CaptionButtons.svelte";
</script>

<div class="strip">
  <span class="title" data-tauri-drag-region>{shell.page?.title || shell.page?.url || "Nowa karta"}</span>
  <CaptionButtons />
</div>

<style>
  /* Bleeds over .main's right padding so the buttons sit flush in the window corner (Fitts, Snap Layouts). */
  .strip { display: flex; align-items: center; height: var(--caption-h); min-width: 0; margin-right: -8px; }
  .title {
    flex: 1; align-self: stretch; display: flex; align-items: center; padding: 0 10px; min-width: 0;
    color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
</style>
