<script lang="ts">
  // Tabs of the current workspace: pinned tabs (icon tiles), then rows with group headers. Click activates, middle
  // click closes, right click opens the tab or group menu. Drag reorders; dropping on a group member joins that
  // group, dropping on a group header places the tab just before the group (Rust keeps groups contiguous).
  // A split (D-018) is one row with two halves; it is dragged and dropped as a unit.
  import type { GroupInfo } from "../bindings/GroupInfo";
  import type { TabInfo } from "../bindings/TabInfo";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import Favicon from "./Favicon.svelte";
  import Icon from "./Icon.svelte";
  import { slide } from "svelte/transition";

  // A tab the user closes folds away; tabs that leave for other reasons (workspace switch) go at once.
  function tabOut(node: Element, id: number) {
    return shell.closing.has(id) ? slide(node, { duration: shell.motionMs(170) }) : { duration: 0 };
  }

  let { compact = false }: { compact?: boolean } = $props();

  const label = (t: TabInfo) => (t.crashed ? "Strona przestała działać" : t.title || hostOf(t.url) || t.url || "Nowa karta");
  const groupLabel = (g: GroupInfo) => g.name || "Grupa bez nazwy";
  const groupOf = (id: string | null) => (id ? shell.groups.find((g) => g.id === id) : undefined);

  /** Rows of the unpinned area: a header before the first member of each group, members of collapsed groups hidden. */
  type Item =
    | { kind: "tab"; tab: TabInfo; group?: GroupInfo }
    | { kind: "pair"; tab: TabInfo; right: TabInfo; group?: GroupInfo }
    | { kind: "header"; group: GroupInfo; count: number };
  const items = $derived.by(() => {
    const out: Item[] = [];
    let last: string | null = null;
    for (const t of shell.unpinned) {
      const g = groupOf(t.groupId);
      if (g && t.groupId !== last) out.push({ kind: "header", group: g, count: shell.unpinned.filter((x) => x.groupId === g.id).length });
      last = t.groupId;
      if (g?.collapsed) continue;
      const sp = shell.splitOf(t.id);
      if (sp?.right === t.id) continue; // drawn with its left half
      const right = sp ? shell.unpinned.find((x) => x.id === sp.right) : undefined;
      out.push(right ? { kind: "pair", tab: t, right, group: g } : { kind: "tab", tab: t, group: g });
    }
    return out;
  });

  // ---- drag to reorder ----
  /** `before`: the drop target element's key (`t<id>` or `h<group>`), or null for the end of the list. */
  let drag = $state<{ id: number; pinned: boolean; startY: number; startX: number; moved: boolean; before: string | null } | null>(null);
  let boxes: Record<"pinned" | "rows", HTMLElement | undefined> = $state({ pinned: undefined, rows: undefined });

  /** The tabs a drag moves: a split moves both halves. */
  const moving = (id: number) => {
    const sp = shell.splitOf(id);
    return sp ? [sp.left, sp.right] : [id];
  };

  function down(e: PointerEvent, t: TabInfo) {
    if (e.button !== 0 || (e.target as HTMLElement).closest(".x")) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { id: t.id, pinned: t.pinned, startY: e.clientY, startX: e.clientX, moved: false, before: `t${t.id}` };
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    if (!drag.moved && Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) < 5) return;
    drag.moved = true;
    const box = boxes[drag.pinned ? "pinned" : "rows"];
    const targets = box ? [...box.querySelectorAll<HTMLElement>("[data-drop]")] : [];
    // Target = first element whose centre is after the pointer (rows: vertical; tiles: reading order).
    let before: string | null = null;
    for (const el of targets) {
      const r = el.getBoundingClientRect();
      const isBefore = drag.pinned
        ? e.clientY < r.top || (e.clientY < r.bottom && e.clientX < r.left + r.width / 2)
        : e.clientY < r.top + r.height / 2;
      if (isBefore) {
        before = el.dataset.drop ?? null;
        break;
      }
    }
    drag.before = before;
  }

  /** Workspace index (in the list without the dragged tab, or both tabs of a split) and group for a drop before `key`. */
  function dropPlace(id: number, key: string | null): { index: number; group: string | null } {
    const skip = moving(id);
    const rest = shell.tabs.filter((t) => !skip.includes(t.id));
    if (key === null) {
      return { index: drag?.pinned ? rest.filter((t) => t.pinned).length : rest.length, group: null };
    }
    if (key.startsWith("h")) return { index: Math.max(0, rest.findIndex((t) => t.groupId === key.slice(1))), group: null };
    const i = rest.findIndex((t) => t.id === Number(key.slice(1)));
    return i < 0 ? { index: rest.length, group: null } : { index: i, group: rest[i]?.groupId ?? null };
  }

  function up(e: PointerEvent, t: TabInfo) {
    const d = drag;
    drag = null;
    if (!d) return;
    if (!d.moved) {
      // A click on one half of a split activates (focuses) that half.
      const half = (e.target as HTMLElement).closest<HTMLElement>("[data-half]")?.dataset.half;
      void shell.activate(half ? Number(half) : t.id);
      return;
    }
    if (d.before === `t${d.id}`) return;
    const { index, group } = dropPlace(d.id, d.before);
    void shell.move(d.id, index, group);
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
      void shell.openMenu({ kind: "tab", tab: t.id, x: r.left + 24, y: r.bottom });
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
    void shell.openMenu({ kind: "tab", tab: t.id, x: e.clientX, y: e.clientY });
  }

  function groupMenu(e: MouseEvent, g: GroupInfo) {
    e.preventDefault();
    void shell.openMenu({ kind: "group", group: g.id, x: e.clientX, y: e.clientY });
  }

  function groupKey(e: KeyboardEvent, g: GroupInfo) {
    if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
      e.preventDefault();
      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
      void shell.openMenu({ kind: "group", group: g.id, x: r.left + 24, y: r.bottom });
    }
  }

  const showDrop = (k: string) => drag?.moved && drag.before === k && drag.before !== `t${drag.id}`;
</script>

{#snippet tab(t: TabInfo, tile: boolean, group?: GroupInfo)}
  <div
    data-tab={t.id}
    data-drop={`t${t.id}`}
    class={tile ? "tile" : "row"}
    class:compact
    class:grouped={!!group}
    style:--group={group?.color}
    class:active={t.id === shell.activeId}
    data-nova="tab"
    data-active={t.id === shell.activeId ? "" : undefined}
    class:unloaded={!t.live && t.id !== shell.activeId}
    class:dragging={drag?.moved && drag.id === t.id}
    role="tab"
    tabindex={t.id === shell.activeId ? 0 : -1}
    aria-selected={t.id === shell.activeId}
    title={`${label(t)}${t.url ? `\n${t.url}` : ""}${group ? `\nGrupa: ${groupLabel(group)}` : ""}`}
    onpointerdown={(e) => down(e, t)}
    onpointermove={move}
    onpointerup={(e) => up(e, t)}
    onpointercancel={() => (drag = null)}
    onauxclick={(e) => aux(e, t)}
    oncontextmenu={(e) => menu(e, t)}
    onkeydown={(e) => key(e, t)}
    out:tabOut={t.id}
  >
    <Favicon tab={t} />
    {#if !tile && !compact}
      <span class="t">{label(t)}</span>
      {#if t.audible || t.muted}
        <!-- Sound (D-029): playing or muted; a click toggles it without switching tabs. -->
        <button class="snd" class:off={t.muted} tabindex="-1" aria-label={t.muted ? `Włącz dźwięk: ${label(t)}` : `Wycisz: ${label(t)}`}
          title={t.muted ? "Włącz dźwięk" : "Wycisz kartę"} onpointerdown={(e) => e.stopPropagation()} onclick={() => shell.toggleMute(t)}>
          <Icon name={t.muted ? "muted" : "volume"} />
        </button>
      {/if}
      <button class="x" tabindex="-1" aria-label={`Zamknij kartę ${label(t)}`} onclick={() => shell.close(t.id)}><Icon name="close" /></button>
    {/if}
  </div>
{/snippet}

{#snippet pair(t: TabInfo, r: TabInfo, group?: GroupInfo)}
  <div
    data-tab={t.id}
    data-drop={`t${t.id}`}
    class="row pair"
    class:compact
    class:grouped={!!group}
    style:--group={group?.color}
    class:active={t.id === shell.activeId || r.id === shell.activeId}
    data-nova="tab"
    data-active={t.id === shell.activeId || r.id === shell.activeId ? "" : undefined}
    class:dragging={drag?.moved && drag.id === t.id}
    role="tab"
    tabindex={t.id === shell.activeId || r.id === shell.activeId ? 0 : -1}
    aria-selected={t.id === shell.activeId || r.id === shell.activeId}
    aria-label={`Podział: ${label(t)} | ${label(r)}`}
    onpointerdown={(e) => down(e, t)}
    onpointermove={move}
    onpointerup={(e) => up(e, t)}
    onpointercancel={() => (drag = null)}
    onkeydown={(e) => key(e, shell.activeId === r.id ? r : t)}
  >
    {#each [t, r] as h (h.id)}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span
        class="half"
        class:on={h.id === shell.activeId}
        class:unloaded={!h.live && h.id !== shell.activeId}
        data-half={h.id}
        title={`${label(h)}${h.url ? `
${h.url}` : ""}`}
        onauxclick={(e) => aux(e, h)}
        oncontextmenu={(e) => menu(e, h)}
      >
        <Favicon tab={h} />
        {#if !compact}
          <span class="t">{label(h)}</span>
          <button class="x" tabindex="-1" aria-label={`Zamknij kartę ${label(h)}`} onclick={() => shell.close(h.id)}><Icon name="close" /></button>
        {/if}
      </span>
    {/each}
  </div>
{/snippet}

<div class="tabs" data-nova="tabs" role="tablist" aria-label="Karty" aria-orientation="vertical">
  {#if shell.pinned.length}
    <div class="pinned" class:compact bind:this={boxes.pinned} aria-label="Przypięte karty">
      {#each shell.pinned as t (t.id)}
        {#if showDrop(`t${t.id}`)}<span class="drop tile-drop"></span>{/if}
        {@render tab(t, true)}
      {/each}
    </div>
  {/if}
  <div class="rows" bind:this={boxes.rows}>
    {#each items as it (it.kind === "header" ? `h${it.group.id}` : `t${it.tab.id}`)}
      {#if it.kind === "header"}
        {#if showDrop(`h${it.group.id}`)}<span class="drop"></span>{/if}
        <button
          class="ghead"
          class:compact
          class:collapsed={it.group.collapsed}
          data-drop={`h${it.group.id}`}
          style:--group={it.group.color}
          aria-expanded={!it.group.collapsed}
          title={`${groupLabel(it.group)} (${it.count}) — kliknij, aby ${it.group.collapsed ? "rozwinąć" : "zwinąć"}`}
          onclick={() => shell.updateGroup(it.group.id, { collapsed: !it.group.collapsed })}
          oncontextmenu={(e) => groupMenu(e, it.group)}
          onkeydown={(e) => groupKey(e, it.group)}
        >
          <span class="chip">{#if compact}{it.count}{:else}{groupLabel(it.group)}{/if}</span>
          {#if !compact}
            {#if it.group.collapsed}<span class="count">{it.count}</span>{/if}
            <span class="chev" aria-hidden="true"><Icon name="forward" /></span>
          {/if}
        </button>
      {:else}
        {#if showDrop(`t${it.tab.id}`)}<span class="drop"></span>{/if}
        {#if it.kind === "pair"}{@render pair(it.tab, it.right, it.group)}{:else}{@render tab(it.tab, false, it.group)}{/if}
      {/if}
    {/each}
    {#if drag?.moved && !drag.pinned && drag.before === null}<span class="drop"></span>{/if}
  </div>
  <button class="row new" class:compact onclick={() => shell.newTab()} title={`Nowa karta${shell.keyHint("newTab")}`}>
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
  /* Motion (D-029): rows fade their fill, new rows slide in, the active marker grows into place. */
  .row, .tile { transition: background-color var(--dur) var(--ease), box-shadow var(--dur) var(--ease), opacity var(--dur) var(--ease); animation: tab-in calc(var(--dur) * 1.6) var(--ease-move); }
  .row.active::before { animation: mark-in calc(var(--dur) * 1.6) var(--ease-move); }
  .snd { display: grid; place-items: center; width: 22px; height: 22px; border-radius: 6px; color: var(--accent); flex: none; }
  .snd.off { color: var(--muted); }
  .snd:hover { background: var(--hover); }
  .snd :global(svg.i) { width: 14px; height: 14px; }
  @keyframes tab-in { from { opacity: 0; transform: translateX(-10px); } }
  @keyframes mark-in { from { opacity: 0; transform: scaleY(0.2); } }
  .active, .active:hover { background: var(--surface); }
  .row.active::before {
    content: ""; position: absolute; left: -6px; top: 8px; bottom: 8px; width: 3px; border-radius: 0 3px 3px 0;
    background: var(--accent); box-shadow: 0 0 10px var(--accent);
  }
  .tile.active { box-shadow: inset 0 -2px 0 var(--accent); }
  /* Tab styles (D-023): outline draws a ring instead of the fill; minimal keeps only the marker. */
  :global(:root[data-tab-style="outline"]) .row.active { background: transparent; box-shadow: inset 0 0 0 1px var(--accent); }
  :global(:root[data-tab-style="outline"]) .row.active::before { display: none; }
  :global(:root[data-tab-style="minimal"]) .row.active { background: transparent; }
  :global(:root[data-tab-style="minimal"]) .row.active:hover { background: var(--hover); }
  :global(:root[data-tab-style="minimal"]) .row.active::before { box-shadow: none; }
  /* Group members: a thin rail in the group colour along the left edge, the rows indented past it. */
  .row.grouped { padding-left: 14px; }
  .row.grouped::after {
    content: ""; position: absolute; left: 3px; top: 0; bottom: 0; width: 2px; background: var(--group);
    opacity: 0.75; pointer-events: none;
  }
  .row.grouped.compact { padding-left: 0; }
  .row.grouped.compact::after { left: 1px; }

  .ghead {
    display: flex; align-items: center; gap: 6px; height: 26px; padding: 0 6px 0 2px; margin-top: 4px;
    border-radius: var(--radius-tab); color: var(--muted); font-size: 12px; text-align: left; width: 100%;
  }
  .ghead:hover { background: var(--hover); color: var(--text); }
  .ghead.compact { justify-content: center; padding: 0; }
  .chip {
    min-width: 0; max-width: 100%; padding: 2px 8px; border-radius: 999px; white-space: nowrap; overflow: hidden;
    text-overflow: ellipsis; color: var(--text); font-weight: 600;
    background: color-mix(in srgb, var(--group) 28%, transparent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--group) 55%, transparent);
  }
  .ghead.compact .chip { padding: 2px 6px; font-weight: 600; }
  .count { color: var(--muted); }
  .chev { margin-left: auto; display: grid; place-items: center; transition: rotate var(--dur) var(--ease); rotate: 90deg; }
  .ghead.collapsed .chev { rotate: 0deg; }
  .chev :global(svg) { width: 12px; height: 12px; }

  .unloaded .t { color: var(--muted); }
  /* Split: two halves in one row, a thin seam between them; the focused half is highlighted. */
  .pair { gap: 2px; padding: 0 2px; }
  .row.pair.grouped { padding-left: 10px; }
  .half {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: 7px; height: calc(var(--tab-h) - 6px);
    padding: 0 4px 0 6px; border-radius: calc(var(--radius-tab) - 2px);
  }
  .half + .half { box-shadow: -1px 0 0 var(--line); }
  .pair.compact { flex-direction: column; height: auto; padding: 3px 0; gap: 2px; }
  .pair.compact .half { justify-content: center; padding: 0; flex: none; width: 100%; height: 22px; }
  .pair.compact .half + .half { box-shadow: 0 -1px 0 var(--line); }
  .half.on { background: color-mix(in srgb, var(--accent) 16%, transparent); }
  .half:hover .x, .half.on .x { opacity: 1; }
  .dragging { opacity: 0.5; }
  .drop { height: 2px; margin: -1px 8px; background: var(--accent); border-radius: 1px; }
  .tile-drop { width: 2px; height: auto; margin: 4px -3px; }
  .new { color: var(--muted); }
  .new:hover { color: var(--text); }
  .t { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .x { width: 20px; height: 20px; border-radius: 4px; display: grid; place-items: center; color: var(--muted); opacity: 0; }
  .row:hover .x, .row.active .x, .row:focus-visible .x { opacity: 1; }
  .x:hover { background: var(--hover); color: var(--text); }
  /* Close-button setting (D-026). */
  :global(:root[data-close-button="always"]) .x { opacity: 1; }
  :global(:root[data-close-button="never"]) .x { display: none; }
  .x :global(svg) { width: 12px; height: 12px; }
</style>
