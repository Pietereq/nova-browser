<script lang="ts">
  // Settings section "Wyszukiwarka" (D-029): what the address bar searches with. Ready-made engines or your own.
  import { shell } from "../shell.svelte";
  import { toApiError } from "../api";
  import { ENGINES, keywordProblem, presetOf, templateProblem } from "../search";
  import type { SearchKeyword } from "../bindings/SearchKeyword";

  const search = $derived(shell.settings?.search);
  const current = $derived(search ? presetOf(search.urlTemplate) : "duckduckgo");
  let customName = $state("");
  let customUrl = $state("");
  let editing = $state(false);
  const problem = $derived(customUrl ? templateProblem(customUrl.trim()) : null);

  function choose(id: string) {
    if (id === "custom") {
      customName = current === "custom" ? (search?.engineName ?? "") : "";
      customUrl = current === "custom" ? (search?.urlTemplate ?? "") : "https://";
      editing = true;
      return;
    }
    const e = ENGINES.find((x) => x.id === id);
    if (e) {
      editing = false;
      void shell.updateSettings({ search: { engineName: e.name, urlTemplate: e.url } });
    }
  }

  // Search shortcuts (D-029): "yt koty" searches YouTube. The list is saved whole.
  const keywords = $derived(search?.keywords ?? []);
  let draft = $state<SearchKeyword>({ keyword: "", name: "", urlTemplate: "https://" });
  let adding = $state(false);
  let kwError = $state("");
  const draftProblem = $derived(adding && draft.keyword ? keywordProblem(draft, keywords, -1) : null);
  async function storeKeywords(list: SearchKeyword[]) {
    kwError = "";
    try {
      await shell.updateSettings({ search: { keywords: list } });
      return true;
    } catch (e) {
      kwError = toApiError(e).message;
      return false;
    }
  }
  async function addKeyword() {
    const k = { keyword: draft.keyword.trim().toLowerCase(), name: draft.name.trim(), urlTemplate: draft.urlTemplate.trim() };
    if (keywordProblem(k, keywords, -1)) return;
    if (await storeKeywords([...keywords, k])) {
      draft = { keyword: "", name: "", urlTemplate: "https://" };
      adding = false;
    }
  }

  function saveCustom() {
    if (problem || !customName.trim()) return;
    void shell.updateSettings({ search: { engineName: customName.trim(), urlTemplate: customUrl.trim() } }).then(() => (editing = false));
  }
</script>

{#if search}
  <section data-nova="search">
    <h3>Wyszukiwarka</h3>
    <label class="field">
      <span>Szukaj w pasku adresu przez</span>
      <select value={editing ? "custom" : current} onchange={(e) => choose(e.currentTarget.value)} aria-label="Wyszukiwarka">
        {#each ENGINES as e (e.id)}<option value={e.id}>{e.name}</option>{/each}
        <option value="custom">{current === "custom" && !editing ? `Własna: ${search.engineName}` : "Własna…"}</option>
      </select>
    </label>
    {#if editing}
      <div class="custom">
        <input class="text" maxlength="40" bind:value={customName} placeholder="Nazwa, np. Wikipedia" aria-label="Nazwa wyszukiwarki" />
        <input class="text" bind:value={customUrl} placeholder={"https://pl.wikipedia.org/w/index.php?search={query}"} aria-label="Adres wyszukiwania" />
        {#if problem}<p class="err" role="alert">{problem}</p>{/if}
        <div class="row">
          <button class="small" onclick={() => (editing = false)}>Anuluj</button>
          <button class="small primary" disabled={!!problem || !customName.trim()} onclick={saveCustom}>Zapisz</button>
        </div>
      </div>
    {/if}
    <p class="hint">Wpisz frazę w pasku adresu i naciśnij Enter. Wyszukiwarka nie dostaje nic, dopóki sam czegoś nie wyszukasz.</p>

    <h3 class="minor">Skróty wyszukiwania</h3>
    <p class="hint">Wpisz skrót, spację i frazę, np. <b>yt koty</b> albo <b>w Kraków</b> — szuka od razu we wskazanej witrynie.</p>
    <ul class="kws" data-nova="keywords">
      {#each keywords as k (k.keyword)}
        <li>
          <code>{k.keyword}</code><span class="kname">{k.name}</span>
          <button class="small ghost" aria-label={`Usuń skrót ${k.keyword} (${k.name})`} onclick={() => storeKeywords(keywords.filter((o) => o.keyword !== k.keyword))}>Usuń</button>
        </li>
      {:else}
        <li class="none">Brak skrótów.</li>
      {/each}
    </ul>
    {#if adding}
      <div class="custom">
        <div class="row3">
          <input class="text kw" maxlength="12" bind:value={draft.keyword} placeholder="skrót" aria-label="Skrót" />
          <input class="text" maxlength="40" bind:value={draft.name} placeholder="Nazwa, np. Allegro" aria-label="Nazwa witryny" />
        </div>
        <input class="text" bind:value={draft.urlTemplate} placeholder={"https://allegro.pl/listing?string={query}"} aria-label="Adres wyszukiwania ze skrótem" />
        {#if draftProblem}<p class="err" role="alert">{draftProblem}</p>{/if}
        <div class="row">
          <button class="small" onclick={() => (adding = false)}>Anuluj</button>
          <button class="small primary" disabled={!draft.keyword || !!draftProblem} onclick={addKeyword}>Dodaj</button>
        </div>
      </div>
    {:else}
      <button class="small" onclick={() => (adding = true)} disabled={keywords.length >= 40}>Dodaj skrót…</button>
    {/if}
    {#if kwError}<p class="err" role="alert">{kwError}</p>{/if}
  </section>
{/if}

<style>
  h3 { font-size: 14px; font-weight: 600; margin: 18px 0 8px; }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 0 10px; }
  .field { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 34px; }
  select, .text { background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 5px 8px; color: var(--text); }
  .custom { display: flex; flex-direction: column; gap: 6px; margin: 6px 0; }
  .row { display: flex; justify-content: flex-end; gap: 6px; }
  .small { padding: 4px 10px; border-radius: 8px; border: 1px solid var(--line); }
  .small.primary { background: var(--accent); color: var(--accent-ink); border-color: transparent; }
  .small:disabled { opacity: 0.5; }
  .err { color: var(--danger, #e5484d); font-size: 12px; margin: 0; }
  .minor { font-size: 13px; margin-top: 14px; }
  .kws { list-style: none; margin: 4px 0 8px; padding: 0; display: grid; grid-template-columns: 1fr 1fr; gap: 2px 10px; }
  .kws li { display: flex; align-items: center; gap: 8px; min-height: 28px; }
  .kws code { min-width: 28px; padding: 1px 6px; border-radius: 6px; background: var(--field); border: 1px solid var(--line); font-size: 12px; text-align: center; }
  .kname { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .small.ghost { border-color: transparent; color: var(--muted); font-size: 11.5px; }
  .small.ghost:hover { color: var(--text); background: var(--hover); }
  .none { color: var(--muted); font-size: 12px; }
  .row3 { display: grid; grid-template-columns: 90px 1fr; gap: 6px; }
</style>
