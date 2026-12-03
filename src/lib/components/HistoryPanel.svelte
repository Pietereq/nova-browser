<script lang="ts">
  // History of the active tab's profile: search (FTS5 in Rust), open, delete one, clear all.
  import * as api from "../api";
  import type { HistoryEntry } from "../bindings/HistoryEntry";
  import { displayUrl, hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  const profile = $derived(shell.activeProfile);
  let query = $state("");
  let items = $state<HistoryEntry[]>([]);
  let more = $state(false);
  let error = $state("");
  let confirmClear = $state(false);
  let field: HTMLInputElement | undefined = $state();
  let seq = 0;

  $effect(() => field?.focus());

  async function load(append = false) {
    if (!profile) return;
    const s = ++seq;
    try {
      const q = query.trim();
      const page = q
        ? await api.historySearch(profile.id, q)
        : await api.historyList(profile.id, append ? (items.at(-1)?.lastVisit ?? null) : null);
      if (s !== seq) return;
      items = append ? [...items, ...page] : page;
      more = !q && page.length === 100;
      error = "";
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }

  $effect(() => {
    void query;
    void profile?.id;
    void load();
  });

  async function remove(e: HistoryEntry) {
    if (!profile) return;
    try {
      await api.historyDelete(profile.id, e.id);
      items = items.filter((x) => x.id !== e.id);
    } catch (err) {
      error = api.toApiError(err).message;
    }
  }

  async function clearAll() {
    if (!profile) return;
    try {
      await api.historyClear(profile.id);
      items = [];
      confirmClear = false;
    } catch (err) {
      error = api.toApiError(err).message;
    }
  }

  async function open(e: HistoryEntry, ev: MouseEvent) {
    if (ev.button === 1 || ev.ctrlKey) {
      await shell.openInNewTab(e.url, true);
      return;
    }
    await shell.closeOverlay();
    await shell.go(e.url);
  }

  const day = (ms: number) =>
    new Date(ms).toLocaleDateString("pl-PL", { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  const time = (ms: number) => new Date(ms).toLocaleTimeString("pl-PL", { hour: "2-digit", minute: "2-digit" });
</script>

<div class="panel" role="dialog" aria-modal="true" aria-labelledby="history-title">
  <header>
    <h2 id="history-title">Historia</h2>
    {#if profile}<span class="who"><span class="dot" style:background={profile.color}></span>{profile.name}</span>{/if}
    <button class="icon-btn" aria-label="Zamknij historię" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
  </header>
  <input class="search" bind:this={field} bind:value={query} placeholder="Szukaj w historii" aria-label="Szukaj w historii" spellcheck="false" />
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  <div class="list">
    {#each items as e, i (e.id)}
      {#if !query.trim() && (i === 0 || day(items[i - 1]?.lastVisit ?? 0) !== day(e.lastVisit))}<h3>{day(e.lastVisit)}</h3>{/if}
      <div class="item">
        <span class="time">{time(e.lastVisit)}</span>
        <button class="open" title={e.url} onclick={(ev) => open(e, ev)} onauxclick={(ev) => open(e, ev)}>
          <span class="title">{e.title || hostOf(e.url)}</span>
          <span class="url">{displayUrl(e.url)}</span>
        </button>
        <button class="icon-btn del" aria-label={`Usuń z historii: ${e.title || e.url}`} onclick={() => remove(e)}><Icon name="close" /></button>
      </div>
    {:else}
      <p class="empty">{query.trim() ? "Nic nie znaleziono." : "Historia tego profilu jest pusta."}</p>
    {/each}
    {#if more}<button class="more" onclick={() => load(true)}>Pokaż starsze</button>{/if}
  </div>
  <footer>
    {#if confirmClear}
      <span>Usunąć całą historię profilu „{profile?.name}”? Tego nie da się cofnąć.</span>
      <button class="danger" onclick={clearAll}>Usuń wszystko</button>
      <button onclick={() => (confirmClear = false)}>Anuluj</button>
    {:else}
      <button onclick={() => (confirmClear = true)} disabled={!items.length && !query}>Wyczyść historię…</button>
    {/if}
  </footer>
</div>

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(680px, calc(100vw - 32px));
    height: min(640px, calc(100vh - 48px)); display: flex; flex-direction: column; gap: 8px;
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    padding: 8px 16px 12px; user-select: text;
  }
  header { display: flex; align-items: center; gap: 10px; }
  h2 { font-size: 18px; font-weight: 600; margin: 8px 0; flex: 1; }
  .who { display: flex; align-items: center; gap: 6px; color: var(--muted); }
  .dot { width: 10px; height: 10px; border-radius: 50%; }
  .search { background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 8px 10px; outline: none; }
  .search:focus { border-color: var(--accent); }
  .list { flex: 1; overflow: auto; min-height: 0; }
  h3 { font-size: 12px; font-weight: 600; color: var(--muted); margin: 12px 0 4px; text-transform: none; }
  .item { display: flex; align-items: center; gap: 10px; border-radius: 8px; padding: 0 0 0 6px; }
  .item:hover { background: var(--hover); }
  .time { color: var(--muted); font-size: 12px; width: 40px; flex: none; font-variant-numeric: tabular-nums; }
  .open { flex: 1; min-width: 0; display: flex; flex-direction: column; text-align: left; padding: 6px 0; }
  .title, .url { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .url { color: var(--muted); font-size: 12px; }
  .del { opacity: 0; }
  .item:hover .del, .del:focus-visible { opacity: 1; }
  .empty { color: var(--muted); text-align: center; margin-top: 40px; }
  .more { margin: 10px auto; display: block; color: var(--accent); }
  .err { color: var(--danger); margin: 0; }
  footer { display: flex; align-items: center; gap: 10px; justify-content: flex-end; border-top: 1px solid var(--line); padding-top: 10px; }
  footer span { flex: 1; color: var(--muted); }
  footer button { padding: 6px 12px; border-radius: 8px; border: 1px solid var(--line); }
  footer button:disabled { opacity: 0.4; cursor: default; }
  footer .danger { background: var(--danger); color: #fff; border-color: transparent; }
</style>
