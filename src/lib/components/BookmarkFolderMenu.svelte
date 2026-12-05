<script lang="ts">
  // A bookmarks bar folder opened above the page (D-031). Subfolders open in place (with a way back); a bookmark
  // opens in the active tab, middle click or Ctrl+click in a new one. `more:N` lists the bar items past the N-th.
  import * as api from "../api";
  import type { BookmarkTree } from "../bindings/BookmarkTree";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  let tree = $state<BookmarkTree>({ folders: [], bookmarks: [] });
  const start = shell.bmFolder;
  let path = $state<string[]>(start ? [start.id] : []);
  const current = $derived(path[path.length - 1] ?? "");

  $effect(() => {
    const p = shell.activeProfile?.id;
    if (p) api.bookmarksList(p).then((t) => (tree = t), () => undefined);
  });

  const byTime = <T extends { createdAt: number }>(a: T, b: T) => a.createdAt - b.createdAt;
  const more = $derived(current.startsWith("more:") ? Number(current.slice(5)) : null);
  const parent = $derived(more !== null ? null : current);
  const folders = $derived(tree.folders.filter((f) => f.parentId === parent).sort(byTime));
  const marks = $derived(tree.bookmarks.filter((b) => b.folderId === parent).sort(byTime));
  // For "»": the same order as the bar (folders first), skipping what the bar shows.
  const shownFolders = $derived(more === null ? folders : folders.slice(more));
  const shownMarks = $derived(more === null ? marks : marks.slice(Math.max(0, more - folders.length)));
  const title = $derived(more !== null ? "Pozostałe zakładki" : (tree.folders.find((f) => f.id === current)?.title ?? ""));
  const icons = $derived(new Map(shell.allTabs.filter((t) => t.favicon).map((t) => [hostOf(t.url), t.favicon as string])));

  let box: HTMLDivElement | undefined = $state();
  let pos = $state({ x: 0, y: 0 });
  $effect(() => {
    if (!box || !start) return;
    const a = start.anchor;
    const r = box.getBoundingClientRect();
    pos = { x: Math.max(8, Math.min(a.x, innerWidth - r.width - 8)), y: a.y + a.height + 4 };
    box.querySelector<HTMLElement>("button")?.focus();
  });

  async function open(e: MouseEvent, url: string) {
    const tab = e.button === 1 || e.ctrlKey;
    await shell.closeOverlay();
    if (tab) await shell.openInNewTab(url, true);
    else await shell.go(url);
  }

  function keys(e: KeyboardEvent) {
    const items = [...(box?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = items.length;
      items[(i + (e.key === "ArrowDown" ? 1 : n - 1)) % n]?.focus();
    } else if (e.key === "ArrowLeft" && path.length > 1) {
      path = path.slice(0, -1);
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="catch" onclick={() => shell.closeOverlay()}></div>
<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="menu" bind:this={box} role="menu" tabindex="-1" aria-label={title} data-nova="bm-folder" style:left="{pos.x}px" style:top="{pos.y}px" onkeydown={keys}>
  {#if path.length > 1}
    <button role="menuitem" class="back" onclick={() => (path = path.slice(0, -1))}><Icon name="back" /><span class="t">{title}</span></button>
    <hr />
  {/if}
  {#each shownFolders as f (f.id)}
    <button role="menuitem" onclick={() => (path = [...path, f.id])}><Icon name="folder" /><span class="t">{f.title}</span><Icon name="chevron" /></button>
  {/each}
  {#each shownMarks as b (b.id)}
    <button role="menuitem" title={b.url} onclick={(e) => open(e, b.url)} onauxclick={(e) => e.button === 1 && open(e, b.url)}>
      {#if icons.get(hostOf(b.url))}<img src={icons.get(hostOf(b.url))} alt="" />{:else}<Icon name="globe" />{/if}
      <span class="t">{b.title || hostOf(b.url) || b.url}</span>
    </button>
  {/each}
  {#if !shownFolders.length && !shownMarks.length}<p class="empty">Pusty folder</p>{/if}
  <hr />
  <button role="menuitem" class="manage" onclick={() => shell.switchOverlay("bookmarks")}><Icon name="star" /><span class="t">Zarządzaj zakładkami</span></button>
</div>

<style>
  .catch { position: fixed; inset: 0; z-index: 41; }
  .menu {
    position: fixed; z-index: 43; min-width: 240px; max-width: 360px; max-height: calc(100vh - 80px); overflow: auto;
    padding: 4px; display: flex; flex-direction: column;
    background: var(--surface); border: 1px solid var(--line); border-radius: 10px; box-shadow: var(--shadow);
    animation: drop calc(var(--dur) * 1.2) var(--ease);
  }
  @keyframes drop { from { opacity: 0; transform: translateY(-4px); } }
  button { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border-radius: 6px; text-align: left; min-width: 0; }
  button:hover, button:focus-visible { background: var(--hover); outline: none; }
  button :global(svg) { color: var(--muted); }
  img { width: 16px; height: 16px; object-fit: contain; flex: none; }
  .t { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .back .t { font-weight: 600; }
  hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }
  .empty { color: var(--muted); margin: 6px 10px; font-size: 12px; }
</style>
