<script lang="ts">
  // Settings section "Wydajność" (D-025): how many pages stay loaded, and when background tabs go to sleep.
  import { shell } from "../shell.svelte";

  const LIVE = [2, 3, 4, 6, 8, 12, 16];
  const SLEEP: { value: number; label: string }[] = [
    { value: 0, label: "Nigdy" },
    { value: 1, label: "Po 1 minucie" },
    { value: 5, label: "Po 5 minutach" },
    { value: 15, label: "Po 15 minutach" },
    { value: 60, label: "Po godzinie" },
  ];

  const perf = $derived(shell.settings?.performance);
</script>

{#if perf}
  <section>
    <h3>Wydajność</h3>
    <label class="field">
      <span>Załadowane karty</span>
      <select
        value={perf.liveTabs}
        onchange={(e) => shell.updateSettings({ performance: { liveTabs: Number(e.currentTarget.value) } })}
      >
        {#each LIVE as n (n)}<option value={n}>{n}{n === 4 ? " (domyślnie)" : ""}</option>{/each}
      </select>
    </label>
    <p class="hint">Tyle stron jest naraz w pamięci, razem z widoczną. Pozostałe karty są wyładowane i wczytują się ponownie po otwarciu. Mniej kart to mniej pamięci.</p>
    <label class="field">
      <span>Usypiaj karty w tle</span>
      <select
        value={perf.sleepAfterMinutes}
        onchange={(e) => shell.updateSettings({ performance: { sleepAfterMinutes: Number(e.currentTarget.value) } })}
      >
        {#each SLEEP as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
        {#if !SLEEP.some((o) => o.value === perf.sleepAfterMinutes)}<option value={perf.sleepAfterMinutes}>Po {perf.sleepAfterMinutes} min</option>{/if}
      </select>
    </label>
    <p class="hint">Uśpiona karta zostaje w pamięci, ale jej skrypty i liczniki stoją, a część pamięci jest zwalniana. Budzi się od razu po otwarciu. Karty, które grają dźwięk, nie są usypiane.</p>
  </section>
{/if}

<style>
  h3 { font-size: 14px; font-weight: 600; margin: 18px 0 8px; }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 0 10px; }
  .field { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 34px; }
  select { background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 5px 8px; color: var(--text); }
</style>
