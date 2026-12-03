<script lang="ts">
  // Page icon: the site's favicon when known, otherwise the first letter of the host.
  import type { TabInfo } from "../bindings/TabInfo";
  import { hostOf } from "../messages";
  import Icon from "./Icon.svelte";
  let { tab }: { tab: TabInfo } = $props();
  const letter = $derived((hostOf(tab.url)[0] ?? "").toUpperCase());
</script>

<span class="fav" class:loading={tab.loading} class:letter={!tab.favicon || tab.crashed}>
  {#if tab.crashed}<Icon name="warning" />
  {:else if tab.favicon}<img src={tab.favicon} alt="" />
  {:else if letter}{letter}
  {:else}<Icon name="globe" />{/if}
</span>

<style>
  .fav { width: 16px; height: 16px; flex: none; display: grid; place-items: center; border-radius: 4px; position: relative; }
  .fav img { width: 16px; height: 16px; border-radius: 3px; }
  .letter { font: 600 10px/1 var(--font-text); background: var(--line); color: var(--text); }
  .letter :global(svg.i) { width: 12px; height: 12px; }
  .loading::after {
    content: ""; position: absolute; inset: -3px; border-radius: 50%;
    border: 2px solid transparent; border-top-color: var(--accent); animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  :global(:root[data-animations="false"]) .loading::after { animation: none; border-color: var(--accent); }
  @media (prefers-reduced-motion: reduce) { .loading::after { animation: none; border-color: var(--accent); } }
</style>
