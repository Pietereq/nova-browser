<script lang="ts">
  import { shell } from "../shell.svelte";
  import AdblockSettings from "./AdblockSettings.svelte";
  import AppearanceSettings from "./AppearanceSettings.svelte";
  import Icon from "./Icon.svelte";

  let newName = $state("");
  let first: HTMLButtonElement | undefined = $state();
  $effect(() => {
    if (shell.settingsFocus === "adblock") {
      shell.settingsFocus = null;
      requestAnimationFrame(() => document.getElementById("settings-adblock")?.scrollIntoView({ block: "start" }));
    } else first?.focus();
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

  {#if shell.settings}
    <AppearanceSettings />

    <section>
      <h3>Profile</h3>
      <p class="hint">Każdy obszar roboczy używa jednego profilu (logowania, ciasteczka, historia, zakładki). Profil wybierasz przy tworzeniu obszaru.</p>
      <ul class="profiles">
        {#each shell.profiles as p (p.id)}
          <li>
            <span class="pl">
              <span class="dot" style:background={p.color}></span>{p.name}{#if p.isDefault}<small>domyślny</small>{/if}
              {#if shell.workspaces.some((w) => w.profileId === p.id)}<small>obszary: {shell.workspaces.filter((w) => w.profileId === p.id).map((w) => w.name).join(", ")}</small>{/if}
            </span>
            {#if !p.isDefault}<button class="icon-btn" aria-label={`Usuń profil ${p.name}`} onclick={() => shell.deleteProfile(p.id)}><Icon name="close" /></button>{/if}
          </li>
        {/each}
      </ul>
      <form class="add" onsubmit={add}>
        <input bind:value={newName} placeholder="Nazwa nowego profilu" maxlength="40" aria-label="Nazwa nowego profilu" />
        <button type="submit" disabled={!newName.trim()}>Dodaj profil</button>
      </form>
      <p class="hint">Profil z otwartymi kartami nie może zostać usunięty; usunięcie profilu usuwa też jego puste obszary. Usunięcie profilu nie usuwa jeszcze jego danych z dysku (historia, ciasteczka); to pojawi się w kolejnym etapie.</p>
    </section>

    <AdblockSettings />

    <section>
      <h3>Rozszerzenia</h3>
      <p class="hint">Z Chrome Web Store, Edge Add-ons, pliku .crx lub folderu. Osobno dla każdego profilu.</p>
      <button class="imp" onclick={() => shell.switchOverlay("extensions")}>Zarządzaj rozszerzeniami</button>
    </section>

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

    <section>
      <h3>O aplikacji</h3>
      <p class="about">NOVA {shell.info?.version} · WebView2 {shell.info?.webview2Version}<br />Dane: {shell.info?.dataDir}</p>
    </section>
  {/if}
</div>

<style>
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
  .add { display: flex; gap: 6px; margin-top: 6px; }
  .add input { flex: 1; background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 6px 10px; }
  .add button { padding: 6px 12px; border-radius: 8px; background: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .add button:disabled { opacity: 0.4; cursor: default; }
  .imp { padding: 6px 12px; border-radius: 8px; border: 1px solid var(--line); }
  .imp:hover { background: var(--hover); }
  .about { color: var(--muted); font-size: 12px; line-height: 1.6; word-break: break-all; }
</style>
