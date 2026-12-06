<script lang="ts">
  // The page of an empty tab (D-026): greeting, optional clock, tiles of the first bookmarks, chosen background,
  // and the cards the user picked (D-028). Drawn by NOVA's UI (no web page), so it opens instantly and loads nothing
  // from the network.
  import * as api from "../api";
  import type { Bookmark } from "../bindings/Bookmark";
  import NewTabCards from "./NewTabCards.svelte";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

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

  const time = $derived(
    now.toLocaleTimeString("pl-PL", { hour: "2-digit", minute: "2-digit", ...(nt?.clockSeconds ? { second: "2-digit" } : {}) }),
  );
  // Analog hands (D-036), in degrees from twelve o'clock.
  const hourDeg = $derived(((now.getHours() % 12) + now.getMinutes() / 60) * 30);
  const minDeg = $derived((now.getMinutes() + now.getSeconds() / 60) * 6);
  const secDeg = $derived(now.getSeconds() * 6);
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
  {#if nt?.background === "image" && shell.backgroundUrl}<div class="img" aria-hidden="true"></div>{/if}
  <!-- D-035: the page's own way into its settings: clock, cards, background. -->
  <button class="edit" data-nova="newtab-edit" title="Dostosuj tę stronę: zegar, karty, tło" onclick={() => shell.openCustomize("newTab")}>
    <Icon name="brush" /><span>Dostosuj stronę</span>
  </button>
  {#if nt?.clock}
    <div class="clockbox {nt.clockPlace} {nt.clockSize}" data-nova="newtab-clock" role="timer" aria-label={`Godzina ${time}`}>
      {#if nt.clockStyle === "analog"}
        <svg class="dial" viewBox="0 0 100 100" aria-hidden="true">
          <circle cx="50" cy="50" r="47" class="face" />
          {#each Array.from({ length: 12 }, (_, i) => i) as i (i)}
            <line x1="50" y1="7" x2="50" y2={i % 3 === 0 ? 14 : 11} class="tick" transform={`rotate(${i * 30} 50 50)`} />
          {/each}
          <line x1="50" y1="50" x2="50" y2="27" class="hand hour" transform={`rotate(${hourDeg} 50 50)`} />
          <line x1="50" y1="50" x2="50" y2="15" class="hand min" transform={`rotate(${minDeg} 50 50)`} />
          {#if nt.clockSeconds}<line x1="50" y1="56" x2="50" y2="12" class="hand sec" transform={`rotate(${secDeg} 50 50)`} />{/if}
          <circle cx="50" cy="50" r="2.5" class="pin" />
        </svg>
      {:else}
        <p class="clock">{time}</p>
      {/if}
      {#if nt.clockDate}<p class="date">{date}</p>{/if}
    </div>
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
  .ntp > :not(.img) { position: relative; }
  .img {
    position: absolute; inset: 0; overflow: hidden; border-radius: inherit; pointer-events: none;
  }
  .img::before {
    content: ""; position: absolute; inset: calc(var(--img-blur, 0px) * -2);
    background: var(--bg-image) center / cover no-repeat; filter: blur(var(--img-blur, 0px)); opacity: var(--img-opacity, 1);
  }
  .img::after { content: ""; position: absolute; inset: 0; background: color-mix(in srgb, var(--chrome) var(--dim, 55%), transparent); }
  .edit {
    position: absolute; top: 12px; right: 12px; z-index: 1; display: flex; align-items: center; gap: 6px; padding: 6px 10px;
    border-radius: var(--radius-field); color: var(--muted); font-size: 12px; opacity: 0.75;
    background: color-mix(in srgb, var(--surface) 70%, transparent); border: 1px solid var(--line);
  }
  .edit:hover { opacity: 1; color: var(--text); background: var(--surface); }
  .ntp > .edit { position: absolute; }
  .clockbox { display: flex; flex-direction: column; align-items: center; margin-bottom: 18px; }
  /* In a corner (D-036): out of the page's flow, so the rest stays centred. */
  .ntp > .clockbox:not(.center) { position: absolute; margin: 0; z-index: 1; }
  .clockbox.topLeft { top: 20px; left: 24px; align-items: flex-start; }
  .clockbox.bottomLeft { bottom: 20px; left: 24px; align-items: flex-start; }
  .clockbox.bottomRight { bottom: 20px; right: 24px; align-items: flex-end; }
  .clock { font-size: 56px; font-weight: 300; color: var(--text); margin: 0; letter-spacing: -0.02em; font-variant-numeric: tabular-nums; line-height: 1.1; }
  .small .clock { font-size: 34px; }
  .large .clock { font-size: 92px; font-weight: 200; }
  .dial { width: 140px; height: 140px; margin-bottom: 6px; }
  .small .dial { width: 88px; height: 88px; }
  .large .dial { width: 210px; height: 210px; }
  .face { fill: color-mix(in srgb, var(--surface) 60%, transparent); stroke: var(--line); stroke-width: 1.5; }
  .tick { stroke: var(--muted); stroke-width: 1.5; stroke-linecap: round; }
  .hand { stroke: var(--text); stroke-linecap: round; }
  .hand.hour { stroke-width: 4; }
  .hand.min { stroke-width: 2.5; }
  .hand.sec { stroke: var(--accent); stroke-width: 1.2; }
  .pin { fill: var(--accent); }
  .date { margin: 0; }
  .small .date { font-size: 12px; }
  .large .date { font-size: 16px; }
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
