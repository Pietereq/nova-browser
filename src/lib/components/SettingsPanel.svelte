<script lang="ts">
  import { shell } from "../shell.svelte";
  import type { CaptionPlacement } from "../bindings/CaptionPlacement";
  import type { Layout } from "../bindings/Layout";
  import type { Theme } from "../bindings/Theme";
  import AdblockSettings from "./AdblockSettings.svelte";
  import Icon from "./Icon.svelte";

  let newName = $state("");
  let first: HTMLButtonElement | undefined = $state();
  $effect(() => {
    if (shell.settingsFocus === "adblock") {
      shell.settingsFocus = null;
      requestAnimationFrame(() => document.getElementById("settings-adblock")?.scrollIntoView({ block: "start" }));
    } else first?.focus();
  });

  const themes: [Theme, string][] = [["dark", "Ciemny"], ["light", "Jasny"], ["system", "Systemowy"]];
  const layouts: [Layout, string][] = [["vertical", "Pionowy"], ["topBar", "Sidebar + górny pasek"]];
  const backdrops = [["mica", "Mica"], ["solid", "Jednolite"]] as const;
  const caps: [CaptionPlacement, string][] = [["abovePage", "Nad stroną"], ["sidebar", "W sidebarze"]];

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
    <section>
      <h3>Wygląd</h3>
      <div class="row"><span>Motyw</span>
        <div class="seg" role="radiogroup" aria-label="Motyw">
          {#each themes as [v, l] (v)}
            <button role="radio" aria-checked={shell.settings.appearance.theme === v} onclick={() => shell.updateSettings({ appearance: { theme: v } })}>{l}</button>
          {/each}
        </div>
      </div>
      <div class="row"><span>Tło okna</span>
        <div class="seg" role="radiogroup" aria-label="Tło okna">
          {#each backdrops as [v, l] (v)}
            <button role="radio" aria-checked={shell.backdrop === v} onclick={() => shell.updateSettings({ appearance: { backdrop: v } })}>{l}</button>
          {/each}
        </div>
      </div>
      <p class="hint">Mica przepuszcza przez pasek boczny delikatny odcień tapety pulpitu (Windows 11). Strony zawsze mają własne tło.</p>
      <div class="row"><span>Układ</span>
        <div class="seg" role="radiogroup" aria-label="Układ">
          {#each layouts as [v, l] (v)}
            <button role="radio" aria-checked={shell.layout === v} onclick={() => shell.updateSettings({ appearance: { layout: v } })}>{l}</button>
          {/each}
        </div>
      </div>
      <div class="row" class:off={shell.layout !== "vertical"}><span>Przyciski okna</span>
        <div class="seg" role="radiogroup" aria-label="Przyciski okna">
          {#each caps as [v, l] (v)}
            <button role="radio" disabled={shell.layout !== "vertical"} aria-checked={shell.captionPlacement === v} onclick={() => shell.updateSettings({ appearance: { captionPlacement: v } })}>{l}</button>
          {/each}
        </div>
      </div>
      {#if shell.layout !== "vertical"}<p class="hint">W układzie z górnym paskiem przyciski okna są zawsze w górnym pasku.</p>{/if}
      <label class="row"><span>Animacje</span>
        <input type="checkbox" checked={shell.settings.appearance.animations} onchange={(e) => shell.updateSettings({ appearance: { animations: e.currentTarget.checked } })} />
      </label>
    </section>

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
  .row { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 36px; }
  .row.off > span { color: var(--muted); }
  .seg { display: flex; background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 2px; }
  .seg button { padding: 4px 10px; border-radius: 6px; color: var(--muted); }
  .seg button[aria-checked="true"] { background: var(--surface); color: var(--text); box-shadow: inset 0 -2px 0 var(--accent); }
  .seg button:disabled { cursor: default; }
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
  input[type="checkbox"] { accent-color: var(--accent); }
</style>
