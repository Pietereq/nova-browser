<script lang="ts">
  // Bookmarks of the active tab's profile: open, rename, remove.
  import * as api from "../api";
  import type { Bookmark } from "../bindings/Bookmark";
  import { displayUrl } from "../messages";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  const profile = $derived(shell.activeProfile);
  let items = $state<Bookmark[]>([]);
  let filter = $state("");
  let editing = $state<string | null>(null);
  let draft = $state("");
  let error = $state("");
  let first: HTMLInputElement | undefined = $state();
  $effect(() => first?.focus());

  $effect(() => {
    const p = profile;
    if (!p) return;
    api.bookmarksList(p.id).then((b) => (items = b), (e) => (error = api.toApiError(e).message));
  });

  const shown = $derived.by(() => {
    const words = filter.toLowerCase().split(/\s+/).filter(Boolean);
    return items.filter((b) => words.every((w) => `${b.title} ${b.url}`.toLowerCase().includes(w)));
  });

  async function open(b: Bookmark, ev: MouseEvent) {
    if (ev.button === 1 || ev.ctrlKey) {
      await shell.openInNewTab(b.url, true);
      return;
    }
    await shell.closeOverlay();
    await shell.go(b.url);
  }

  async function remove(b: Bookmark) {
    if (!profile) return;
    try {
      await api.bookmarkRemove(profile.id, b.id);
      items = items.filter((x) => x.id !== b.id);
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }

  async function save(b: Bookmark) {
    if (!profile) return;
    try {
      const updated = await api.bookmarkRename(profile.id, b.id, draft);
      items = items.map((x) => (x.id === b.id ? updated : x));
      editing = null;
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
</script>

<div class="panel" role="dialog" aria-modal="true" aria-labelledby="bm-title">
  <header>
    <h2 id="bm-title">Zakładki</h2>
    {#if profile}<span class="who"><span class="dot" style:background={profile.color}></span>{profile.name}</span>{/if}
    <button class="icon-btn" aria-label="Zamknij zakładki" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
  </header>
  <input class="search" bind:this={first} bind:value={filter} placeholder="Filtruj zakładki" aria-label="Filtruj zakładki" spellcheck="false" />
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  <div class="list">
    {#each shown as b (b.id)}
      <div class="item">
        {#if editing === b.id}
          <form class="edit" onsubmit={(e) => { e.preventDefault(); void save(b); }}>
            <!-- svelte-ignore a11y_autofocus -->
            <input bind:value={draft} autofocus aria-label="Nazwa zakładki" maxlength="300" onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); editing = null; } }} />
            <button type="submit">Zapisz</button>
          </form>
        {:else}
          <button class="open" title={b.url} onclick={(ev) => open(b, ev)} onauxclick={(ev) => open(b, ev)}>
            <span class="title">{b.title}</span>
            <span class="url">{displayUrl(b.url)}</span>
          </button>
          <button class="icon-btn act" aria-label={`Zmień nazwę: ${b.title}`} title="Zmień nazwę" onclick={() => { editing = b.id; draft = b.title; }}>
            <svg class="i" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 13h2.5L13 5.5 10.5 3 3 10.5zM9.5 4l2.5 2.5" /></svg>
          </button>
          <button class="icon-btn act" aria-label={`Usuń zakładkę: ${b.title}`} title="Usuń" onclick={() => remove(b)}><Icon name="close" /></button>
        {/if}
      </div>
    {:else}
      <p class="empty">{items.length ? "Nic nie pasuje do filtra." : "Brak zakładek. Dodaj stronę gwiazdką w pasku adresu albo Ctrl+D."}</p>
    {/each}
  </div>
</div>

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(620px, calc(100vw - 32px));
    height: min(600px, calc(100vh - 48px)); display: flex; flex-direction: column; gap: 8px;
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    padding: 8px 16px 12px; user-select: text;
  }
  header { display: flex; align-items: center; gap: 10px; }
  h2 { font-size: 18px; font-weight: 600; margin: 8px 0; flex: 1; }
  .who { display: flex; align-items: center; gap: 6px; color: var(--muted); }
  .dot { width: 10px; height: 10px; border-radius: 50%; }
  .search, .edit input { background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 8px 10px; outline: none; }
  .search:focus, .edit input:focus { border-color: var(--accent); }
  .list { flex: 1; overflow: auto; min-height: 0; }
  .item { display: flex; align-items: center; gap: 4px; border-radius: 8px; padding-left: 8px; min-height: 44px; }
  .item:hover { background: var(--hover); }
  .open { flex: 1; min-width: 0; display: flex; flex-direction: column; text-align: left; padding: 6px 0; }
  .title, .url { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .url { color: var(--muted); font-size: 12px; }
  .act { opacity: 0; }
  .item:hover .act, .act:focus-visible { opacity: 1; }
  .edit { flex: 1; display: flex; gap: 6px; padding: 4px 4px 4px 0; }
  .edit input { flex: 1; }
  .edit button { padding: 6px 12px; border-radius: 8px; background: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .empty { color: var(--muted); text-align: center; margin-top: 40px; }
  .err { color: var(--danger); margin: 0; }
</style>
