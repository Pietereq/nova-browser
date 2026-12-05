<script lang="ts">
  // The downloads button with a progress ring while files are coming in (sidebar footer and top bar, D-031).
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  const busy = $derived(shell.activeDownloads.length);
  const label = $derived(`Biblioteka: pobrane${shell.keyHint("downloads")}${busy ? `, trwa: ${busy}` : ""}`);
</script>

<button class="icon-btn dl" class:busy={busy > 0} data-nova="downloads-button" aria-label={label} title={label} onclick={() => shell.switchOverlay("downloads")}>
  <Icon name="download" />
  {#if busy}
    <svg class="ring" viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="8.5" pathLength="100" stroke-dasharray={shell.downloadProgress === null ? "25 75" : `${Math.max(4, shell.downloadProgress * 100)} 100`} class:spin={shell.downloadProgress === null} /></svg>
  {/if}
</button>

<style>
  .dl { position: relative; }
  .dl.busy { color: var(--accent); }
  .ring { position: absolute; inset: 2px; width: calc(100% - 4px); height: calc(100% - 4px); rotate: -90deg; pointer-events: none; }
  .ring circle { fill: none; stroke: var(--accent); stroke-width: 1.6; stroke-linecap: round; transition: stroke-dasharray 0.3s; }
  .ring .spin { animation: ring-spin 1.2s linear infinite; transform-origin: center; }
  @keyframes ring-spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .ring .spin { animation: none; } }
</style>
