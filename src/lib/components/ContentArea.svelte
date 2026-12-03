<script lang="ts">
  // The rectangle where the native page view is placed. Its size and position are reported to Rust.
  import { onDestroy, onMount } from "svelte";
  import { shell } from "../shell.svelte";

  let slot: HTMLDivElement | undefined = $state();
  let ro: ResizeObserver | undefined;
  let frame = 0;

  function report() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      const r = slot?.getBoundingClientRect();
      if (r) shell.setContentRect({ x: r.left, y: r.top, width: r.width, height: r.height });
    });
  }
  onMount(() => {
    ro = new ResizeObserver(report);
    if (slot) ro.observe(slot);
    ro.observe(document.documentElement); // position changes (sidebar width) without a size change
    report();
  });
  onDestroy(() => ro?.disconnect());
</script>

<div class="slot" bind:this={slot}>
  {#if !shell.page?.url}
    <div class="empty">
      <p class="big">Dokąd dziś?</p>
      <p>Wpisz adres albo frazę do wyszukania w pasku adresu.</p>
    </div>
  {/if}
</div>

<style>
  .slot { position: relative; min-height: 0; min-width: 0; background: var(--chrome-2); border: 1px solid var(--line); }
  .empty { position: absolute; inset: 0; display: grid; place-content: center; text-align: center; color: var(--muted); }
  .big { font-size: 28px; font-weight: 600; color: var(--text); margin: 0 0 6px; letter-spacing: -0.01em; }
  p { margin: 0; }
</style>
