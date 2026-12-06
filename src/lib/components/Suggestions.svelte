<script lang="ts">
  // Address-bar suggestions (bookmarks, then history of the active tab's profile). Drawn above the page.
  import { displayUrl } from "../messages";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  const a = $derived(shell.suggestAnchor);
  /** No spaces and a dot or a scheme: opened as an address, otherwise searched. */
  const looksLikeUrl = (t: string) => !/\s/.test(t) && (/^[a-z]+:\/\//i.test(t) || /^[^.]+\.[^.]{2,}/.test(t) || t.startsWith("localhost"));

  async function pick(url: string, e: MouseEvent) {
    e.preventDefault();
    await shell.dismissSuggestions();
    if (e.button === 1 || e.ctrlKey) await shell.openInNewTab(url, true);
    else await shell.go(url);
  }
</script>

<ul id="suggestions" class="list" role="listbox" aria-label="Podpowiedzi" style:left="{a.x}px" style:top="{a.y + 4}px" style:width="{Math.max(a.width, 360)}px">
  {#each shell.suggestions as s, i (s.url)}
    <li role="option" aria-selected={i === shell.suggestIndex} class:sel={i === shell.suggestIndex}>
      <!-- mousedown: act before the address bar loses focus and closes the list -->
      <button tabindex="-1" onmousedown={(e) => pick(s.url, e)}>
        {#if s.kind === "typed"}
          <Icon name={looksLikeUrl(s.url) ? "globe" : "search"} />
          <span class="title">{s.url}</span>
          <span class="url">{looksLikeUrl(s.url) ? "Otwórz" : `Szukaj w ${shell.settings?.search.engineName ?? "wyszukiwarce"}`}</span>
        {:else}
          <Icon name={s.kind === "bookmark" ? "star" : "clock"} />
          <span class="title">{s.title || displayUrl(s.url)}</span>
          <span class="url">{displayUrl(s.url)}</span>
        {/if}
      </button>
    </li>
  {/each}
</ul>

<style>
  .list {
    position: fixed; z-index: 43; list-style: none; margin: 0; padding: 4px; max-width: calc(100vw - 16px);
    background: var(--surface); border: 1px solid var(--line); border-radius: 10px; box-shadow: var(--shadow);
  }
  button { display: flex; align-items: center; gap: 10px; width: 100%; padding: 7px 10px; border-radius: 6px; text-align: left; color: var(--muted); }
  .sel button, button:hover { background: var(--hover); color: var(--text); }
  .title { color: var(--text); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; flex: 0 1 auto; min-width: 0; }
  .url { font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; flex: 1 1 0; min-width: 0; }
</style>
