<script module lang="ts">
  // Expanded folders stay expanded while the app runs (per folder id).
  let expanded = $state<Record<string, boolean>>({});
</script>

<script lang="ts">
  // Bookmarks of the active tab's profile as a folder tree (D-019): open, rename, move (drag or "Przenieś"),
  // delete, new folders, import from other browsers. Typing in the filter shows a flat list of matches.
  import * as api from "../api";
  import type { Bookmark } from "../bindings/Bookmark";
  import type { BookmarkFolder } from "../bindings/BookmarkFolder";
  import type { BookmarkTree } from "../bindings/BookmarkTree";
  import { displayUrl } from "../messages";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  type Item = { kind: "bookmark"; id: string } | { kind: "folder"; id: string };

  const profile = $derived(shell.activeProfile);
  let tree = $state<BookmarkTree>({ folders: [], bookmarks: [] });
  let filter = $state("");
  let editing = $state<Item | null>(null);
  let draft = $state("");
  let moving = $state<Item | null>(null);
  let deleting = $state<string | null>(null);
  /** Parent of the folder being created (`""` = top level), or null when not creating. */
  let creating = $state<string | null>(null);
  let newTitle = $state("");
  let error = $state("");
  let dragged = $state<Item | null>(null);
  let dropTarget = $state<string | null>(null);
  let first: HTMLInputElement | undefined = $state();
  $effect(() => first?.focus());

  async function load() {
    const p = profile;
    if (!p) return;
    try {
      tree = await api.bookmarksList(p.id);
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
  $effect(() => {
    void profile;
    void load();
  });

  const key = (id: string | null) => id ?? "";
  const foldersIn = $derived.by(() => {
    const m = new Map<string, BookmarkFolder[]>();
    for (const f of tree.folders) m.set(key(f.parentId), [...(m.get(key(f.parentId)) ?? []), f]);
    return m;
  });
  const bookmarksIn = $derived.by(() => {
    const m = new Map<string, Bookmark[]>();
    for (const b of tree.bookmarks) m.set(key(b.folderId), [...(m.get(key(b.folderId)) ?? []), b]);
    return m;
  });
  const byId = $derived(new Map(tree.folders.map((f) => [f.id, f])));

  /** Bookmarks inside a folder, including subfolders. */
  function countIn(id: string): number {
    let n = bookmarksIn.get(id)?.length ?? 0;
    for (const f of foldersIn.get(id) ?? []) n += countIn(f.id);
    return n;
  }
  function path(id: string | null): string {
    const parts: string[] = [];
    for (let f = id ? byId.get(id) : undefined; f; f = f.parentId ? byId.get(f.parentId) : undefined) parts.unshift(f.title);
    return parts.join(" / ");
  }
  function inside(folder: string, maybeAncestor: string): boolean {
    for (let f = byId.get(folder); f; f = f.parentId ? byId.get(f.parentId) : undefined) if (f.id === maybeAncestor) return true;
    return false;
  }
  /** Folders an item may move into, with their paths (a folder never into itself). */
  function targets(item: Item): { id: string | null; label: string }[] {
    const all = tree.folders
      .filter((f) => item.kind === "bookmark" || !inside(f.id, item.id))
      .map((f) => ({ id: f.id as string | null, label: path(f.id) }))
      .sort((a, b) => a.label.localeCompare(b.label, "pl"));
    return [{ id: null, label: "Najwyższy poziom" }, ...all];
  }

  const shown = $derived.by(() => {
    const words = filter.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return null;
    return tree.bookmarks.filter((b) => words.every((w) => `${b.title} ${b.url}`.toLowerCase().includes(w)));
  });

  async function run(f: () => Promise<unknown>) {
    error = "";
    try {
      await f();
      await load();
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }

  async function open(b: Bookmark, ev: MouseEvent) {
    if (ev.button === 1 || ev.ctrlKey) {
      await shell.openInNewTab(b.url, true);
      return;
    }
    await shell.closeOverlay();
    await shell.go(b.url);
  }

  function startEdit(item: Item, title: string) {
    editing = item;
    draft = title;
  }
  async function save() {
    const p = profile;
    const it = editing;
    if (!p || !it) return;
    await run(() => (it.kind === "bookmark" ? api.bookmarkRename(p.id, it.id, draft) : api.folderRename(p.id, it.id, draft)));
    if (!error) editing = null;
  }

  async function moveTo(item: Item, folder: string | null) {
    const p = profile;
    if (!p) return;
    moving = null;
    if (folder) expanded[folder] = true;
    await run(() => (item.kind === "bookmark" ? api.bookmarkMove(p.id, item.id, folder) : api.folderMove(p.id, item.id, folder)));
  }

  async function removeBookmark(b: Bookmark) {
    const p = profile;
    if (p) await run(() => api.bookmarkRemove(p.id, b.id));
  }

  async function removeFolder(id: string) {
    const p = profile;
    deleting = null;
    if (p) await run(() => api.folderDelete(p.id, id));
  }

  async function createFolder() {
    const p = profile;
    const parent = creating;
    if (!p || parent === null) return;
    await run(() => api.folderCreate(p.id, parent || null, newTitle));
    if (!error) {
      if (parent) expanded[parent] = true;
      creating = null;
      newTitle = "";
    }
  }

  // ---- drag and drop: drop on a folder row moves into it, on the top bar moves to the top level ----
  function dragStart(e: DragEvent, item: Item) {
    dragged = item;
    e.dataTransfer?.setData("text/plain", item.id);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
  }
  function canDrop(folder: string | null): boolean {
    const d = dragged;
    if (!d) return false;
    if (d.kind === "folder" && folder && (folder === d.id || inside(folder, d.id))) return false;
    return true;
  }
  function dragOver(e: DragEvent, folder: string | null) {
    if (!canDrop(folder)) return;
    e.preventDefault();
    dropTarget = folder ?? "";
  }
  async function drop(e: DragEvent, folder: string | null) {
    e.preventDefault();
    const d = dragged;
    dragged = null;
    dropTarget = null;
    if (d && canDrop(folder)) await moveTo(d, folder);
  }
  function dragEnd() {
    dragged = null;
    dropTarget = null;
  }

  function escapeEdit(e: KeyboardEvent, close: () => void) {
    if (e.key === "Escape") {
      e.stopPropagation();
      close();
    }
  }
</script>

{#snippet editRow(label: string, max: number)}
  <form class="edit" onsubmit={(e) => { e.preventDefault(); void save(); }}>
    <!-- svelte-ignore a11y_autofocus -->
    <input bind:value={draft} autofocus aria-label={label} maxlength={max} onkeydown={(e) => escapeEdit(e, () => (editing = null))} />
    <button type="submit">Zapisz</button>
  </form>
{/snippet}

{#snippet moveRow(item: Item, current: string | null)}
  <label class="move">
    <span>Przenieś do</span>
    <!-- svelte-ignore a11y_autofocus -->
    <select
      autofocus
      onchange={(e) => moveTo(item, e.currentTarget.value || null)}
      onkeydown={(e) => escapeEdit(e, () => (moving = null))}
      onblur={() => (moving = null)}
    >
      {#each targets(item) as t (t.id ?? "")}
        <option value={t.id ?? ""} selected={t.id === current}>{t.label}</option>
      {/each}
    </select>
  </label>
{/snippet}

{#snippet bookmarkRow(b: Bookmark, depth: number, where: string | null)}
  <div
    class="item"
    style:--depth={depth}
    draggable={editing?.id !== b.id}
    ondragstart={(e) => dragStart(e, { kind: "bookmark", id: b.id })}
    ondragend={dragEnd}
    role="listitem"
  >
    {#if editing?.kind === "bookmark" && editing.id === b.id}
      {@render editRow("Nazwa zakładki", 300)}
    {:else if moving?.kind === "bookmark" && moving.id === b.id}
      {@render moveRow({ kind: "bookmark", id: b.id }, b.folderId)}
    {:else}
      <button class="open" title={b.url} onclick={(ev) => open(b, ev)} onauxclick={(ev) => open(b, ev)}>
        <span class="title">{b.title}</span>
        <span class="url">{displayUrl(b.url)}{#if where}<span class="where"> · {where}</span>{/if}</span>
      </button>
      <button class="icon-btn act" aria-label={`Zmień nazwę: ${b.title}`} title="Zmień nazwę" onclick={() => startEdit({ kind: "bookmark", id: b.id }, b.title)}>
        <svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 13h2.5L13 5.5 10.5 3 3 10.5zM9.5 4l2.5 2.5" /></svg>
      </button>
      <button class="icon-btn act" aria-label={`Przenieś: ${b.title}`} title="Przenieś do folderu" onclick={() => (moving = { kind: "bookmark", id: b.id })}><Icon name="folder" /></button>
      <button class="icon-btn act" aria-label={`Usuń zakładkę: ${b.title}`} title="Usuń" onclick={() => removeBookmark(b)}><Icon name="close" /></button>
    {/if}
  </div>
{/snippet}

{#snippet newFolderRow(parent: string, depth: number)}
  <form class="edit item" style:--depth={depth} onsubmit={(e) => { e.preventDefault(); void createFolder(); }}>
    <span class="fi"><Icon name="folder" /></span>
    <!-- svelte-ignore a11y_autofocus -->
    <input bind:value={newTitle} autofocus placeholder="Nazwa folderu" aria-label="Nazwa nowego folderu" maxlength="300" onkeydown={(e) => escapeEdit(e, () => (creating = null))} />
    <button type="submit" disabled={!newTitle.trim()}>Utwórz</button>
  </form>
{/snippet}

{#snippet level(parent: string, depth: number)}
  {#each foldersIn.get(parent) ?? [] as f (f.id)}
    {@const isOpen = !!expanded[f.id]}
    {@const n = countIn(f.id)}
    <div
      class="item folder"
      class:drop={dropTarget === f.id}
      style:--depth={depth}
      draggable={editing?.id !== f.id}
      ondragstart={(e) => dragStart(e, { kind: "folder", id: f.id })}
      ondragend={dragEnd}
      ondragover={(e) => dragOver(e, f.id)}
      ondragleave={() => dropTarget === f.id && (dropTarget = null)}
      ondrop={(e) => drop(e, f.id)}
      role="listitem"
    >
      {#if editing?.kind === "folder" && editing.id === f.id}
        {@render editRow("Nazwa folderu", 300)}
      {:else if moving?.kind === "folder" && moving.id === f.id}
        {@render moveRow({ kind: "folder", id: f.id }, f.parentId)}
      {:else if deleting === f.id}
        <p class="confirm" role="alert">Usunąć folder „{f.title}”{n ? ` i ${n} ${n === 1 ? "zakładkę" : "zakładek"} w środku` : ""}?</p>
        <button class="danger" onclick={() => removeFolder(f.id)}>Usuń</button>
        <button class="plain" onclick={() => (deleting = null)}>Anuluj</button>
      {:else}
        <button class="open toggle" aria-expanded={isOpen} onclick={() => (expanded[f.id] = !isOpen)}>
          <span class="chev" class:open={isOpen}><Icon name="chevron" /></span>
          <span class="fi"><Icon name="folder" /></span>
          <span class="title">{f.title}</span>
          <small>{n}</small>
        </button>
        <button class="icon-btn act" aria-label={`Nowy folder w: ${f.title}`} title="Nowy folder w środku" onclick={() => { creating = f.id; newTitle = ""; expanded[f.id] = true; }}><Icon name="plus" /></button>
        <button class="icon-btn act" aria-label={`Zmień nazwę folderu: ${f.title}`} title="Zmień nazwę" onclick={() => startEdit({ kind: "folder", id: f.id }, f.title)}>
          <svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 13h2.5L13 5.5 10.5 3 3 10.5zM9.5 4l2.5 2.5" /></svg>
        </button>
        <button class="icon-btn act" aria-label={`Przenieś folder: ${f.title}`} title="Przenieś" onclick={() => (moving = { kind: "folder", id: f.id })}><Icon name="folder" /></button>
        <button class="icon-btn act" aria-label={`Usuń folder: ${f.title}`} title="Usuń folder" onclick={() => (deleting = f.id)}><Icon name="close" /></button>
      {/if}
    </div>
    {#if isOpen}
      {#if creating === f.id}{@render newFolderRow(f.id, depth + 1)}{/if}
      {@render level(f.id, depth + 1)}
      {#if !(foldersIn.get(f.id)?.length || bookmarksIn.get(f.id)?.length) && creating !== f.id}
        <p class="hint" style:--depth={depth + 1}>Pusty folder. Przeciągnij tu zakładkę.</p>
      {/if}
    {/if}
  {/each}
  {#each bookmarksIn.get(parent) ?? [] as b (b.id)}
    {@render bookmarkRow(b, depth, null)}
  {/each}
{/snippet}

<div class="panel" role="dialog" aria-modal="true" aria-labelledby="bm-title">
  <header>
    <h2 id="bm-title">Zakładki</h2>
    {#if profile}<span class="who"><span class="dot" style:background={profile.color}></span>{profile.name}</span>{/if}
    <button class="icon-btn" aria-label="Zamknij zakładki" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
  </header>
  <div class="tools">
    <input class="search" bind:this={first} bind:value={filter} placeholder="Filtruj zakładki" aria-label="Filtruj zakładki" spellcheck="false" />
    <button class="tool" onclick={() => { creating = ""; newTitle = ""; filter = ""; }}><Icon name="folder" />Nowy folder</button>
    <button class="tool" onclick={() => shell.switchOverlay("import")}><Icon name="import" />Importuj</button>
  </div>
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  <div
    class="list"
    role="list"
    class:drop={dropTarget === ""}
    ondragover={(e) => { if (e.target === e.currentTarget) dragOver(e, null); }}
    ondrop={(e) => { if (e.target === e.currentTarget || dropTarget === "") void drop(e, null); }}
  >
    {#if shown}
      {#each shown as b (b.id)}
        {@render bookmarkRow(b, 0, b.folderId ? path(b.folderId) : null)}
      {:else}
        <p class="empty">Nic nie pasuje do filtra.</p>
      {/each}
    {:else}
      {#if dragged}
        <div
          class="top-drop"
          class:drop={dropTarget === ""}
          role="listitem"
          ondragover={(e) => dragOver(e, null)}
          ondragleave={() => dropTarget === "" && (dropTarget = null)}
          ondrop={(e) => drop(e, null)}
        >Upuść tutaj, aby przenieść na najwyższy poziom</div>
      {/if}
      {#if creating === ""}{@render newFolderRow("", 0)}{/if}
      {@render level("", 0)}
      {#if !tree.folders.length && !tree.bookmarks.length && creating === null}
        <div class="empty">
          <p>Brak zakładek. Dodaj stronę gwiazdką w pasku adresu albo Ctrl+D.</p>
          <button class="tool" onclick={() => shell.switchOverlay("import")}><Icon name="import" />Importuj z innej przeglądarki</button>
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(660px, calc(100vw - 32px));
    height: min(640px, calc(100vh - 48px)); display: flex; flex-direction: column; gap: 8px;
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    padding: 8px 16px 12px; user-select: text;
  }
  header { display: flex; align-items: center; gap: 10px; }
  h2 { font-size: 18px; font-weight: 600; margin: 8px 0; flex: 1; }
  .who { display: flex; align-items: center; gap: 6px; color: var(--muted); }
  .dot { width: 10px; height: 10px; border-radius: 50%; }
  .tools { display: flex; gap: 6px; }
  .search { flex: 1; min-width: 0; }
  .search, .edit input, .move select {
    background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 8px 10px; outline: none; color: var(--text);
  }
  .search:focus, .edit input:focus, .move select:focus { border-color: var(--accent); }
  .tool { display: flex; align-items: center; gap: 6px; padding: 0 12px; border-radius: var(--radius-field); border: 1px solid var(--line); white-space: nowrap; min-height: 36px; }
  .tool:hover { background: var(--hover); }
  .tool :global(svg) { width: 14px; height: 14px; }
  .list { flex: 1; overflow: auto; min-height: 0; border-radius: 8px; }
  .list.drop, .top-drop.drop, .item.drop { background: color-mix(in srgb, var(--accent) 16%, transparent); box-shadow: inset 0 0 0 1px var(--accent); }
  .top-drop { border: 1px dashed var(--line); border-radius: 8px; padding: 10px; color: var(--muted); text-align: center; margin-bottom: 4px; }
  .item { display: flex; align-items: center; gap: 4px; border-radius: 8px; padding-left: calc(8px + var(--depth, 0) * 18px); min-height: 40px; }
  .item:hover { background: var(--hover); }
  .open { flex: 1; min-width: 0; display: flex; flex-direction: column; text-align: left; padding: 5px 0; }
  .toggle { flex-direction: row; align-items: center; gap: 6px; }
  .toggle small { color: var(--muted); font-size: 12px; margin-left: auto; padding-right: 6px; }
  .chev { display: grid; place-items: center; color: var(--muted); transition: rotate var(--dur) var(--ease); }
  .chev.open { rotate: 90deg; }
  .chev :global(svg), .fi :global(svg) { width: 14px; height: 14px; }
  .fi { display: grid; place-items: center; color: var(--accent); }
  .title, .url { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .toggle .title { font-weight: 600; }
  .url { color: var(--muted); font-size: 12px; }
  .where { color: var(--text); opacity: 0.7; }
  .act { opacity: 0; }
  .item:hover .act, .act:focus-visible { opacity: 1; }
  .edit { flex: 1; display: flex; align-items: center; gap: 6px; padding: 4px 4px 4px 0; }
  .edit input { flex: 1; min-width: 0; }
  .edit button, .danger { padding: 6px 12px; border-radius: 8px; background: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .edit button:disabled { opacity: 0.4; cursor: default; }
  .danger { background: var(--danger); color: #fff; }
  .plain { padding: 6px 12px; border-radius: 8px; }
  .plain:hover { background: var(--hover); }
  .confirm { flex: 1; margin: 0; }
  .move { flex: 1; display: flex; align-items: center; gap: 8px; padding: 4px 4px 4px 0; color: var(--muted); }
  .move select { flex: 1; min-width: 0; }
  .hint { color: var(--muted); font-size: 12px; margin: 2px 0 6px; padding-left: calc(30px + var(--depth, 0) * 18px); }
  .empty { color: var(--muted); text-align: center; margin-top: 40px; display: grid; justify-items: center; gap: 12px; }
  .empty p { margin: 0; }
  .err { color: var(--danger); margin: 0; }
</style>
