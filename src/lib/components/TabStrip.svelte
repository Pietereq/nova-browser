<script lang="ts">
  // Tabs on top (D-035): a strip across the top of the window as in most browsers. Pinned tabs are icons, the
  // others share the width and shrink down to their icon. Click activates, middle click closes, right click opens
  // the tab menu, drag reorders (the same rules as the sidebar list: dropping on a group member joins its group).
  // The wheel scrolls the strip when the tabs no longer fit. Empty space drags the window.
  import type { TabInfo } from "../bindings/TabInfo";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import CaptionButtons from "./CaptionButtons.svelte";
  import Favicon from "./Favicon.svelte";
  import Icon from "./Icon.svelte";
  import WorkspaceBar from "./WorkspaceBar.svelte";

  const label = (t: TabInfo) => (t.crashed ? "Strona przestała działać" : t.title || hostOf(t.url) || t.url || "Nowa karta");
  const groupOf = (id: string | null) => (id ? shell.groups.find((g) => g.id === id) : undefined);
  const isActive = (t: TabInfo) => t.id === shell.activeId;

  let box: HTMLDivElement | undefined = $state();
  let drag = $state<{ id: number; pinned: boolean; startX: number; moved: boolean; before: string | null } | null>(null);

  function down(e: PointerEvent, t: TabInfo) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { id: t.id, pinned: t.pinned, startX: e.clientX, moved: false, before: `t${t.id}` };
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    if (!drag.moved && Math.abs(e.clientX - drag.startX) < 6) return;
    drag.moved = true;
    const sel = drag.pinned ? "[data-drop][data-pinned]" : "[data-drop]:not([data-pinned])";
    let before: string | null = null;
    for (const el of box?.querySelectorAll<HTMLElement>(sel) ?? []) {
      const r = el.getBoundingClientRect();
      if (e.clientX < r.left + r.width / 2) {
        before = el.dataset.drop ?? null;
        break;
      }
    }
    drag.before = before;
  }

  /** Workspace index (without the dragged tab, or both halves of a split) and group for a drop before `key`. */
  function dropPlace(id: number, pinned: boolean, key: string | null): { index: number; group: string | null } {
    const sp = shell.splitOf(id);
    const skip = sp ? [sp.left, sp.right] : [id];
    const rest = shell.tabs.filter((t) => !skip.includes(t.id));
    if (key === null) return { index: pinned ? rest.filter((t) => t.pinned).length : rest.length, group: null };
    const i = rest.findIndex((t) => t.id === Number(key.slice(1)));
    return i < 0 ? { index: rest.length, group: null } : { index: i, group: rest[i]?.groupId ?? null };
  }

  function up(t: TabInfo) {
    const d = drag;
    drag = null;
    if (!d) return;
    if (!d.moved) {
      void shell.activate(t.id);
      return;
    }
    if (d.before === `t${d.id}`) return;
    const { index, group } = dropPlace(d.id, d.pinned, d.before);
    void shell.move(d.id, index, group);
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

  function key(e: KeyboardEvent, t: TabInfo) {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      void shell.activate(t.id);
    } else if (e.key === "Delete") {
      void shell.close(t.id);
    } else if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
      e.preventDefault();
      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
      void shell.openMenu({ kind: "tab", tab: t.id, x: r.left + 12, y: r.bottom });
    }
  }

  /** A vertical wheel scrolls the strip sideways. */
  function wheel(e: WheelEvent) {
    if (!box || box.scrollWidth <= box.clientWidth) return;
    e.preventDefault();
    box.scrollLeft += e.deltaY || e.deltaX;
  }

  // The active tab stays in view.
  $effect(() => {
    const id = shell.activeId;
    box?.querySelector<HTMLElement>(`[data-tab="${id}"]`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  const showDrop = (k: string | null) => drag?.moved && drag.before === k && drag.before !== `t${drag.id}`;
</script>

<div class="strip" data-nova="tabstrip">
  {#if shell.macCaptions}<CaptionButtons />{/if}
  {#if shell.workspaces.length > 1}<div class="ws"><WorkspaceBar /></div>{/if}
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div class="tabs" bind:this={box} role="tablist" aria-label="Karty" aria-orientation="horizontal" onwheel={wheel}>
    {#each shell.tabs as t (t.id)}
      {@const g = groupOf(t.groupId)}
      {#if showDrop(`t${t.id}`)}<span class="drop" aria-hidden="true"></span>{/if}
      <div
        class="tab"
        class:pin={t.pinned}
        class:active={isActive(t)}
        class:grouped={!!g}
        class:unloaded={!t.live && !isActive(t)}
        class:dragging={drag?.moved && drag.id === t.id}
        style:--group={g?.color}
        data-tab={t.id}
        data-drop={`t${t.id}`}
        data-pinned={t.pinned ? "" : undefined}
        data-nova="tab"
        data-active={isActive(t) ? "" : undefined}
        role="tab"
        tabindex={isActive(t) ? 0 : -1}
        aria-selected={isActive(t)}
        title={`${label(t)}${t.url ? `\n${t.url}` : ""}${g ? `\nGrupa: ${g.name || "bez nazwy"}` : ""}`}
        onpointerdown={(e) => down(e, t)}
        onpointermove={move}
        onpointerup={() => up(t)}
        onpointercancel={() => (drag = null)}
        onauxclick={(e) => aux(e, t)}
        oncontextmenu={(e) => menu(e, t)}
        onkeydown={(e) => key(e, t)}
      >
        <Favicon tab={t} />
        {#if !t.pinned}
          <span class="t">{label(t)}</span>
          {#if t.audible || t.muted}
            <button class="snd" class:off={t.muted} tabindex="-1" aria-label={t.muted ? `Włącz dźwięk: ${label(t)}` : `Wycisz: ${label(t)}`}
              title={t.muted ? "Włącz dźwięk" : "Wycisz kartę"} onclick={() => shell.toggleMute(t)}>
              <Icon name={t.muted ? "muted" : "volume"} />
            </button>
          {/if}
          <button class="x" tabindex="-1" data-nova="tab-close" aria-label={`Zamknij kartę ${label(t)}`} title="Zamknij kartę" onclick={() => shell.close(t.id)}><Icon name="close" /></button>
        {/if}
      </div>
    {/each}
    {#if showDrop(null)}<span class="drop" aria-hidden="true"></span>{/if}
    <button class="new icon-btn" data-nova="tabstrip-new" aria-label="Nowa karta" title="Nowa karta (Ctrl+T)" onclick={() => shell.newTab()}><Icon name="plus" /></button>
  </div>
  <span class="drag" data-tauri-drag-region></span>
  {#if !shell.macCaptions}<CaptionButtons />{/if}
</div>

<style>
  .strip { display: flex; align-items: stretch; height: var(--tabstrip-h); min-width: 0; padding-left: 6px; }
  .ws { display: flex; align-items: center; margin-right: 4px; flex: none; }
  .tabs {
    display: flex; align-items: flex-end; gap: 2px; min-width: 0; flex: 0 1 auto; overflow-x: auto; overflow-y: hidden;
    padding-top: 6px; scrollbar-width: none;
  }
  .tabs::-webkit-scrollbar { display: none; }
  .tab {
    position: relative; display: flex; align-items: center; gap: 8px; height: 36px; padding: 0 7px 0 12px; flex: 0 1 240px; width: 240px;
    min-width: 48px; max-width: 240px; font-size: 13px; border-radius: var(--radius-tab) var(--radius-tab) 0 0; color: var(--muted);
    transition: background var(--dur) var(--ease), color var(--dur) var(--ease);
  }
  .tab.pin { flex: none; width: 44px; min-width: 44px; padding: 0; justify-content: center; }
  .tab:hover { background: var(--hover); color: var(--text); }
  .tab.active { background: color-mix(in srgb, var(--surface) 88%, transparent); color: var(--text); box-shadow: 0 -1px 0 var(--line) inset; }
  :global(:root[data-tab-style="outline"]) .tab.active { background: transparent; box-shadow: inset 0 0 0 1px var(--line), inset 0 -2px 0 var(--accent); }
  :global(:root[data-tab-style="minimal"]) .tab.active { background: transparent; box-shadow: inset 0 -2px 0 var(--accent); }
  /* A separator between inactive tabs, as in most browsers. */
  .tab:not(.active):not(:hover) + .tab:not(.active):not(:hover)::before {
    content: ""; position: absolute; left: -1px; top: 8px; bottom: 8px; width: 1px; background: var(--line);
  }
  .tab.grouped::after { content: ""; position: absolute; left: 8px; right: 8px; bottom: 0; height: 2px; border-radius: 1px; background: var(--group); }
  .tab.unloaded { opacity: 0.7; }
  .tab.dragging { opacity: 0.5; }
  .t { flex: 1; min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; mask-image: linear-gradient(to right, #000 85%, transparent); }
  .x, .snd { width: 22px; height: 22px; border-radius: 5px; display: grid; place-items: center; flex: none; color: var(--muted); }
  .x :global(svg), .snd :global(svg) { width: 13px; height: 13px; }
  .x:hover, .snd:hover { background: var(--hover); color: var(--text); }
  .x { opacity: 0; }
  .tab:hover .x, .tab.active .x { opacity: 1; }
  :global(:root[data-close-button="always"]) .x { opacity: 1; }
  :global(:root[data-close-button="never"]) .x { display: none; }
  /* Narrow tabs: the icon only; the active one keeps its close button. */
  .tab:not(.pin) { container-type: inline-size; }
  @container (max-width: 96px) {
    .t, .snd { display: none; }
    .tab:not(.active) .x { display: none; }
  }
  .snd.off { color: var(--accent); }
  .drop { flex: none; width: 2px; height: 22px; align-self: center; border-radius: 1px; background: var(--accent); }
  .new { width: 32px; height: 32px; margin: 0 2px 2px; align-self: center; flex: none; }
  .drag { flex: 1; min-width: 48px; }
</style>
