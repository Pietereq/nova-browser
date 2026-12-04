<script lang="ts">
  // Import from another browser (Stage 6, D-019): pick a browser profile, see what it holds, choose what to
  // import and into which NOVA profile, then a report. Nothing is written before "Importuj".
  import * as api from "../api";
  import type { ImportPreview } from "../bindings/ImportPreview";
  import type { ImportReport } from "../bindings/ImportReport";
  import type { SourceProfile } from "../bindings/SourceProfile";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  type Step = "sources" | "reading" | "preview" | "running" | "done";
  let step = $state<Step>("sources");
  let sources = $state<SourceProfile[] | null>(null);
  let source = $state<SourceProfile | null>(null);
  let preview = $state<ImportPreview | null>(null);
  let report = $state<ImportReport | null>(null);
  let error = $state("");
  let withBookmarks = $state(true);
  let withHistory = $state(true);
  let withTabs = $state(true);
  let target = $state(shell.activeProfile?.id ?? shell.profiles[0]?.id ?? "");
  let box: HTMLDivElement | undefined = $state();

  const n = (x: number) => x.toLocaleString("pl-PL");
  /** Polish plural: 1 zakładka, 2–4 zakładki, 5+ zakładek. */
  function plural(x: number, one: string, few: string, many: string) {
    const d = x % 10;
    const t = x % 100;
    return x === 1 ? one : d >= 2 && d <= 4 && (t < 12 || t > 14) ? few : many;
  }
  const folderName = (s: SourceProfile) => `Z ${s.browserName} (${s.profileName})`;

  async function loadSources() {
    error = "";
    sources = null;
    try {
      sources = await api.importSources();
    } catch (e) {
      sources = [];
      error = api.toApiError(e).message;
    }
  }
  $effect(() => {
    void loadSources();
  });
  $effect(() => {
    void step;
    box?.querySelector<HTMLElement>("[data-first]")?.focus();
  });

  async function choose(s: SourceProfile) {
    source = s;
    error = "";
    step = "reading";
    try {
      preview = await api.importPreview(s.id);
      withBookmarks = preview.bookmarks > 0;
      withHistory = preview.pages > 0;
      withTabs = preview.tabs > 0;
      step = "preview";
    } catch (e) {
      error = api.toApiError(e).message;
      step = "preview";
      preview = null;
    }
  }

  async function start() {
    if (!source || !target) return;
    error = "";
    step = "running";
    try {
      report = await api.importRun(source.id, target, withBookmarks, withHistory, withTabs);
      step = "done";
    } catch (e) {
      error = api.toApiError(e).message;
      step = "preview";
    }
  }

  function back() {
    step = "sources";
    preview = null;
    error = "";
  }

  const targetName = $derived(shell.profiles.find((p) => p.id === target)?.name ?? "");
</script>

<div class="panel" role="dialog" aria-modal="true" aria-labelledby="imp-title" bind:this={box}>
  <header>
    <h2 id="imp-title">Import z innej przeglądarki</h2>
    <button class="icon-btn" aria-label="Zamknij import" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
  </header>

  {#if step === "sources"}
    <p class="lead">Wybierz przeglądarkę i jej profil. Najpierw zobaczysz, co zawiera; nic nie zostanie zapisane bez potwierdzenia.</p>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    {#if sources === null}
      <p class="muted" aria-live="polite">Szukam przeglądarek…</p>
    {:else if sources.length === 0}
      <div class="none">
        <p>Nie znaleziono Chrome, Edge, Brave, Opery ani Firefoksa dla tego użytkownika Windows.</p>
        <button class="plain" onclick={loadSources}>Szukaj ponownie</button>
      </div>
    {:else}
      <ul class="sources">
        {#each sources as s, i (s.id)}
          <li>
            <button data-first={i === 0 ? "" : undefined} onclick={() => choose(s)}>
              <span class="badge" data-browser={s.browser}>{s.browserName.slice(0, 1)}</span>
              <span class="text">
                <span class="name">{s.browserName}</span>
                <span class="sub">Profil „{s.profileName}”: {[s.hasBookmarks && "zakładki", s.hasHistory && "historia", s.hasTabs && "otwarte karty"].filter(Boolean).join(", ")}</span>
              </span>
              <Icon name="chevron" />
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    <p class="note">Hasła importuje się osobno, z pliku CSV, po dodaniu menedżera haseł.</p>
  {:else if step === "reading"}
    <p class="muted" aria-live="polite">Czytam dane z {source?.browserName} („{source?.profileName}”)…</p>
  {:else if step === "preview" && source}
    <p class="lead"><strong>{source.browserName}</strong>, profil „{source.profileName}”</p>
    {#if error}
      <div class="err-box" role="alert">
        <Icon name="warning" />
        <p>{error}</p>
      </div>
    {/if}
    {#if preview}
      <fieldset>
        <legend>Co zaimportować</legend>
        <label class="check" class:off={!preview.bookmarks}>
          <input type="checkbox" bind:checked={withBookmarks} disabled={!preview.bookmarks} data-first="" />
          <span>
            <span class="name">Zakładki</span>
            <span class="sub">{n(preview.bookmarks)} {plural(preview.bookmarks, "zakładka", "zakładki", "zakładek")} w {n(preview.folders)} {plural(preview.folders, "folderze", "folderach", "folderach")}. Trafią do folderu „{folderName(source)}”.</span>
          </span>
        </label>
        <label class="check" class:off={!preview.pages}>
          <input type="checkbox" bind:checked={withHistory} disabled={!preview.pages} />
          <span>
            <span class="name">Historia</span>
            <span class="sub">{n(preview.pages)} {plural(preview.pages, "strona", "strony", "stron")}, {n(preview.visits)} {plural(preview.visits, "wizyta", "wizyty", "wizyt")}.</span>
          </span>
        </label>
        <label class="check" class:off={!preview.tabs}>
          <input type="checkbox" bind:checked={withTabs} disabled={!preview.tabs} />
          <span>
            <span class="name">Otwarte karty</span>
            <span class="sub">
              {#if preview.tabs}
                {n(preview.tabs)} {plural(preview.tabs, "karta", "karty", "kart")}{preview.windows > 1 ? ` z ${n(preview.windows)} okien` : ""}. Otworzą się w nowym obszarze roboczym „Z {source.browserName}” i wczytają dopiero po kliknięciu.
              {:else}
                Brak otwartych stron internetowych do przeniesienia.
              {/if}
            </span>
          </span>
        </label>
      </fieldset>
      <label class="row">
        <span>Do profilu NOVA</span>
        <select bind:value={target}>
          {#each shell.profiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        </select>
      </label>
      {#each preview.warnings as w}<p class="warn"><Icon name="warning" />{w}</p>{/each}
      <p class="note">Strony, które już masz w zakładkach, zostaną pominięte, a wizyty już zapisane nie zostaną zdublowane, więc import możesz powtórzyć. Pliki {source.browserName} są tylko kopiowane i czytane, nigdy zmieniane. Jeśli {source.browserName} jest teraz otwarty, ostatnie minuty historii mogą nie zostać skopiowane.</p>
    {/if}
    <div class="actions">
      <button class="plain" onclick={back}>Wstecz</button>
      {#if preview}
        <button class="primary" disabled={!(withBookmarks || withHistory || withTabs) || !target} onclick={start}>Importuj</button>
      {:else}
        <button class="primary" onclick={() => source && choose(source)}>Spróbuj ponownie</button>
      {/if}
    </div>
  {:else if step === "running"}
    <p class="muted" aria-live="polite">Importuję do profilu „{targetName}”…</p>
  {:else if step === "done" && report}
    <p class="lead" role="status">Import zakończony. Profil „{targetName}”.</p>
    <ul class="report">
      {#if report.bookmarks}
        {@const b = report.bookmarks}
        <li>
          <span class="name">Zakładki: {n(b.added)} {plural(b.added, "nowa", "nowe", "nowych")}</span>
          <span class="sub">
            W folderze „{report.folder}”.
            {#if b.duplicates}{n(b.duplicates)} już {plural(b.duplicates, "była", "były", "było")} w zakładkach i {plural(b.duplicates, "została", "zostały", "zostało")} na swoim miejscu.{/if}
            {#if b.skipped}{n(b.skipped)} {plural(b.skipped, "pominięta", "pominięte", "pominiętych")}: to nie są strony internetowe (np. javascript:, chrome://).{/if}
          </span>
        </li>
      {/if}
      {#if report.history}
        {@const h = report.history}
        <li>
          <span class="name">Historia: {n(h.pagesAdded)} {plural(h.pagesAdded, "nowa strona", "nowe strony", "nowych stron")}, {n(h.visitsAdded)} {plural(h.visitsAdded, "wizyta", "wizyty", "wizyt")}</span>
          <span class="sub">
            {#if h.visitsKnown}{n(h.visitsKnown)} {plural(h.visitsKnown, "wizyta była", "wizyty były", "wizyt było")} już zapisanych.{/if}
            {#if h.skipped}{n(h.skipped)} {plural(h.skipped, "adres pominięty", "adresy pominięte", "adresów pominiętych")} (nie strony internetowe).{/if}
          </span>
        </li>
      {/if}
      {#if report.tabs}
        {@const t = report.tabs}
        <li>
          <span class="name">Otwarte karty: {n(t.opened)} {plural(t.opened, "karta", "karty", "kart")}</span>
          <span class="sub">
            {#if t.workspace}W nowym obszarze „{t.workspaceName}”; każda wczyta się po kliknięciu.{/if}
            {#if t.skipped}{n(t.skipped)} {plural(t.skipped, "pominięta", "pominięte", "pominiętych")}: to nie są strony internetowe (np. strona nowej karty, ustawienia).{/if}
          </span>
        </li>
      {/if}
    </ul>
    {#each report.warnings as w}<p class="warn"><Icon name="warning" />{w}</p>{/each}
    <div class="actions">
      <button class="plain" onclick={back}>Importuj z innej</button>
      {#if report.tabs?.workspace}
        {@const ws = report.tabs.workspace}
        <button class="plain" onclick={async () => { await shell.closeOverlay(); await shell.switchWorkspace(ws); }}>Przejdź do obszaru</button>
      {/if}
      {#if report.bookmarks && target === shell.activeProfile?.id}
        <button class="plain" onclick={() => shell.switchOverlay("bookmarks")}>Pokaż zakładki</button>
      {/if}
      <button class="primary" data-first="" onclick={() => shell.closeOverlay()}>Gotowe</button>
    </div>
  {/if}
</div>

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(560px, calc(100vw - 32px));
    max-height: calc(100vh - 48px); overflow: auto; display: flex; flex-direction: column; gap: 10px;
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    padding: 8px 20px 18px; user-select: text;
  }
  header { display: flex; align-items: center; justify-content: space-between; }
  h2 { font-size: 18px; font-weight: 600; margin: 8px 0; }
  p { margin: 0; }
  .lead { line-height: 1.5; }
  .muted { color: var(--muted); padding: 24px 0; text-align: center; }
  .note { color: var(--muted); font-size: 12px; line-height: 1.5; }
  .err { color: var(--danger); }
  .err-box { display: flex; gap: 10px; align-items: flex-start; padding: 10px 12px; border-radius: 8px; background: color-mix(in srgb, var(--danger) 12%, transparent); }
  .err-box :global(svg) { flex: none; margin-top: 2px; color: var(--danger); }
  .warn { display: flex; gap: 8px; align-items: flex-start; color: var(--muted); font-size: 13px; }
  .warn :global(svg) { flex: none; margin-top: 2px; }
  .none { display: grid; gap: 10px; justify-items: start; color: var(--muted); }
  .sources, .report { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; }
  .sources button { display: flex; align-items: center; gap: 12px; width: 100%; padding: 10px; border-radius: 10px; text-align: left; border: 1px solid var(--line); }
  .sources button:hover, .sources button:focus-visible { background: var(--hover); border-color: var(--accent); outline: none; }
  .badge {
    width: 32px; height: 32px; border-radius: 8px; flex: none; display: grid; place-items: center; font-weight: 700; color: #fff;
    background: var(--accent);
  }
  .badge[data-browser="chrome"] { background: #1a73e8; }
  .badge[data-browser="edge"] { background: #0c8484; }
  .badge[data-browser="brave"] { background: #fb542b; }
  .badge[data-browser="opera"], .badge[data-browser="operaGx"] { background: #c4122f; }
  .badge[data-browser="firefox"] { background: #e66000; }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name { font-weight: 600; }
  .sub { color: var(--muted); font-size: 12px; line-height: 1.5; }
  fieldset { border: 1px solid var(--line); border-radius: 10px; padding: 6px 12px 10px; margin: 0; display: grid; gap: 8px; }
  legend { color: var(--muted); font-size: 12px; padding: 0 4px; }
  .check { display: flex; gap: 10px; align-items: flex-start; }
  .check > span { display: flex; flex-direction: column; }
  .check.off { opacity: 0.5; }
  .check input { margin-top: 3px; accent-color: var(--accent); }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  select { background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 6px 10px; color: var(--text); }
  .report li { display: flex; flex-direction: column; padding: 8px 10px; border-radius: 8px; background: var(--field); }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .primary { padding: 7px 16px; border-radius: 8px; background: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .primary:disabled { opacity: 0.4; cursor: default; }
  .plain { padding: 7px 14px; border-radius: 8px; border: 1px solid var(--line); }
  .plain:hover { background: var(--hover); }
</style>
