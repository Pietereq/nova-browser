<script lang="ts">
  // Cards of the new tab page (D-028): recent and most visited pages from this profile's history, a note, a task
  // list and this month's calendar. Notes and tasks are stored locally (`widgets_get` / `widgets_set`).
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
  .err { grid-column: 1 / -1; color: var(--danger, #e5484d); font-size: 12px; }
</style>
