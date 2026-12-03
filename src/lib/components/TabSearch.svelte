<script lang="ts">
  // Search open tabs of every workspace (Ctrl+Shift+A). Enter or click activates the tab, switching workspace.
  import type { TabInfo } from "../bindings/TabInfo";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import Favicon from "./Favicon.svelte";

  let query = $state("");
  let index = $state(0);
  let input: HTMLInputElement | undefined = $state();
  let list: HTMLUListElement | undefined = $state();

  const MAX = 50;
  const title = (t: TabInfo) => t.title || hostOf(t.url) || t.url || "Nowa karta";
  const ws = (t: TabInfo) => shell.workspaces.find((w) => w.id === t.workspaceId);
  const position = (t: TabInfo) => shell.workspaces.findIndex((w) => w.id === t.workspaceId);

  /** Every word of the query must appear in the title or URL; current workspace first, then switcher order. */
  const results = $derived.by(() => {
    const words = query.toLocaleLowerCase().split(/\s+/).filter(Boolean);
    const hits = shell.allTabs.filter((t) => {
      const hay = `${t.title} ${t.url}`.toLocaleLowerCase();
      return words.every((w) => hay.includes(w));
    });
    const rank = (t: TabInfo) => (t.workspaceId === shell.currentWorkspace ? -1 : position(t));
    return hits.sort((a, b) => rank(a) - rank(b)).slice(0, MAX);
  });

  $effect(() => {
    input?.focus();
  });

  $effect(() => {
    void query;
    index = 0;
  });

  $effect(() => {
    list?.querySelector<HTMLElement>(`[data-i="${index}"]`)?.scrollIntoView({ block: "nearest" });
  });

  async function pick(t: TabInfo | undefined) {
    if (!t) return;
    await shell.closeOverlay();
    await shell.activate(t.id);
  }

  function keys(e: KeyboardEvent) {
    const n = results.length;
    if (e.key === "ArrowDown" && n) {
      e.preventDefault();
      index = (index + 1) % n;
    } else if (e.key === "ArrowUp" && n) {
      e.preventDefault();
      index = (index + n - 1) % n;
    } else if (e.key === "Enter") {
      e.preventDefault();
      void pick(results[index]);
    }
  }
</script>

<div class="box" role="dialog" aria-label="Szukaj kart">
  <input
    bind:this={input}
    bind:value={query}
    onkeydown={keys}
    placeholder="Szukaj w otwartych kartach wszystkich obszarów"
    aria-label="Szukaj kart"
    aria-controls="tabsearch-list"
    aria-activedescendant={results.length ? `ts-${index}` : undefined}
    role="combobox"
    aria-expanded="true"
  />
  <ul id="tabsearch-list" role="listbox" bind:this={list}>
    {#each results as t, i (t.id)}
      {@const w = ws(t)}
      <li id={`ts-${i}`} data-i={i} role="option" aria-selected={i === index}>
        <button tabindex="-1" class:sel={i === index} onmouseenter={() => (index = i)} onclick={() => pick(t)}>
          <Favicon tab={t} />
          <span class="text">
            <span class="title">{title(t)}</span>
            {#if t.url}<span class="url">{t.url}</span>{/if}
          </span>
          {#if t.id === shell.activeId}<small>bieżąca</small>{/if}
          {#if w}<span class="ws" style:--ws={w.color} title={`Obszar ${w.name}`}>{w.icon} {w.name}</span>{/if}
        </button>
      </li>
    {:else}
      <li class="empty">{query ? "Żadna otwarta karta nie pasuje." : "Brak otwartych kart."}</li>
    {/each}
  </ul>
</div>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="catch" onclick={() => shell.closeOverlay()}></div>

<style>
  .catch { position: fixed; inset: 0; z-index: 41; background: var(--scrim); }
  .box {
    position: fixed; z-index: 42; left: 50%; top: 56px; translate: -50% 0; width: min(620px, calc(100vw - 32px));
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    display: flex; flex-direction: column; overflow: hidden;
  }
  input {
    height: 44px; padding: 0 16px; border: 0; border-bottom: 1px solid var(--line); background: transparent; color: var(--text);
    font-size: 15px; outline: none;
  }
  ul { list-style: none; margin: 0; padding: 4px; max-height: min(420px, calc(100vh - 140px)); overflow: auto; }
  button { display: flex; align-items: center; gap: 10px; width: 100%; padding: 7px 10px; border-radius: 8px; text-align: left; }
  button.sel { background: var(--hover); }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .title, .url { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .url { color: var(--muted); font-size: 12px; }
  small { color: var(--muted); font-size: 11px; }
  .ws {
    flex: none; max-width: 140px; padding: 2px 8px; border-radius: 999px; font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
    background: color-mix(in srgb, var(--ws) 24%, transparent);
  }
  .empty { padding: 14px 12px; color: var(--muted); }
</style>
