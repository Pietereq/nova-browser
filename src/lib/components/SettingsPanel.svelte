<script lang="ts">
  import { shell } from "../shell.svelte";
  import AdblockSettings from "./AdblockSettings.svelte";
  import AppearanceSettings from "./AppearanceSettings.svelte";
  import Icon from "./Icon.svelte";
  import KeySettings from "./KeySettings.svelte";
  import SearchSettings from "./SearchSettings.svelte";
  import PerformanceSettings from "./PerformanceSettings.svelte";
  import OtherSettings from "./OtherSettings.svelte";
  import { ACCENTS } from "../themes";

  let newName = $state("");
  /** Profile being edited (inline), and the one waiting for delete confirmation. */
  let editing = $state<{ id: string; name: string; color: string } | null>(null);
  let confirmDelete = $state<string | null>(null);

  async function saveEdit(e: SubmitEvent) {
    e.preventDefault();
    if (editing && (await shell.editProfile(editing.id, editing.name, editing.color))) editing = null;
  }
  // Tabs (D-030). A search looks through all of them.
  const TABS = [
    { id: "general", label: "Ogólne" },
    { id: "privacy", label: "Prywatność" },
    { id: "tools", label: "Wydajność i skróty" },
    { id: "other", label: "Inne" },
  ] as const;
  type Tab = (typeof TABS)[number]["id"];
  let tab = $state<Tab>("general");

  let first: HTMLButtonElement | undefined = $state();
  $effect(() => {
    const f = shell.settingsFocus;
    if (f) {
      shell.settingsFocus = null;
      tab = f === "adblock" ? "privacy" : "other";
      requestAnimationFrame(() => document.getElementById(`settings-${f}`)?.scrollIntoView({ block: "start" }));
    } else first?.focus();
  });


  // Search (D-026): sections without the phrase are hidden.
  let query = $state("");
  let body: HTMLDivElement | undefined = $state();
  let nothing = $state(false);
  $effect(() => {
    const q = query.trim().toLocaleLowerCase("pl");
    void shell.settings;
    if (!body) return;
    let shown = 0;
    for (const sec of body.querySelectorAll<HTMLElement>(":scope > div > section, :scope > div > * > section")) {
      const hit = !q || (sec.textContent ?? "").toLocaleLowerCase("pl").includes(q);
      sec.hidden = !hit;
      if (hit) shown++;
    }
    nothing = shown === 0;
  });

  async function add(e: SubmitEvent) {
    e.preventDefault();
    if (await shell.createProfile(newName)) newName = "";
  }
</script>

<div class="panel" role="dialog" aria-modal="true" aria-labelledby="settings-title">
  <header>
    <h2 id="settings-title">Ustawienia</h2>
    <button bind:this={first} class="icon-btn" aria-label="Zamknij ustawienia" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
  </header>

  <div class="tools">
    <input class="search" type="search" bind:value={query} placeholder="Szukaj w ustawieniach" aria-label="Szukaj w ustawieniach" />
    <button class="imp" onclick={() => shell.switchOverlay("customize")}>Dostosuj wygląd…</button>
  </div>
  {#if !query.trim()}
    <div class="tabs" role="tablist" aria-label="Działy ustawień">
      {#each TABS as t (t.id)}
        <button role="tab" id={`settings-tab-${t.id}`} aria-selected={tab === t.id} class:on={tab === t.id} onclick={() => (tab = t.id)}>{t.label}</button>
      {/each}
    </div>
  {/if}
  {#if nothing}<p class="hint">Nic nie pasuje do „{query}”.</p>{/if}

  {#if shell.settings}
  <div class="body" bind:this={body}>
    <div role="tabpanel" aria-labelledby="settings-tab-general" hidden={!!query.trim() ? false : tab !== "general"}>
    <AppearanceSettings />

    <section>
      <h3>Profile</h3>
      <p class="hint">Każdy obszar roboczy używa jednego profilu (logowania, ciasteczka, historia, zakładki). Profil wybierasz przy tworzeniu obszaru.</p>
      <ul class="profiles">
        {#each shell.profiles as p (p.id)}
          <li>
            {#if editing?.id === p.id}
              <form class="edit" onsubmit={saveEdit}>
                <input bind:value={editing.name} maxlength="40" aria-label="Nazwa profilu" />
                <div class="swatches" role="radiogroup" aria-label="Kolor profilu">
                  {#each ACCENTS as c (c)}
                    <button type="button" role="radio" aria-checked={editing.color === c} aria-label={`Kolor ${c}`} class="sw" class:on={editing.color === c} style:background={c} onclick={() => editing && (editing.color = c)}></button>
                  {/each}
                  <label class="sw custom" title="Własny kolor" style:background={editing.color}>
                    <input type="color" bind:value={editing.color} aria-label="Własny kolor profilu" />
                  </label>
                </div>
                <div class="row">
                  <button type="submit" class="primary" disabled={!editing.name.trim()}>Zapisz</button>
                  <button type="button" onclick={() => (editing = null)}>Anuluj</button>
                </div>
              </form>
            {:else if confirmDelete === p.id}
              <div class="confirm" role="alert">
                <span>Usunąć profil „{p.name}”? Zniknie jego historia, zakładki, lista pobranych, rozszerzenia, ciasteczka i dane stron. Pobrane pliki i sejf haseł zostają. Tego nie da się cofnąć.</span>
                <div class="row">
                  <button class="danger" onclick={async () => { await shell.deleteProfile(p.id); confirmDelete = null; }}>Usuń profil i dane</button>
                  <button onclick={() => (confirmDelete = null)}>Anuluj</button>
                </div>
              </div>
            {:else}
              <span class="pl">
                <span class="dot" style:background={p.color}></span>{p.name}{#if p.isDefault}<small>domyślny</small>{/if}
                {#if shell.workspaces.some((w) => w.profileId === p.id)}<small>obszary: {shell.workspaces.filter((w) => w.profileId === p.id).map((w) => w.name).join(", ")}</small>{/if}
              </span>
              <span class="acts">
                <button class="icon-btn" aria-label={`Edytuj profil ${p.name}`} title="Zmień nazwę lub kolor" onclick={() => { confirmDelete = null; editing = { id: p.id, name: p.name, color: p.color }; }}><Icon name="edit" /></button>
                {#if !p.isDefault}<button class="icon-btn" aria-label={`Usuń profil ${p.name}`} title="Usuń profil" onclick={() => { editing = null; confirmDelete = p.id; }}><Icon name="trash" /></button>{/if}
              </span>
            {/if}
          </li>
        {/each}
      </ul>
      <form class="add" onsubmit={add}>
        <input bind:value={newName} placeholder="Nazwa nowego profilu" maxlength="40" aria-label="Nazwa nowego profilu" />
        <button type="submit" disabled={!newName.trim()}>Dodaj profil</button>
      </form>
      <p class="hint">Profil z otwartymi kartami nie może zostać usunięty; usunięcie profilu usuwa jego puste obszary i wszystkie jego dane z dysku.</p>
    </section>

    <SearchSettings />
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-privacy" hidden={!!query.trim() ? false : tab !== "privacy"}>
    <AdblockSettings />

    <section>
      <h3>Hasła</h3>
      <p class="hint">Loginy są w zaszyfrowanym sejfie chronionym hasłem głównym. Tam też import z CSV, kopia zapasowa i automatyczna blokada.</p>
      <button class="imp" onclick={() => shell.switchOverlay("passwords")}>Otwórz menedżer haseł</button>
    </section>

    <section>
      <h3>Import danych</h3>
      <p class="hint">Zakładki i historia z Chrome, Edge, Brave, Opery lub Firefoksa. Pliki tamtej przeglądarki są tylko czytane.</p>
      <button class="imp" onclick={() => shell.switchOverlay("import")}>Importuj z innej przeglądarki</button>
    </section>
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-tools" hidden={!!query.trim() ? false : tab !== "tools"}>
    <PerformanceSettings />
    <KeySettings />
    <section>
      <h3>Rozszerzenia</h3>
      <p class="hint">Z Chrome Web Store, Edge Add-ons, pliku .crx lub folderu. Osobno dla każdego profilu.</p>
      <button class="imp" onclick={() => shell.switchOverlay("extensions")}>Zarządzaj rozszerzeniami</button>
    </section>
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-other" hidden={!!query.trim() ? false : tab !== "other"}>
    <OtherSettings />
    </div>
  </div>
  {/if}
</div>

<style>
  .tabs { display: flex; gap: 2px; margin: 6px 0 2px; border-bottom: 1px solid var(--line); overflow-x: auto; }
  .tabs button { padding: 7px 12px; border-radius: 8px 8px 0 0; color: var(--muted); border-bottom: 2px solid transparent; margin-bottom: -1px; white-space: nowrap; }
  .tabs button:hover { color: var(--text); background: var(--hover); }
  .tabs button.on { color: var(--text); border-bottom-color: var(--accent); font-weight: 600; }
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(560px, calc(100vw - 32px));
    max-height: calc(100vh - 48px); overflow: auto; background: var(--chrome); border: 1px solid var(--line);
    border-radius: var(--radius-panel); box-shadow: var(--shadow); padding: 8px 20px 18px; user-select: text;
  }
  header { display: flex; align-items: center; justify-content: space-between; }
  h2 { font-size: 18px; font-weight: 600; margin: 8px 0; }
  h3 { font-size: 14px; font-weight: 600; margin: 18px 0 8px; }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 0; }
  .profiles { list-style: none; margin: 4px 0; padding: 0; }
  .profiles li { display: flex; align-items: center; justify-content: space-between; min-height: 34px; }
  .profiles .pl { display: flex; align-items: center; gap: 8px; min-width: 0; flex-wrap: wrap; }
  .profiles small { color: var(--muted); }
  .dot { width: 12px; height: 12px; border-radius: 50%; }
  .acts { display: flex; gap: 2px; flex: none; }
  .edit, .confirm { display: flex; flex-direction: column; gap: 8px; width: 100%; padding: 8px 0; }
  .edit input:not([type="color"]) { background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 6px 10px; }
  .swatches { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
  .sw { width: 22px; height: 22px; border-radius: 50%; border: 2px solid transparent; outline-offset: 2px; }
  .sw.on { border-color: var(--text); }
  .custom { position: relative; overflow: hidden; cursor: pointer; border: 2px dashed var(--muted); }
  .custom input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
  .row { display: flex; gap: 6px; }
  .row button { padding: 5px 12px; border-radius: 8px; border: 1px solid var(--line); }
  .row button:disabled { opacity: 0.4; cursor: default; }
  .row .primary { background: var(--accent); color: var(--accent-ink); border-color: transparent; font-weight: 600; }
  .row .danger { background: var(--danger); color: #fff; border-color: transparent; }
  .confirm span { color: var(--text); font-size: 13px; }
  .add { display: flex; gap: 6px; margin-top: 6px; }
  .add input { flex: 1; background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 6px 10px; }
  .add button { padding: 6px 12px; border-radius: 8px; background: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .add button:disabled { opacity: 0.4; cursor: default; }
  .imp { padding: 6px 12px; border-radius: 8px; border: 1px solid var(--line); }
  .imp:hover { background: var(--hover); }
  .tools { display: flex; gap: 6px; margin: 2px 0 4px; }
  .search { flex: 1; background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 6px 10px; }
</style>
