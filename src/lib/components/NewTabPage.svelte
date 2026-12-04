<script lang="ts">
  // The page of an empty tab (D-026): greeting, optional clock, tiles of the first bookmarks, chosen background,
  // and the cards the user picked (D-028). Drawn by NOVA's UI (no web page), so it opens instantly and loads nothing
  // from the network.
  import * as api from "../api";
  import type { Bookmark } from "../bindings/Bookmark";
  import NewTabCards from "./NewTabCards.svelte";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";

  const nt = $derived(shell.settings?.newTab);
  let tiles = $state<Bookmark[]>([]);
  let now = $state(new Date());

  $effect(() => {
    const id = shell.activeProfile?.id;
    void shell.activeBookmarked; // reload after a bookmark is added or removed
    if (!id || !nt?.shortcuts) return;
    api.bookmarksList(id).then(
      (t) => (tiles = t.bookmarks.filter((b) => b.folderId === null && /^https?:/i.test(b.url)).slice(0, 8)),
      () => (tiles = []),
    );
  });
  $effect(() => {
    if (!nt?.clock) return;
    const t = setInterval(() => (now = new Date()), 1000);
    return () => clearInterval(t);
  });

  const time = $derived(now.toLocaleTimeString("pl-PL", { hour: "2-digit", minute: "2-digit" }));
  const date = $derived(now.toLocaleDateString("pl-PL", { weekday: "long", day: "numeric", month: "long" }));
  const bg = $derived(
    nt?.background === "accent"
      ? "radial-gradient(120% 90% at 50% 0%, color-mix(in srgb, var(--accent) 22%, transparent), transparent 70%)"
      : nt?.background === "color"
        ? nt.color
        : "transparent",
  );
  const label = (b: Bookmark) => b.title || hostOf(b.url);
</script>

<div class="ntp" data-nova="newtab" style:background={bg}>
  {#if nt?.clock}
    <p class="clock" aria-label={`Godzina ${time}`}>{time}</p>
    <p class="date">{date}</p>
  {/if}
  {#if nt?.greeting}<p class="big">{nt.greeting}</p>{/if}
  <p class="sub">Wpisz adres albo frazę do wyszukania w pasku adresu.</p>
  {#if nt?.shortcuts && tiles.length}
    <ul class="tiles" aria-label="Skróty z zakładek">
      {#each tiles as b (b.id)}
        <li>
          <button class="tile" title={b.url} onclick={() => shell.go(b.url)}>
            <span class="badge" aria-hidden="true">{label(b).charAt(0).toUpperCase()}</span>
            <span class="name">{label(b)}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if nt?.widgets.length}<NewTabCards kinds={nt.widgets} columns={nt.columns} />{/if}
</div>

<style>
  .ntp {
    position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: safe center;
    text-align: center; color: var(--muted); padding: 16px; border-radius: var(--radius-panel); overflow-y: auto;
  }
  .clock { font-size: 56px; font-weight: 300; color: var(--text); margin: 0; letter-spacing: -0.02em; font-variant-numeric: tabular-nums; }
  .date { margin: 0 0 18px; }
  .date::first-letter { text-transform: uppercase; }
  .big { font-size: 28px; font-weight: 600; color: var(--text); margin: 0 0 6px; letter-spacing: -0.01em; }
  .sub { margin: 0; }
  .tiles { list-style: none; padding: 0; margin: 26px 0 0; display: grid; grid-template-columns: repeat(4, 96px); gap: 10px; }
  .tile { width: 96px; display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 10px 4px; border-radius: var(--radius-field); }
  .tile:hover { background: var(--hover); }
  .badge {
    width: 40px; height: 40px; border-radius: var(--radius-field); display: grid; place-items: center; font-weight: 600;
    background: var(--surface); color: var(--accent); border: 1px solid var(--line);
  }
  .name { font-size: 12px; color: var(--text); max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
