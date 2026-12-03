<script lang="ts">
  // The current page as a tab-shaped row. Real tabs (many pages, order, pinning) are Stage 4.
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";
  let { compact = false }: { compact?: boolean } = $props();
  const host = $derived.by(() => {
    try {
      return shell.page ? new URL(shell.page.url).host : "";
    } catch {
      return "";
    }
  });
</script>

{#if shell.page}
  <div class="tab" class:compact role="tab" aria-selected="true" title={shell.page.title || shell.page.url}>
    <span class="fav" class:loading={shell.page.loading}>{#if shell.page.crashed}<Icon name="warning" />{:else}{(host[0] ?? "•").toUpperCase()}{/if}</span>
    {#if !compact}
      <span class="t">{shell.page.crashed ? "Strona przestała działać" : shell.page.title || host || shell.page.url}</span>
      <button class="x" aria-label="Zamknij stronę" onclick={() => shell.closePage()}><Icon name="close" /></button>
    {/if}
  </div>
{/if}
<button class="tab new" class:compact disabled title="Wiele kart pojawi się w Etapie 4">
  <Icon name="plus" />{#if !compact}<span class="t">Nowa karta</span>{/if}
</button>

<style>
  .tab {
    display: flex; align-items: center; gap: 9px; height: var(--tab-h); padding: 0 8px; border-radius: var(--radius-tab);
    position: relative; color: var(--text); width: 100%; text-align: left;
  }
  .tab.compact { justify-content: center; padding: 0; }
  .tab[aria-selected="true"] { background: var(--surface); }
  .tab[aria-selected="true"]::before {
    content: ""; position: absolute; left: -6px; top: 8px; bottom: 8px; width: 3px; border-radius: 0 3px 3px 0;
    background: var(--accent); box-shadow: 0 0 10px var(--accent);
  }
  .tab.new { color: var(--muted); }
  .tab.new:disabled { opacity: 0.55; cursor: default; }
  .t { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .fav {
    width: 16px; height: 16px; border-radius: 4px; display: grid; place-items: center; flex: none;
    font: 600 10px/1 var(--font-text); background: var(--line); color: var(--text);
  }
  .fav.loading { animation: pulse 1s ease-in-out infinite alternate; }
  @keyframes pulse { to { background: var(--accent); color: var(--accent-ink); } }
  :global(:root[data-animations="false"]) .fav.loading { animation: none; background: var(--accent); }
  @media (prefers-reduced-motion: reduce) { .fav.loading { animation: none; background: var(--accent); } }
  .x { width: 20px; height: 20px; border-radius: 4px; display: grid; place-items: center; color: var(--muted); }
  .x:hover { background: var(--hover); color: var(--text); }
  .x :global(svg) { width: 12px; height: 12px; }
</style>
