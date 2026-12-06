<script lang="ts">
  // Cards of the new tab page (D-028): recent and most visited pages from this profile's history, a note, a task
  // list and this month's calendar. Notes and tasks are stored locally (`widgets_get` / `widgets_set`).
  // D-035: a search field, an analog clock and a countdown timer.
  import * as api from "../api";
  import type { HistoryEntry } from "../bindings/HistoryEntry";
  import type { WidgetData } from "../bindings/WidgetData";
  import type { WidgetKind } from "../bindings/WidgetKind";
  import { WIDGET_LABELS } from "../look";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import { monthGrid } from "../calendar";

  let { kinds, columns }: { kinds: WidgetKind[]; columns: number } = $props();

  let recent = $state<HistoryEntry[]>([]);
  let top = $state<HistoryEntry[]>([]);
  let data = $state<WidgetData | null>(null);
  let task = $state("");
  let failed = $state(false);

  $effect(() => {
    const id = shell.activeProfile?.id;
    if (!id) return;
    if (kinds.includes("recent")) api.historyList(id, null).then((h) => (recent = h.slice(0, 6)), () => (recent = []));
    if (kinds.includes("top")) api.historyTop(id, 6).then((h) => (top = h), () => (top = []));
  });
  $effect(() => {
    if ((kinds.includes("notes") || kinds.includes("todo")) && !data) api.widgetsGet().then((d) => (data = d), () => (failed = true));
  });

  async function store() {
    if (!data) return;
    try {
      await api.widgetsSet(JSON.parse(JSON.stringify(data)) as WidgetData);
      failed = false;
    } catch {
      failed = true;
    }
  }
  let timer: ReturnType<typeof setTimeout> | undefined;
  const storeSoon = () => {
    clearTimeout(timer);
    timer = setTimeout(store, 500);
  };
  $effect(() => () => {
    // Leaving the page saves a note that is still waiting for its timer.
    if (timer) {
      clearTimeout(timer);
      void store();
    }
  });

  function addTask() {
    const text = task.trim();
    if (!data || !text) return;
    data.todos = [...data.todos, { text: text.slice(0, 200), done: false }];
    task = "";
    void store();
  }

  // ---- search ----
  let query = $state("");
  function search() {
    const text = query.trim();
    if (text) void shell.go(text);
  }

  // ---- clock and timer: one ticking clock while either card is shown ----
  let now = $state(new Date());
  $effect(() => {
    if (!kinds.includes("clock") && !kinds.includes("timer")) return;
    const t = setInterval(() => (now = new Date()), 1000);
    return () => clearInterval(t);
  });
  const hands = $derived({
    h: ((now.getHours() % 12) + now.getMinutes() / 60) * 30,
    m: (now.getMinutes() + now.getSeconds() / 60) * 6,
    s: now.getSeconds() * 6,
  });
  const longDate = $derived(now.toLocaleDateString("pl-PL", { weekday: "long", day: "numeric", month: "long" }));

  /** End of the running countdown (ms since epoch), or the seconds left while paused. */
  let endsAt = $state<number | null>(null);
  let pausedLeft = $state(5 * 60);
  let rang = $state(false);
  const left = $derived(endsAt === null ? pausedLeft : Math.max(0, Math.round((endsAt - now.getTime()) / 1000)));
  $effect(() => {
    if (endsAt !== null && left === 0) {
      endsAt = null;
      pausedLeft = 0;
      rang = true;
      shell.notice = { kind: "info", text: "Minutnik: czas minął." };
    }
  });
  const mmss = (n: number) => `${String(Math.floor(n / 60)).padStart(2, "0")}:${String(n % 60).padStart(2, "0")}`;
  function setTimer(min: number) {
    endsAt = null;
    rang = false;
    pausedLeft = min * 60;
  }
  function startStop() {
    rang = false;
    if (endsAt === null) {
      if (pausedLeft <= 0) pausedLeft = 5 * 60;
      endsAt = Date.now() + pausedLeft * 1000;
      now = new Date();
    } else {
      pausedLeft = left;
      endsAt = null;
    }
  }

  const today = new Date();
  const grid = monthGrid(today);
  const month = today.toLocaleDateString("pl-PL", { month: "long", year: "numeric" });
  const label = (h: HistoryEntry) => h.title || hostOf(h.url);
</script>

{#snippet pages(list: HistoryEntry[])}
  {#if list.length}
    <ul class="pages">
      {#each list as h (h.id)}
        <li><button title={h.url} onclick={() => shell.go(h.url)}><span class="t">{label(h)}</span><span class="h">{hostOf(h.url)}</span></button></li>
      {/each}
    </ul>
  {:else}
    <p class="none">Historia jest pusta.</p>
  {/if}
{/snippet}

<div class="cards" style:--cols={columns} data-nova="cards">
  {#each kinds as kind (kind)}
    <section class="card" data-card={kind} aria-label={WIDGET_LABELS[kind]}>
      <h2>{WIDGET_LABELS[kind]}</h2>
      {#if kind === "recent"}
        {@render pages(recent)}
      {:else if kind === "top"}
        {@render pages(top)}
      {:else if kind === "notes"}
        {#if data}
          <textarea bind:value={data.notes} oninput={storeSoon} maxlength="20000" placeholder="Zapisz coś na później" aria-label="Notatka"></textarea>
        {/if}
      {:else if kind === "todo"}
        {#if data}
          <ul class="todos">
            {#each data.todos as t, i (i)}
              <li class:done={t.done}>
                <input type="checkbox" bind:checked={t.done} onchange={store} aria-label={`Zrobione: ${t.text}`} />
                <span>{t.text}</span>
                <button class="x" aria-label={`Usuń zadanie: ${t.text}`} onclick={() => { data!.todos = data!.todos.filter((_, j) => j !== i); void store(); }}>×</button>
              </li>
            {/each}
          </ul>
          <input class="add" bind:value={task} maxlength="200" placeholder="Nowe zadanie i Enter" aria-label="Nowe zadanie"
            onkeydown={(e) => { if (e.key === "Enter") addTask(); }} />
        {/if}
      {:else if kind === "search"}
        <form class="search" onsubmit={(e) => { e.preventDefault(); search(); }}>
          <input bind:value={query} placeholder="Szukaj albo wpisz adres" aria-label="Szukaj albo wpisz adres" data-nova="card-search" />
          <button type="submit" class="go" aria-label="Szukaj">→</button>
        </form>
      {:else if kind === "clock"}
        <div class="analog">
          <svg viewBox="0 0 100 100" role="img" aria-label={now.toLocaleTimeString("pl-PL", { hour: "2-digit", minute: "2-digit" })}>
            <circle cx="50" cy="50" r="46" class="face" />
            {#each Array(12) as _, i (i)}<line x1="50" y1="8" x2="50" y2={i % 3 === 0 ? 15 : 12} class="tick" transform="rotate({i * 30} 50 50)" />{/each}
            <line x1="50" y1="50" x2="50" y2="27" class="hand h" transform="rotate({hands.h} 50 50)" />
            <line x1="50" y1="50" x2="50" y2="16" class="hand m" transform="rotate({hands.m} 50 50)" />
            <line x1="50" y1="56" x2="50" y2="13" class="hand s" transform="rotate({hands.s} 50 50)" />
            <circle cx="50" cy="50" r="2.5" class="pin" />
          </svg>
          <p class="cdate">{longDate}</p>
        </div>
      {:else if kind === "timer"}
        <p class="timer" class:rang aria-live="polite">{mmss(left)}</p>
        <div class="presets">
          {#each [1, 5, 10, 25] as mins (mins)}<button onclick={() => setTimer(mins)}>{mins} min</button>{/each}
        </div>
        <button class="start" onclick={startStop}>{endsAt === null ? "Start" : "Pauza"}</button>
      {:else if kind === "calendar"}
        <p class="month">{month}</p>
        <div class="cal" role="grid" aria-label={month}>
          {#each ["pn", "wt", "śr", "cz", "pt", "sb", "nd"] as d (d)}<span class="wd">{d}</span>{/each}
          {#each grid as day, i (i)}
            <span class:out={!day.inMonth} class:today={day.today}>{day.date}</span>
          {/each}
        </div>
      {/if}
    </section>
  {/each}
  {#if failed}<p class="err" role="alert">Nie udało się zapisać notatki ani zadań.</p>{/if}
</div>

<style>
  .cards {
    display: grid; grid-template-columns: repeat(var(--cols), minmax(0, 260px)); gap: 12px; margin-top: 26px;
    text-align: left; width: 100%; justify-content: center;
  }
  .card {
    background: color-mix(in srgb, var(--surface) 88%, transparent); border: 1px solid var(--line);
    border-radius: var(--radius-panel); padding: 12px 14px; min-height: 140px; display: flex; flex-direction: column;
  }
  h2 { font-size: 13px; font-weight: 600; color: var(--text); margin: 0 0 8px; }
  .pages, .todos { list-style: none; margin: 0; padding: 0; }
  .pages button { width: 100%; display: flex; flex-direction: column; align-items: flex-start; padding: 4px 6px; border-radius: 6px; }
  .pages button:hover { background: var(--hover); }
  .t { color: var(--text); font-size: 12.5px; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .h { font-size: 11px; }
  .none { font-size: 12px; margin: 0; }
  textarea {
    flex: 1; min-height: 110px; resize: vertical; background: var(--field); color: var(--text);
    border: 1px solid var(--line); border-radius: 8px; padding: 6px 8px; font: inherit; font-size: 12.5px;
  }
  .todos li { display: flex; align-items: center; gap: 6px; min-height: 26px; font-size: 12.5px; color: var(--text); }
  .todos li span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .todos li.done span { text-decoration: line-through; color: var(--muted); }
  .todos input[type="checkbox"] { accent-color: var(--accent); }
  .x { color: var(--muted); padding: 0 6px; border-radius: 6px; }
  .x:hover { background: var(--hover); color: var(--text); }
  .add { margin-top: 6px; background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 5px 8px; color: var(--text); }
  .month { margin: 0 0 6px; color: var(--text); font-size: 12.5px; }
  .month::first-letter { text-transform: uppercase; }
  .cal { display: grid; grid-template-columns: repeat(7, 1fr); gap: 2px; text-align: center; font-size: 12px; font-variant-numeric: tabular-nums; }
  .cal span { padding: 3px 0; border-radius: 6px; color: var(--text); }
  .cal .wd { color: var(--muted); font-size: 11px; }
  .cal .out { color: var(--muted); opacity: 0.5; }
  .cal .today { background: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .search { display: flex; gap: 6px; margin-top: auto; margin-bottom: auto; }
  .search input { flex: 1; min-width: 0; background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 8px 10px; color: var(--text); }
  .search input:focus { border-color: var(--accent); outline: none; }
  .go { width: 36px; border-radius: var(--radius-field); background: var(--accent); color: var(--accent-ink); font-weight: 700; }
  .analog { display: flex; flex-direction: column; align-items: center; gap: 4px; }
  .analog svg { width: 96px; height: 96px; }
  .face { fill: color-mix(in srgb, var(--chrome-2) 60%, transparent); stroke: var(--line); stroke-width: 1.5; }
  .tick { stroke: var(--muted); stroke-width: 1.5; stroke-linecap: round; }
  .hand { stroke: var(--text); stroke-linecap: round; }
  .hand.h { stroke-width: 3.5; }
  .hand.m { stroke-width: 2.2; }
  .hand.s { stroke: var(--accent); stroke-width: 1; }
  .pin { fill: var(--accent); }
  .cdate { margin: 0; font-size: 12px; color: var(--muted); }
  .cdate::first-letter { text-transform: uppercase; }
  .timer { margin: 4px 0 8px; font-size: 34px; font-weight: 300; color: var(--text); text-align: center; font-variant-numeric: tabular-nums; }
  .timer.rang { color: var(--accent); animation: blink 0.8s ease-in-out 4; }
  @keyframes blink { 50% { opacity: 0.3; } }
  .presets { display: flex; gap: 4px; justify-content: center; flex-wrap: wrap; }
  .presets button { padding: 3px 8px; border-radius: 6px; border: 1px solid var(--line); font-size: 12px; }
  .presets button:hover, .start:hover { background: var(--hover); }
  .start { margin-top: 8px; padding: 6px; border-radius: var(--radius-field); border: 1px solid var(--line); font-weight: 600; }
  .err { grid-column: 1 / -1; color: var(--danger, #e5484d); font-size: 12px; }
</style>
