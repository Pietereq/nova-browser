<script lang="ts">
  // Bookmarks bar (D-031): the top-level folders and bookmarks of the active profile, oldest first. A folder opens
  // its contents in a menu above the page; middle click opens a bookmark in a new tab. Items that do not fit stay
  // reachable through "»".
  import * as api from "../api";
  import type { BookmarkTree } from "../bindings/BookmarkTree";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  let tree = $state<BookmarkTree>({ folders: [], bookmarks: [] });
  const profile = $derived(shell.activeProfile?.id ?? null);

  $effect(() => {
    const p = profile;
    void shell.bookmarksTick;
    if (!p) return;
    api.bookmarksList(p).then((t) => {
      if (p === profile) tree = t;
    }, () => undefined);
  });

  type Item = { kind: "folder"; id: string; title: string } | { kind: "bookmark"; id: string; title: string; url: string };
  const items = $derived<Item[]>([
    ...tree.folders.filter((f) => f.parentId === null).sort((a, b) => a.createdAt - b.createdAt).map((f) => ({ kind: "folder" as const, id: f.id, title: f.title })),
    ...tree.bookmarks.filter((b) => b.folderId === null).sort((a, b) => a.createdAt - b.createdAt).map((b) => ({ kind: "bookmark" as const, id: b.id, title: b.title || hostOf(b.url) || b.url, url: b.url })),
  ]);

  // Site icons we already have from open tabs (no request is made for bookmarks).
  const icons = $derived(new Map(shell.allTabs.filter((t) => t.favicon).map((t) => [hostOf(t.url), t.favicon as string])));

  // Overflow: how many items fit; the rest go to the "»" menu.
  let row: HTMLDivElement | undefined = $state();
  let fit = $state(Infinity);
  function measure() {
    if (!row) return;
    const max = row.clientWidth - 34;
    let used = 0;
    let n = 0;
    for (const el of row.querySelectorAll<HTMLElement>(".item")) {
      used += el.offsetWidth + 2;
      if (used > max) break;
      n++;
    }
    fit = n;
  }
  $effect(() => {
    void items;
    if (!row) return;
    const ro = new ResizeObserver(measure);
    ro.observe(row);
    requestAnimationFrame(measure);
    return () => ro.disconnect();
  });

  function rectOf(el: HTMLElement) {
    const r = el.getBoundingClientRect();
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }

  function open(e: MouseEvent, url: string) {
    if (e.button === 1 || e.ctrlKey) void shell.openInNewTab(url, true);
    else void shell.go(url);
  }
</script>

<div class="bar" data-nova="bookmarks-bar" role="toolbar" aria-label="Pasek zakładek">
  <div class="row" bind:this={row}>
    {#each items as it, i (it.id)}
      {#if it.kind === "folder"}
        <button
          class="item"
          class:hidden={i >= fit}
          class:on={shell.overlay === "bmfolder" && shell.bmFolder?.id === it.id}
          title={it.title}
          aria-haspopup="menu"
          onclick={(e) => shell.openBookmarkFolder(it.id, rectOf(e.currentTarget))}
        ><Icon name="folder" /><span class="t">{it.title}</span></button>
      {:else}
        <button
          class="item"
          class:hidden={i >= fit}
          title={`${it.title}\n${it.url}`}
          onclick={(e) => open(e, it.url)}
          onauxclick={(e) => e.button === 1 && open(e, it.url)}
        >
          {#if icons.get(hostOf(it.url))}<img src={icons.get(hostOf(it.url))} alt="" />{:else}<span class="letter">{(hostOf(it.url)[0] ?? "?").toUpperCase()}</span>{/if}
          <span class="t">{it.title}</span>
        </button>
      {/if}
    {/each}
    {#if !items.length}<span class="empty">Dodaj zakładki gwiazdką w pasku adresu: pojawią się tutaj.</span>{/if}
    <span class="drag" data-tauri-drag-region></span>
  </div>
  {#if fit < items.length}
    <button class="item more" aria-label="Pozostałe zakładki" title="Pozostałe zakładki" onclick={(e) => shell.openBookmarkFolder(`more:${fit}`, rectOf(e.currentTarget))}>»</button>
  {/if}
</div>

<style>
  .bar { display: flex; align-items: center; height: var(--bm-h); padding: 0 8px 2px; min-width: 0; gap: 2px; }
  .row { position: relative; flex: 1; min-width: 0; display: flex; align-items: center; gap: 2px; overflow: hidden; height: 100%; }
  .item {
    flex: none; display: flex; align-items: center; gap: 6px; height: 24px; max-width: 180px; padding: 0 8px;
    border-radius: 6px; color: var(--text); font-size: 12px;
  }
  .item:hover, .item.on { background: var(--hover); }
  .item.hidden { visibility: hidden; position: absolute; pointer-events: none; }
  .item :global(svg) { width: 14px; height: 14px; color: var(--muted); }
  .item img { width: 14px; height: 14px; object-fit: contain; flex: none; }
  .t { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .letter {
    width: 14px; height: 14px; border-radius: 4px; flex: none; display: grid; place-items: center;
    background: color-mix(in srgb, var(--accent) 30%, transparent); font-size: 9px; font-weight: 700;
  }
  .more { color: var(--muted); font-size: 14px; }
  .empty { color: var(--muted); font-size: 12px; padding: 0 6px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .drag { flex: 1; align-self: stretch; min-width: 12px; }
</style>
