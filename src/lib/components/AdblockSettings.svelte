<script lang="ts">
  // Settings section "Blokowanie reklam" (D-021): on/off, filter lists, update, daily totals, site exceptions.
  import * as api from "../api";
  import type { AdblockStatus } from "../bindings/AdblockStatus";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  let status = $state<AdblockStatus | null>(null);
  let error = $state("");
  let profileId = $state(shell.activeProfile?.id ?? shell.profiles[0]?.id ?? "");
  let exceptions = $state<string[]>([]);

  async function load() {
    try {
      status = await api.adblockStatus();
      error = "";
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
  $effect(() => {
    void shell.adblockTick;
    void load();
  });

  async function loadExceptions(id: string) {
    if (!id) return;
    try {
      exceptions = await api.adblockExceptions(id);
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
  $effect(() => void loadExceptions(profileId));

  async function act(f: () => Promise<unknown>) {
    try {
      await f();
      error = "";
    } catch (e) {
      error = api.toApiError(e).message;
    }
    await load();
  }

  const setList = (id: string, on: boolean) =>
    act(async () => {
      shell.settings = await api.adblockSetList(id, on);
    });
  const update = () => act(() => api.adblockUpdateNow());
  const clearStats = () => act(() => api.adblockClearStats());
  const removeException = (host: string) =>
    act(async () => {
      await api.adblockRemoveException(profileId, host);
      await loadExceptions(profileId);
    });

  const fmtDate = new Intl.DateTimeFormat("pl-PL", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  const fmtDay = new Intl.DateTimeFormat("pl-PL", { weekday: "short", day: "numeric" });
  const enabled = $derived(shell.settings?.adblock.enabled ?? true);
  const week = $derived(status?.daily.reduce((a, d) => a + d.blocked, 0) ?? 0);
  const peak = $derived(Math.max(1, ...(status?.daily.map((d) => d.blocked) ?? [])));
  /** The last 7 days oldest first, with zero for days without blocks. */
  const days = $derived.by(() => {
    const byDay = new Map(status?.daily.map((d) => [d.day, d.blocked]) ?? []);
    const out: { day: string; label: string; n: number }[] = [];
    for (let i = 6; i >= 0; i--) {
      const d = new Date();
      d.setDate(d.getDate() - i);
      const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
      out.push({ day: key, label: fmtDay.format(d), n: byDay.get(key) ?? 0 });
    }
    return out;
  });
</script>

<section id="settings-adblock">
  <h3>Blokowanie reklam</h3>
  <label class="row"><span>Blokuj reklamy i skrypty śledzące</span>
    <input type="checkbox" checked={enabled} onchange={(e) => shell.updateSettings({ adblock: { enabled: e.currentTarget.checked } })} />
  </label>
  <p class="hint">Filtry działają na urządzeniu. NOVA liczy tylko dzienne sumy zablokowanych elementów, bez adresów stron.</p>

  {#if error}<p class="err" role="alert">{error}</p>{/if}

  {#if status}
    <div class="lists" class:off={!enabled}>
      {#each status.lists as l (l.id)}
        <label class="list">
          <input type="checkbox" checked={l.enabled} disabled={!enabled} onchange={(e) => setList(l.id, e.currentTarget.checked)} />
          <span class="ln">{l.name}</span>
          <small>
            {#if l.updatedAt}{l.rules.toLocaleString("pl-PL")} reguł · {fmtDate.format(new Date(l.updatedAt))}
            {:else if l.enabled}jeszcze nie pobrana{:else}wyłączona{/if}
          </small>
        </label>
      {/each}
    </div>
    <div class="actions">
      <button class="imp" disabled={!enabled || status.updating} onclick={update}>
        {status.updating ? "Pobieram listy…" : "Aktualizuj teraz"}
      </button>
      <span class="hint">Listy odświeżają się same raz na dobę.</span>
    </div>
    {#if status.lastError}<p class="err">Ostatnia aktualizacja nie powiodła się: {status.lastError}</p>{/if}

    <h4>Ostatnie 7 dni: {week.toLocaleString("pl-PL")} zablokowanych</h4>
    <div class="chart" role="img" aria-label={days.map((d) => `${d.label}: ${d.n}`).join(", ")}>
      {#each days as d (d.day)}
        <div class="bar" title={`${d.label}: ${d.n}`}>
          <span class="fill" class:zero={d.n === 0} style:height="{Math.round((d.n / peak) * 100)}%"></span>
          <small>{d.label}</small>
        </div>
      {/each}
    </div>
    <button class="link" onclick={clearStats}>Wyczyść statystyki</button>
  {/if}

  <h4>Wyłączone na stronach</h4>
  {#if shell.profiles.length > 1}
    <label class="row"><span>Profil</span>
      <select bind:value={profileId}>
        {#each shell.profiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </select>
    </label>
  {/if}
  {#if exceptions.length === 0}
    <p class="hint">Brak. Blokowanie na danej stronie wyłączysz ikoną tarczy w pasku adresu.</p>
  {:else}
    <ul class="ex">
      {#each exceptions as host (host)}
        <li>
          <span>{host}</span>
          <button class="icon-btn" aria-label={`Włącz blokowanie na ${host}`} title="Włącz blokowanie z powrotem" onclick={() => removeException(host)}>
            <Icon name="close" />
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  h3 { font-size: 14px; font-weight: 600; margin: 18px 0 8px; }
  h4 { font-size: 13px; font-weight: 600; margin: 14px 0 6px; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 36px; }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 0; }
  .err { color: var(--danger); font-size: 12px; margin: 4px 0; }
  .lists { display: flex; flex-direction: column; margin: 6px 0; }
  .lists.off { opacity: 0.5; }
  .list { display: grid; grid-template-columns: auto 1fr auto; align-items: center; gap: 8px; min-height: 30px; }
  .list small { color: var(--muted); font-size: 12px; font-variant-numeric: tabular-nums; }
  .actions { display: flex; align-items: center; gap: 10px; margin: 6px 0; }
  .imp { padding: 6px 12px; border-radius: 8px; border: 1px solid var(--line); }
  .imp:hover:not(:disabled) { background: var(--hover); }
  .imp:disabled { opacity: 0.5; cursor: default; }
  .chart { display: grid; grid-template-columns: repeat(7, 1fr); gap: 6px; height: 72px; margin: 4px 0 6px; }
  .bar { display: flex; flex-direction: column; justify-content: flex-end; align-items: center; gap: 4px; min-width: 0; }
  .fill { width: 100%; min-height: 2px; border-radius: 4px 4px 1px 1px; background: var(--accent); opacity: 0.8; }
  .fill.zero { background: var(--line); opacity: 1; }
  .bar small { color: var(--muted); font-size: 10px; white-space: nowrap; }
  .link { color: var(--muted); font-size: 12px; text-decoration: underline; text-underline-offset: 2px; }
  .link:hover { color: var(--text); }
  select { background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 4px 8px; color: var(--text); }
  .ex { list-style: none; margin: 4px 0; padding: 0; }
  .ex li { display: flex; align-items: center; justify-content: space-between; min-height: 32px; }
  input[type="checkbox"] { accent-color: var(--accent); }
</style>
