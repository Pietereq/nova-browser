<script lang="ts">
  // Settings section "Wyszukiwarka" (D-029): what the address bar searches with. Ready-made engines or your own.
  import { shell } from "../shell.svelte";
  import { ENGINES, presetOf, templateProblem } from "../search";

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
</style>
