<script lang="ts">
  // The rectangle where the native page views are placed. Its size and position are reported to Rust.
  // In a split view (D-018) Rust places two pages inside it (snapshot `panes`); the UI draws what lies between
  // and around them: the divider in the gap, the focus ring in each page's margin, and an empty-page prompt.
  import { onDestroy, onMount } from "svelte";
  import type { PaneInfo } from "../bindings/PaneInfo";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";

  // Mirror SPLIT_GAP / PANE_INSET in browser.rs (Rust computes the page rectangles).
  const GAP = 8;
  const INSET = 2;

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

  const split = $derived(shell.panes.length === 2);
  const left = $derived(shell.panes[0]);
  const tabOf = (p: PaneInfo) => shell.tabs.find((t) => t.id === p.tab);
  /** Outer box of a page (its rectangle plus the margin the ring is drawn in). */
  const outer = (p: PaneInfo) => ({ x: p.rect.x - INSET, y: p.rect.y - INSET, w: p.rect.width + 2 * INSET, h: p.rect.height + 2 * INSET });

  // ---- divider drag ----
  let dragging = $state(false);
  let pending = 0;
  function down(e: PointerEvent) {
    if (e.button !== 0 || !left) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragging = true;
  }
  function move(e: PointerEvent) {
    if (!dragging || !left) return;
    const c = shell.contentRect;
    const ratio = ((e.clientX - c.x - GAP / 2) / Math.max(1, c.width - GAP)) * 1000;
    const tab = left.tab;
    cancelAnimationFrame(pending);
    pending = requestAnimationFrame(() => void shell.setSplitRatio(tab, Math.min(800, Math.max(200, ratio))));
  }
  function key(e: KeyboardEvent) {
    const s = left && shell.splitOf(left.tab);
    if (!s || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
    e.preventDefault();
    void shell.setSplitRatio(s.left, s.ratio + (e.key === "ArrowRight" ? 50 : -50));
  }
</script>

<div class="slot" bind:this={slot}>
  {#if !split && !shell.page?.url}
    <div class="empty">
      <p class="big">Dokąd dziś?</p>
      <p>Wpisz adres albo frazę do wyszukania w pasku adresu.</p>
    </div>
  {/if}
</div>

{#if split && left}
  {#each shell.panes as p (p.tab)}
    {@const o = outer(p)}
    {@const t = tabOf(p)}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="pane"
      class:focused={p.tab === shell.activeId}
      style:left="{o.x}px"
      style:top="{o.y}px"
      style:width="{o.w}px"
      style:height="{o.h}px"
      title={t ? `${t.title || hostOf(t.url) || "Nowa karta"}` : undefined}
      onclick={() => shell.activate(p.tab)}
    >
      {#if t && !t.url}
        <div class="empty">
          <p class="big">Dokąd dziś?</p>
          <p>Wpisz adres w pasku adresu: otworzy się w tej części.</p>
        </div>
      {/if}
    </div>
  {/each}
  <button
    type="button"
    class="divider"
    class:dragging
    aria-label={`Podział stron ${Math.round((shell.splitOf(left.tab)?.ratio ?? 500) / 10)}% / ${100 - Math.round((shell.splitOf(left.tab)?.ratio ?? 500) / 10)}%: przeciągnij lub użyj strzałek`}
    style:left="{left.rect.x + left.rect.width + INSET}px"
    style:top="{left.rect.y - INSET}px"
    style:width="{GAP}px"
    style:height="{left.rect.height + 2 * INSET}px"
    onpointerdown={down}
    onpointermove={move}
    onpointerup={() => (dragging = false)}
    onpointercancel={() => (dragging = false)}
    onkeydown={key}
  ><span class="grip"></span></button>
{/if}

<style>
  .slot { position: relative; min-height: 0; min-width: 0; background: var(--chrome-2); border: 1px solid var(--line); }
  .empty { position: absolute; inset: 0; display: grid; place-content: center; text-align: center; color: var(--muted); padding: 16px; }
  .big { font-size: 28px; font-weight: 600; color: var(--text); margin: 0 0 6px; letter-spacing: -0.01em; }
  p { margin: 0; }

  /* Split view: the native pages sit inside these boxes, 2 px in; only the margin (ring) and empty pages show. */
  .pane { position: fixed; z-index: 1; border-radius: 6px; box-shadow: inset 0 0 0 1px var(--line); }
  .pane.focused { box-shadow: inset 0 0 0 2px var(--accent); }
  .divider {
    position: fixed; z-index: 1; cursor: col-resize; display: grid; place-items: center; touch-action: none;
    border-radius: 4px; padding: 0;
  }
  .divider:hover, .divider.dragging, .divider:focus-visible { background: var(--hover); outline: none; }
  .grip { width: 2px; height: 32px; border-radius: 1px; background: var(--muted); opacity: 0.6; }
  .divider:hover .grip, .divider.dragging .grip { background: var(--accent); opacity: 1; }
</style>
