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
  let query = $state("");
  // The settings page (D-031, laid out like Zen's): sections on the left, one at a time in the middle.
  // A search looks through all of them.
  const TABS = [
    { id: "general", label: "Ogólne", icon: "user" },
    { id: "appearance", label: "Wygląd", icon: "brush" },
    { id: "search", label: "Wyszukiwanie", icon: "search" },
    { id: "privacy", label: "Prywatność i bezpieczeństwo", icon: "shield" },
    { id: "passwords", label: "Hasła", icon: "key" },
    { id: "tools", label: "Wydajność", icon: "gauge" },
    { id: "keys", label: "Skróty klawiszowe", icon: "keyboard" },
    { id: "extensions", label: "Rozszerzenia", icon: "puzzle" },
    { id: "import", label: "Import danych", icon: "import" },
    { id: "other", label: "O programie NOVA", icon: "info" },
  ] as const;
  type Tab = (typeof TABS)[number]["id"];
  // Groups in the menu, split by lines.
  const GROUPS: Tab[][] = [["general", "appearance", "search", "privacy", "passwords"], ["tools", "keys", "extensions", "import"], ["other"]];
  const byId = Object.fromEntries(TABS.map((t) => [t.id, t])) as Record<Tab, (typeof TABS)[number]>;
  let tab = $state<Tab>("general");
  const showAll = $derived(!!query.trim());
  const shown = (id: Tab) => showAll || tab === id;

  // The page covers the content area; leaving it (another tab, a page loading) closes it.
  const r = $derived(shell.contentRect);
  const startTab = shell.activeId;
  const startUrl = shell.page?.url;
  $effect(() => {
    if (shell.activeId !== startTab || shell.page?.url !== startUrl) void shell.closeOverlay();
  });

  let first: HTMLButtonElement | undefined = $state();
  $effect(() => {
    const f = shell.settingsFocus;
    if (f) {
      shell.settingsFocus = null;
      tab = f === "adblock" ? "privacy" : "other";
      query = "";
      requestAnimationFrame(() => document.getElementById(`settings-${f}`)?.scrollIntoView({ block: "start" }));
    } else first?.focus();
  });


  // Search (D-026): sections without the phrase are hidden.
  let body: HTMLDivElement | undefined = $state();
  let main: HTMLDivElement | undefined = $state();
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

<div
  class="page"
  role="dialog"
  aria-labelledby="settings-title"
  data-nova="settings-page"
  style:left="{r.x}px"
  style:top="{r.y}px"
  style:width="{r.width}px"
  style:height="{r.height}px"
>
  <nav class="nav" aria-label="Działy ustawień">
    <h2 id="settings-title"><span class="logo" aria-hidden="true"></span>Ustawienia</h2>
    <div role="tablist" aria-orientation="vertical">
      {#each GROUPS as g, gi (gi)}
        {#if gi}<hr />{/if}
        {#each g as id (id)}
          {@const t = byId[id]}
          <button role="tab" id={`settings-tab-${t.id}`} aria-selected={!showAll && tab === t.id} class:on={!showAll && tab === t.id} onclick={() => { query = ""; tab = t.id; main?.scrollTo({ top: 0 }); }}>
            <Icon name={t.icon} /><span>{t.label}</span>
          </button>
        {/each}
      {/each}
    </div>
  </nav>

  <div class="main" bind:this={main}>
    <div class="column">
      <div class="tools">
        <label class="search"><Icon name="search" /><input type="search" bind:value={query} placeholder="Szukaj w ustawieniach" aria-label="Szukaj w ustawieniach" /></label>
        <button bind:this={first} class="icon-btn" aria-label="Zamknij ustawienia" title="Zamknij ustawienia (Esc)" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
      </div>
      <h1>{showAll ? `Wyniki dla „${query.trim()}”` : byId[tab].label}</h1>
      {#if nothing}<p class="hint">Nic nie pasuje do „{query}”.</p>{/if}

  {#if shell.settings}
  <div class="body" bind:this={body}>
    <div role="tabpanel" aria-labelledby="settings-tab-appearance" hidden={!shown("appearance")}>
    <AppearanceSettings />
    <section>
      <h3>Dostosuj wygląd</h3>
      <p class="hint">Styl przeglądarki jednym kliknięciem, układ, kolory, przyciski, strona nowej karty, zapisane zestawy i własny CSS.</p>
      <button class="imp" onclick={() => shell.switchOverlay("customize")}>Otwórz centrum wyglądu</button>
    </section>
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-general" hidden={!shown("general")}>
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
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-search" hidden={!shown("search")}>
    <SearchSettings />
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-privacy" hidden={!shown("privacy")}>
    <AdblockSettings />
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-passwords" hidden={!shown("passwords")}>
    <section>
      <h3>Hasła</h3>
      <p class="hint">Loginy są w zaszyfrowanym sejfie chronionym hasłem głównym. Tam też import z CSV, kopia zapasowa i automatyczna blokada.</p>
      <button class="imp" onclick={() => shell.switchOverlay("passwords")}>Otwórz menedżer haseł</button>
    </section>
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-import" hidden={!shown("import")}>
    <section>
      <h3>Import danych</h3>
      <p class="hint">Zakładki i historia z Chrome, Edge, Brave, Opery lub Firefoksa. Pliki tamtej przeglądarki są tylko czytane.</p>
      <button class="imp" onclick={() => shell.switchOverlay("import")}>Importuj z innej przeglądarki</button>
    </section>
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-tools" hidden={!shown("tools")}>
    <PerformanceSettings />
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-keys" hidden={!shown("keys")}>
    <KeySettings />
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-extensions" hidden={!shown("extensions")}>
    <section>
      <h3>Rozszerzenia</h3>
      <p class="hint">Z Chrome Web Store, Edge Add-ons, pliku .crx lub folderu. Osobno dla każdego profilu.</p>
      <button class="imp" onclick={() => shell.switchOverlay("extensions")}>Zarządzaj rozszerzeniami</button>
    </section>
    </div>

    <div role="tabpanel" aria-labelledby="settings-tab-other" hidden={!shown("other")}>
    <OtherSettings />
    </div>
  </div>
  {/if}
    </div>
  </div>
</div>

<style>
  .page {
    position: fixed; z-index: 42; display: grid; grid-template-columns: minmax(220px, 280px) minmax(0, 1fr);
    background: var(--chrome-2); border-radius: var(--page-radius); overflow: hidden; user-select: text;
    animation: page-in calc(var(--dur) * 1.2) var(--ease);
  }
  @keyframes page-in { from { opacity: 0; } }
  .nav { padding: 44px 16px 16px 32px; overflow: auto; }
  .nav h2 { display: flex; align-items: center; gap: 10px; font-size: 21px; font-weight: 600; margin: 0 0 14px 10px; }
  .logo { width: 14px; height: 14px; border-radius: 50%; border: 3px solid var(--accent); box-sizing: border-box; flex: none; }
  .nav [role="tablist"] { display: flex; flex-direction: column; gap: 2px; }
  .nav button {
    display: flex; align-items: center; gap: 12px; padding: 8px 12px; border-radius: 6px; text-align: left; position: relative;
    color: var(--text); font-size: 14px;
  }
  .nav button :global(svg) { color: var(--muted); }
  .nav button:hover { background: var(--hover); }
  .nav button.on { background: color-mix(in srgb, var(--accent) 12%, var(--hover)); color: var(--accent); font-weight: 600; }
  .nav button.on :global(svg) { color: var(--accent); }
  .nav button.on::before { content: ""; position: absolute; left: 0; top: 6px; bottom: 6px; width: 3px; border-radius: 2px; background: var(--accent); }
  .nav hr { border: 0; border-top: 1px solid var(--line); margin: 10px 0; }
  .main { overflow: auto; padding: 44px 32px 40px; }
  .column { max-width: 680px; margin: 0 auto; }
  .tools { display: flex; gap: 8px; align-items: center; }
  .search {
    flex: 1; display: flex; align-items: center; gap: 8px; padding: 0 10px; height: 34px;
    background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); color: var(--muted);
  }
  .search:focus-within { border-color: var(--accent); }
  .search input { flex: 1; min-width: 0; background: none; border: 0; outline: none; color: var(--text); }
  h1 { font-size: 22px; font-weight: 600; margin: 22px 0 14px; }
  /* Each section is a card, as on Zen's settings page. */
  .body :global(section) {
    background: var(--chrome); border: 1px solid var(--line); border-radius: 12px; padding: 2px 20px 18px; margin: 0 0 16px;
  }
  .body :global(section[hidden]) { display: none; }
  h3 { font-size: 15px; font-weight: 600; margin: 16px 0 8px; }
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
  @media (max-width: 760px) {
    .page { grid-template-columns: 1fr; grid-template-rows: auto minmax(0, 1fr); }
    .nav { padding: 12px 12px 0; }
    .nav [role="tablist"] { flex-direction: row; flex-wrap: wrap; }
    .nav hr, .nav h2 { display: none; }
    .main { padding: 16px; }
  }
</style>
