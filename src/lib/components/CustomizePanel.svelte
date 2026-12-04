<script lang="ts">
  // "Dostosuj" drawer (D-026): every look option in one place with an instant preview of the window around it.
  // The page underneath is a snapshot while the drawer is open (D-014); all changes are saved at once.
  import * as api from "../api";
  import type { ThemePreset } from "../bindings/ThemePreset";
  import type { ToolbarSettings } from "../bindings/ToolbarSettings";
  import { shell } from "../shell.svelte";
  import { ACCENTS, PRESETS, derive } from "../themes";
  import Icon from "./Icon.svelte";

  type Patch = Parameters<typeof shell.updateSettings>[0];
  const s = $derived(shell.settings!);
  const a = $derived(s.appearance);
  let error = $state("");
  let greeting = $state(shell.settings?.newTab.greeting ?? "");

  async function save(p: Patch) {
    error = "";
    try {
      await shell.updateSettings(p);
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }

  /** Ready-made looks: one click sets several options; everything stays editable afterwards. */
  const STYLES: { id: string; label: string; hint: string; patch: Patch }[] = [
    {
      id: "default",
      label: "Domyślny",
      hint: "Tak jak po instalacji",
      patch: {
        appearance: { layout: "vertical", corners: "normal", font: "system", textSize: "normal", tabDensity: "comfortable", tabStyle: "filled", closeButton: "hover", sidebarSide: "left" },
        toolbar: { forward: true, reload: true, reader: true, shield: true, logins: true, bookmarkStar: true, extensions: true, tabsLabel: true, workspaces: true, history: true, downloads: true, bookmarks: true, passwords: true, settings: true },
      },
    },
    {
      id: "minimal",
      label: "Minimalny",
      hint: "Mniej przycisków, ostre rogi",
      patch: {
        appearance: { corners: "sharp", tabDensity: "compact", tabStyle: "minimal", closeButton: "hover" },
        toolbar: { forward: false, reader: false, logins: false, tabsLabel: false, history: false, bookmarks: false, passwords: false },
      },
    },
    {
      id: "comfy",
      label: "Wygodny",
      hint: "Większy tekst, zaokrąglenia",
      patch: { appearance: { corners: "round", textSize: "large", tabDensity: "comfortable", tabStyle: "filled", closeButton: "always" } },
    },
    {
      id: "classic",
      label: "Klasyczny",
      hint: "Pasek adresu u góry",
      patch: { appearance: { layout: "topBar", corners: "normal", textSize: "normal", tabStyle: "outline", captionPlacement: "abovePage" } },
    },
  ];

  const cards: ThemePreset[] = ["halpha", "graphite", "forest", "ocean", "paper", "contrast", "custom"];
  const swatch = (p: ThemePreset) => (p === "custom" ? derive(a.customTheme, a.accentColor) : PRESETS[p][shell.theme]);
  const presetLabel = (p: ThemePreset) => (p === "custom" ? a.customTheme.name : PRESETS[p].label);

  const BUTTONS: { key: keyof ToolbarSettings; label: string; where: string }[] = [
    { key: "forward", label: "Dalej", where: "Nawigacja" },
    { key: "reload", label: "Odśwież", where: "Nawigacja" },
    { key: "reader", label: "Tryb czytania", where: "Pasek adresu" },
    { key: "shield", label: "Tarcza reklam", where: "Pasek adresu" },
    { key: "logins", label: "Zapisane loginy", where: "Pasek adresu" },
    { key: "bookmarkStar", label: "Gwiazdka zakładki", where: "Pasek adresu" },
    { key: "extensions", label: "Rozszerzenia", where: "Pasek boczny" },
    { key: "tabsLabel", label: "Napis „Karty”", where: "Pasek boczny" },
    { key: "workspaces", label: "Obszary robocze", where: "Pasek boczny" },
    { key: "history", label: "Historia", where: "Dół paska" },
    { key: "downloads", label: "Pobrane", where: "Dół paska" },
    { key: "bookmarks", label: "Zakładki", where: "Dół paska" },
    { key: "passwords", label: "Hasła", where: "Dół paska" },
    { key: "settings", label: "Ustawienia", where: "Dół paska" },
  ];

  async function importLook() {
    error = "";
    try {
      const next = await api.lookImportFile();
      if (next) {
        shell.settings = next;
        greeting = next.newTab.greeting;
        shell.notice = { kind: "info", text: "Wczytano wygląd z pliku." };
      }
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
  async function exportLook() {
    error = "";
    try {
      if (await api.lookExportFile()) shell.notice = { kind: "info", text: "Zapisano wygląd do pliku." };
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
  let confirmReset = $state(false);
  async function reset() {
    error = "";
    try {
      shell.settings = await api.lookReset();
      greeting = shell.settings.newTab.greeting;
      confirmReset = false;
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }

  let first: HTMLButtonElement | undefined = $state();
  $effect(() => first?.focus());
</script>

{#snippet seg<T extends string>(label: string, value: T, options: [T, string][], set: (v: T) => void)}
  <div class="row">
    <span>{label}</span>
    <div class="seg" role="radiogroup" aria-label={label}>
      {#each options as [v, l] (v)}
        <button role="radio" aria-checked={value === v} class:on={value === v} onclick={() => set(v)}>{l}</button>
      {/each}
    </div>
  </div>
{/snippet}

<div class="drawer" class:left={shell.sidebarRight} role="dialog" aria-label="Dostosuj wygląd">
  <header>
    <h2>Dostosuj</h2>
    <button bind:this={first} class="icon-btn" aria-label="Zamknij" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
  </header>
  <p class="hint">Zmiany widać od razu i zapisują się same. Ukryte przyciski zostają pod Ctrl+K i skrótami.</p>
  {#if error}<p class="err" role="alert">{error}</p>{/if}

  <h3>Gotowe style</h3>
  <div class="styles">
    {#each STYLES as st (st.id)}
      <button class="style" onclick={() => save(st.patch)}><b>{st.label}</b><small>{st.hint}</small></button>
    {/each}
  </div>

  <h3>Kolory</h3>
  <div class="themes" role="radiogroup" aria-label="Motyw">
    {#each cards as p (p)}
      {@const c = swatch(p)}
      <button role="radio" aria-checked={a.preset === p} class="theme" class:on={a.preset === p} title={presetLabel(p)} onclick={() => save({ appearance: { preset: p } })}>
        <span class="sw" style:background={c.chrome}><i style:background={c.surface}></i><i style:background={c.accent}></i></span>
        <small>{presetLabel(p)}</small>
      </button>
    {/each}
  </div>
  {@render seg("Tryb", a.theme, [["dark", "Ciemny"], ["light", "Jasny"], ["system", "Systemowy"]], (v) => save({ appearance: { theme: v } }))}
  <div class="row">
    <span>Akcent</span>
    <div class="accents">
      {#each ACCENTS as c (c)}
        <button class="dot" class:on={a.customAccent && a.accentColor === c} style:background={c} aria-label={`Akcent ${c}`} onclick={() => save({ appearance: { accentColor: c, customAccent: true } })}></button>
      {/each}
      <label class="dot pick" style:background={a.accentColor} title="Dowolny kolor">
        <input type="color" value={a.accentColor} aria-label="Dowolny kolor akcentu"
          oninput={(e) => shell.previewAppearance({ accentColor: e.currentTarget.value, customAccent: true })}
          onchange={(e) => save({ appearance: { accentColor: e.currentTarget.value.toLowerCase(), customAccent: true } })} />
      </label>
    </div>
  </div>
  {@render seg("Tło okna", a.backdrop, [["mica", "Mica"], ["micaAlt", "Mica Alt"], ["acrylic", "Akryl"], ["solid", "Jednolite"]], (v) => save({ appearance: { backdrop: v } }))}
  <p class="more">Własny motyw z pięciu kolorów, pliki .novatheme i motywy z Chrome: Ustawienia → Wygląd.</p>

  <h3>Układ</h3>
  {@render seg("Układ", a.layout, [["vertical", "Pionowy"], ["topBar", "Z górnym paskiem"]], (v) => save({ appearance: { layout: v } }))}
  {@render seg("Pasek boczny", a.sidebarSide, [["left", "Z lewej"], ["right", "Z prawej"]], (v) => save({ appearance: { sidebarSide: v } }))}
  {#if a.sidebarSide === "left"}
    {@render seg("Przyciski okna", a.captionPlacement, [["abovePage", "Nad stroną"], ["sidebar", "W pasku"]], (v) => save({ appearance: { captionPlacement: v } }))}
  {/if}
  {@render seg("Pasek zwinięty", s.sidebar.collapsed ? "yes" : "no", [["no", "Nie"], ["yes", "Tak"]], (v) => save({ sidebar: { collapsed: v === "yes" } }))}
  <label class="row">
    <span>Szerokość paska</span>
    <input type="range" min="180" max="480" step="10" value={s.sidebar.width} onchange={(e) => save({ sidebar: { width: Number(e.currentTarget.value) } })} />
  </label>

  <h3>Wygląd elementów</h3>
  {@render seg("Rogi", a.corners, [["sharp", "Ostre"], ["normal", "Zwykłe"], ["round", "Okrągłe"]], (v) => save({ appearance: { corners: v } }))}
  {@render seg("Czcionka", a.font, [["system", "Segoe"], ["narrow", "Wąska"], ["serif", "Szeryfowa"], ["mono", "Stała"]], (v) => save({ appearance: { font: v } }))}
  {@render seg("Wielkość", a.textSize, [["small", "Mała"], ["normal", "Zwykła"], ["large", "Duża"]], (v) => save({ appearance: { textSize: v } }))}
  {@render seg("Karty", a.tabDensity, [["comfortable", "Wygodne"], ["compact", "Gęste"]], (v) => save({ appearance: { tabDensity: v } }))}
  {@render seg("Aktywna karta", a.tabStyle, [["filled", "Wypełniona"], ["outline", "Obrys"], ["minimal", "Znacznik"]], (v) => save({ appearance: { tabStyle: v } }))}
  {@render seg("Przycisk ×", a.closeButton, [["hover", "Po najechaniu"], ["always", "Zawsze"], ["never", "Nigdy"]], (v) => save({ appearance: { closeButton: v } }))}
  {@render seg("Animacje", !a.animations ? "off" : a.animationSpeed, [["normal", "Zwykłe"], ["fast", "Szybkie"], ["off", "Wyłączone"]], (v) =>
    save({ appearance: v === "off" ? { animations: false } : { animations: true, animationSpeed: v } }))}

  <h3>Przyciski i sekcje</h3>
  <div class="checks">
    {#each BUTTONS as b (b.key)}
      <label class="check">
        <input type="checkbox" checked={s.toolbar[b.key]} onchange={(e) => save({ toolbar: { [b.key]: e.currentTarget.checked } })} />
        <span>{b.label}</span><small>{b.where}</small>
      </label>
    {/each}
  </div>

  <h3>Nowa karta</h3>
  <label class="row">
    <span>Powitanie</span>
    <input class="text" maxlength="60" bind:value={greeting} placeholder="(bez napisu)" onchange={() => save({ newTab: { greeting: greeting.trim() } })} />
  </label>
  {@render seg("Zegar", s.newTab.clock ? "yes" : "no", [["no", "Nie"], ["yes", "Tak"]], (v) => save({ newTab: { clock: v === "yes" } }))}
  {@render seg("Skróty z zakładek", s.newTab.shortcuts ? "yes" : "no", [["no", "Nie"], ["yes", "Tak"]], (v) => save({ newTab: { shortcuts: v === "yes" } }))}
  {@render seg("Tło", s.newTab.background, [["theme", "Motyw"], ["accent", "Akcent"], ["color", "Kolor"]], (v) => save({ newTab: { background: v } }))}
  {#if s.newTab.background === "color"}
    <label class="row"><span>Kolor tła</span><input type="color" value={s.newTab.color} onchange={(e) => save({ newTab: { color: e.currentTarget.value.toLowerCase() } })} /></label>
  {/if}

  <h3>Plik wyglądu</h3>
  <p class="hint">Cały wygląd (kolory, układ, przyciski, nowa karta) w jednym pliku .novalook, np. na drugi komputer.</p>
  <div class="actions">
    <button onclick={exportLook}>Zapisz do pliku</button>
    <button onclick={importLook}>Wczytaj z pliku</button>
    {#if confirmReset}
      <button class="danger" onclick={reset}>Tak, przywróć</button>
      <button onclick={() => (confirmReset = false)}>Anuluj</button>
    {:else}
      <button onclick={() => (confirmReset = true)}>Przywróć domyślny</button>
    {/if}
  </div>
</div>

<style>
  .drawer {
    position: fixed; z-index: 42; top: 8px; bottom: 8px; right: 8px; width: min(380px, calc(100vw - 32px)); overflow: auto;
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    padding: 6px 16px 16px; user-select: text;
  }
  .drawer.left { right: auto; left: 8px; }
  header { display: flex; align-items: center; justify-content: space-between; position: sticky; top: -6px; background: var(--chrome); padding-top: 4px; z-index: 1; }
  h2 { font-size: 17px; font-weight: 600; margin: 6px 0; }
  h3 { font-size: 13px; font-weight: 600; margin: 18px 0 6px; }
  .hint, .more { color: var(--muted); font-size: 12px; margin: 2px 0 6px; }
  .err { color: var(--danger); font-size: 12px; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 10px; min-height: 34px; }
  .row > span { flex: none; font-size: 12.5px; }
  .seg { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 2px; background: var(--field); border-radius: var(--radius-field); padding: 2px; }
  .seg button { padding: 4px 8px; border-radius: calc(var(--radius-field) - 2px); font-size: 12px; color: var(--muted); }
  .seg button:hover { color: var(--text); }
  .seg button.on { background: var(--surface); color: var(--text); box-shadow: 0 1px 2px rgb(0 0 0 / 0.2); }
  .styles { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
  .style { text-align: left; border: 1px solid var(--line); border-radius: var(--radius-field); padding: 8px 10px; display: flex; flex-direction: column; gap: 2px; }
  .style:hover { background: var(--hover); border-color: var(--accent); }
  .style small { color: var(--muted); font-size: 11.5px; }
  .themes { display: grid; grid-template-columns: repeat(4, 1fr); gap: 6px; }
  .theme { display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 4px; border-radius: var(--radius-field); border: 1px solid transparent; }
  .theme.on { border-color: var(--accent); }
  .theme small { font-size: 11px; color: var(--muted); max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sw { width: 100%; height: 30px; border-radius: 6px; display: flex; align-items: flex-end; gap: 3px; padding: 5px; border: 1px solid var(--line); }
  .sw i { height: 8px; flex: 1; border-radius: 3px; }
  .accents { display: flex; gap: 5px; flex-wrap: wrap; justify-content: flex-end; }
  .dot { width: 20px; height: 20px; border-radius: 50%; border: 2px solid transparent; }
  .dot.on { border-color: var(--text); }
  .pick { position: relative; overflow: hidden; cursor: pointer; border: 2px dashed var(--muted); }
  .pick input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
  .checks { display: grid; grid-template-columns: 1fr 1fr; gap: 2px 8px; }
  .check { display: grid; grid-template-columns: auto 1fr; column-gap: 6px; align-items: center; font-size: 12.5px; padding: 3px 0; }
  .check small { grid-column: 2; color: var(--muted); font-size: 11px; }
  .text { width: 180px; background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 5px 8px; }
  input[type="range"] { width: 170px; accent-color: var(--accent); }
  .actions { display: flex; flex-wrap: wrap; gap: 6px; }
  .actions button { padding: 5px 10px; border-radius: var(--radius-field); border: 1px solid var(--line); font-size: 12.5px; }
  .actions button:hover { background: var(--hover); }
  .actions .danger { background: var(--danger); color: #fff; border-color: transparent; }
</style>
