<script lang="ts">
  // Pinned tabs (icon tiles) and the other tabs (rows). Click activates, middle click closes, right click opens
  // the tab menu, drag reorders within its group (pinned tabs always stay first; Rust enforces it too).
  import type { TabInfo } from "../bindings/TabInfo";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import Favicon from "./Favicon.svelte";
  import Icon from "./Icon.svelte";

  let { compact = false }: { compact?: boolean } = $props();

  const label = (t: TabInfo) => (t.crashed ? "Strona przestała działać" : t.title || hostOf(t.url) || t.url || "Nowa karta");

  // ---- drag to reorder ----
  let drag = $state<{ id: number; pinned: boolean; startY: number; startX: number; moved: boolean; over: number } | null>(null);
  let groups: Record<"pinned" | "rows", HTMLElement | undefined> = $state({ pinned: undefined, rows: undefined });

  function down(e: PointerEvent, t: TabInfo) {
    if (e.button !== 0 || (e.target as HTMLElement).closest(".x")) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    const list = t.pinned ? shell.pinned : shell.unpinned;
    drag = { id: t.id, pinned: t.pinned, startY: e.clientY, startX: e.clientX, moved: false, over: list.findIndex((x) => x.id === t.id) };
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    if (!drag.moved && Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) < 5) return;
    drag.moved = true;
    const box = groups[drag.pinned ? "pinned" : "rows"];
    const items = box ? [...box.querySelectorAll<HTMLElement>("[data-tab]")] : [];
    // Target = first item whose centre is after the pointer (rows: vertical; tiles: reading order).
    let over = items.length - 1;
    for (let i = 0; i < items.length; i++) {
      const r = items[i]?.getBoundingClientRect();
      if (!r) continue;
      const before = drag.pinned
        ? e.clientY < r.top || (e.clientY < r.bottom && e.clientX < r.left + r.width / 2)
        : e.clientY < r.top + r.height / 2;
      if (before) {
        over = i;
        break;
      }
    }
    drag.over = over;
  }

  function up(t: TabInfo) {
    const d = drag;
    drag = null;
    if (!d) return;
    if (!d.moved) {
      void shell.activate(t.id);
      return;
    }
    const offset = d.pinned ? 0 : shell.pinned.length;
    const list = d.pinned ? shell.pinned : shell.unpinned;
    if (list.findIndex((x) => x.id === d.id) !== d.over) void shell.move(d.id, offset + d.over);
  }

  function key(e: KeyboardEvent, t: TabInfo) {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      void shell.activate(t.id);
    } else if (e.key === "Delete") {
      void shell.close(t.id);
    } else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
      e.preventDefault();
      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
      void shell.openMenu(t.id, r.left + 24, r.bottom);
    }
  }

  function aux(e: MouseEvent, t: TabInfo) {
    if (e.button === 1) {
      e.preventDefault();
      void shell.close(t.id);
    }
  }

  function menu(e: MouseEvent, t: TabInfo) {
    e.preventDefault();
    void shell.openMenu(t.id, e.clientX, e.clientY);
  }
</script>

{#snippet tab(t: TabInfo, tile: boolean)}
  <div
    data-tab={t.id}
    class={tile ? "tile" : "row"}
    class:compact
    class:active={t.id === shell.activeId}
    class:unloaded={!t.live && t.id !== shell.activeId}
    class:dragging={drag?.moved && drag.id === t.id}
    role="tab"
    tabindex={t.id === shell.activeId ? 0 : -1}
    aria-selected={t.id === shell.activeId}
    title={`${label(t)}${t.url ? `\n${t.url}` : ""}`}
    onpointerdown={(e) => down(e, t)}
    onpointermove={move}
    onpointerup={() => up(t)}
    onpointercancel={() => (drag = null)}
    onauxclick={(e) => aux(e, t)}
    oncontextmenu={(e) => menu(e, t)}
    onkeydown={(e) => key(e, t)}
  >
    <Favicon tab={t} />
    {#if !tile && !compact}
      <span class="t">{label(t)}</span>
      <button class="x" tabindex="-1" aria-label={`Zamknij kartę ${label(t)}`} onclick={() => shell.close(t.id)}><Icon name="close" /></button>
    {/if}
  </div>
{/snippet}

<div class="tabs" role="tablist" aria-label="Karty" aria-orientation="vertical">
  {#if shell.pinned.length}
    <div class="pinned" class:compact bind:this={groups.pinned} aria-label="Przypięte karty">
      {#each shell.pinned as t, i (t.id)}
        {#if drag?.moved && drag.pinned && drag.over === i && drag.id !== t.id}<span class="drop tile-drop"></span>{/if}
        {@render tab(t, true)}
      {/each}
    </div>
  {/if}
  <div class="rows" bind:this={groups.rows}>
    {#each shell.unpinned as t, i (t.id)}
      {#if drag?.moved && !drag.pinned && drag.over === i && drag.id !== t.id}<span class="drop"></span>{/if}
      {@render tab(t, false)}
    {/each}
  </div>
  <button class="row new" class:compact onclick={() => shell.newTab()} title="Nowa karta (Ctrl+T)">
    <Icon name="plus" />{#if !compact}<span class="t">Nowa karta</span>{/if}
  </button>
</div>

<style>
  .tabs { display: flex; flex-direction: column; gap: 2px; min-height: 0; overflow: auto; }
  .pinned { display: grid; grid-template-columns: repeat(auto-fill, minmax(40px, 1fr)); gap: 4px; padding-bottom: 6px; margin-bottom: 4px; border-bottom: 1px solid var(--line); }
  .pinned.compact { grid-template-columns: 1fr; }
  .rows { display: flex; flex-direction: column; gap: 2px; }
  .row, .tile {
    display: flex; align-items: center; gap: 9px; height: var(--tab-h); padding: 0 8px; border-radius: var(--radius-tab);
    position: relative; color: var(--text); width: 100%; text-align: left; cursor: default; touch-action: none;
  }
  .tile { justify-content: center; padding: 0; background: var(--hover); }
  .row.compact { justify-content: center; padding: 0; }
  .row:hover, .tile:hover { background: var(--hover); }
  .active, .active:hover { background: var(--surface); }
  .row.active::before {
    content: ""; position: absolute; left: -6px; top: 8px; bottom: 8px; width: 3px; border-radius: 0 3px 3px 0;
    background: var(--accent); box-shadow: 0 0 10px var(--accent);
  }
  .tile.active { box-shadow: inset 0 -2px 0 var(--accent); }
  .unloaded .t { color: var(--muted); }
  .dragging { opacity: 0.5; }
  .drop { height: 2px; margin: -1px 8px; background: var(--accent); border-radius: 1px; }
  .tile-drop { width: 2px; height: auto; margin: 4px -3px; }
  .new { color: var(--muted); }
  .new:hover { color: var(--text); }
  .t { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .x { width: 20px; height: 20px; border-radius: 4px; display: grid; place-items: center; color: var(--muted); opacity: 0; }
  .row:hover .x, .row.active .x, .row:focus-visible .x { opacity: 1; }
  .x:hover { background: var(--hover); color: var(--text); }
  .x :global(svg) { width: 12px; height: 12px; }
</style>
