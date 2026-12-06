<script lang="ts">
  // "Dostosuj" (D-026, customize center D-027): every look option in one drawer with an instant preview of the
  // window around it, sections, search, undo/redo, per-section reset, saved setups and user CSS. The page underneath
  // is a snapshot while the drawer is open (D-014); every change is saved at once.
  import { onMount } from "svelte";
  import * as api from "../api";
  import type { Setup } from "../bindings/Setup";
  import type { SidebarBlock } from "../bindings/SidebarBlock";
  import type { ThemePreset } from "../bindings/ThemePreset";
  import type { ToolbarSettings } from "../bindings/ToolbarSettings";
  import { BLOCK_LABELS, BROWSER_STYLES, CSS_HOOKS, cssProblem, currentStyle, moveBlock, resetPatch, WIDGET_LABELS, widgetRows, type ResetGroup } from "../look";
  import { shell } from "../shell.svelte";
  import { ACCENTS, PRESETS, derive } from "../themes";
  import Icon from "./Icon.svelte";

  type Patch = api.SettingsPatch;
  const s = $derived(shell.settings!);
  const a = $derived(s.appearance);
  let error = $state("");
  let greeting = $state(shell.settings?.newTab.greeting ?? "");
  let family = $state(shell.settings?.appearance.fontFamily ?? "");
  let css = $state(shell.settings?.advanced.customCss ?? "");
  const cssError = $derived(cssProblem(css));

  type Section = "colors" | "layout" | "elements" | "buttons" | "newTab" | "setups" | "advanced";
  const SECTIONS: [Section, string][] = [
    ["colors", "Kolory"],
    ["layout", "Układ"],
    ["elements", "Elementy"],
    ["buttons", "Przyciski"],
    ["newTab", "Nowa karta"],
    ["setups", "Zestawy"],
    ["advanced", "CSS"],
  ];
  let section = $state<Section>((shell.customizeSection as Section | null) ?? "colors");
  shell.customizeSection = null;
  let query = $state("");
  const q = $derived(query.trim().toLowerCase());
  /** While searching every section is shown and only matching rows stay. */
  const m = (label: string) => !q || label.toLowerCase().includes(q);
  const showSection = (id: Section) => (q ? true : section === id);

  async function save(p: Patch) {
    error = "";
    try {
      await shell.updateLook(p);
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
  async function whole(run: () => Promise<api.LookDoc | null | import("../bindings/Settings").Settings>, done?: string) {
    error = "";
    try {
      const ok = await shell.replaceLook(run as () => Promise<import("../bindings/Settings").Settings | null>);
      if (ok) {
        greeting = shell.settings!.newTab.greeting;
        family = shell.settings!.appearance.fontFamily;
        css = shell.settings!.advanced.customCss;
        if (done) shell.notice = { kind: "info", text: done };
      }
      return ok;
    } catch (e) {
      error = api.toApiError(e).message;
      return false;
    }
  }

  let defaults = $state<api.LookDoc | null>(null);
  onMount(() => {
    void api.lookDefaults().then((d) => (defaults = d), () => {});
    void loadSetups();
  });
  async function resetGroup(g: ResetGroup) {
    if (!defaults) return;
    await save(resetPatch(g, defaults));
    if (g === "newTab") greeting = shell.settings!.newTab.greeting;
    if (g === "elements") family = shell.settings!.appearance.fontFamily;
    if (g === "advanced") css = shell.settings!.advanced.customCss;
  }

  /** Ready-made looks: one click sets several options; everything stays editable afterwards. */
  const STYLES: { id: string; label: string; hint: string; patch: Patch }[] = [
    {
      id: "default",
      label: "Domyślny",
      hint: "Tak jak po instalacji",
      patch: {
        appearance: { layout: "topBar", corners: "normal", font: "system", fontFamily: "", bold: false, textSize: "normal", tabDensity: "comfortable", tabStyle: "filled", closeButton: "hover", sidebarSide: "left", shadows: true },
        toolbar: { forward: true, reload: true, reader: true, shield: true, logins: true, bookmarkStar: true, extensions: true, tabsLabel: true, workspaces: true, history: true, downloads: true, bookmarks: true, passwords: true, settings: true, bookmarksBar: true },
        sidebar: { autoHide: true, collapsed: false },
        arrangement: { sidebarOrder: ["navigation", "address", "tabs", "workspaces", "footer"], barPosition: "top", focusMode: false },
      },
    },
    {
      id: "minimal",
      label: "Minimalny",
      hint: "Mniej przycisków, ostre rogi",
      patch: {
        appearance: { corners: "sharp", tabDensity: "compact", tabStyle: "minimal", closeButton: "hover", shadows: false },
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
      patch: { appearance: { layout: "topBar", corners: "normal", textSize: "normal", tabStyle: "outline", captionPlacement: "abovePage" }, arrangement: { barPosition: "top" } },
    },
    {
      id: "dev",
      label: "Programista",
      hint: "Stała czcionka, gęste karty",
      patch: { appearance: { font: "mono", fontFamily: "", tabDensity: "compact", tabStyle: "outline", corners: "sharp", theme: "dark", preset: "graphite" } },
    },
    {
      id: "bottom",
      label: "Adres na dole",
      hint: "Karty u góry paska",
      patch: { appearance: { layout: "vertical" }, arrangement: { sidebarOrder: ["navigation", "tabs", "workspaces", "address", "footer"] } },
    },
  ];

  const styleNow = $derived(currentStyle(s));
  const sidebarMode = $derived(s.sidebar.autoHide ? "hidden" : s.sidebar.collapsed ? "rail" : "shown");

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
    { key: "bookmarksBar", label: "Pasek zakładek", where: "Górny pasek" },
    { key: "extensions", label: "Rozszerzenia", where: "Górny pasek / pasek boczny" },
    { key: "tabsLabel", label: "Napis „Karty”", where: "Pasek boczny" },
    { key: "workspaces", label: "Obszary robocze", where: "Pasek boczny" },
    { key: "history", label: "Historia", where: "Dół paska" },
    { key: "downloads", label: "Pobrane", where: "Dół paska" },
    { key: "bookmarks", label: "Zakładki", where: "Dół paska" },
    { key: "passwords", label: "Hasła", where: "Dół paska" },
    { key: "settings", label: "Ustawienia", where: "Dół paska" },
  ];

  // ---- layout: sidebar order ----
  const order = $derived(s.arrangement.sidebarOrder);
  const widgets = $derived(s.newTab.widgets);
  let dragFrom = $state<number | null>(null);
  const moveTo = (from: number, to: number) => save({ arrangement: { sidebarOrder: moveBlock(order, from, to) } });

  // ---- background image ----
  /** D-036: the result is always said in the notice; errors at the top of the drawer were out of view. */
  async function pickImage() {
    const ok = await whole(() => api.lookBackgroundPick());
    if (!ok) {
      if (error) shell.notice = { kind: "error", text: error };
      return;
    }
    shell.backgroundUrl = null;
    await shell.loadBackground();
    shell.notice = shell.backgroundUrl
      ? { kind: "info", text: "Ustawiono obraz tła. Rozmycie i przyciemnienie zmienisz w Dostosuj → Kolory." }
      : { kind: "error", text: "Nie udało się wczytać obrazu tła." };
  }
  /** The new tab page's image: pick one when there is none yet, keeping the window fill as it is. */
  async function pickNtpImage() {
    const fill = shell.settings!.appearance.chromeFill;
    if (await whole(() => api.lookBackgroundPick())) {
      await save({ newTab: { background: "image" }, appearance: { chromeFill: fill } });
      shell.backgroundUrl = null;
      await shell.loadBackground();
      shell.notice = shell.backgroundUrl ? { kind: "info", text: "Ustawiono obraz na nowej karcie." } : { kind: "error", text: "Nie udało się wczytać obrazu." };
    } else if (error) shell.notice = { kind: "error", text: error };
  }
  async function clearImage() {
    error = "";
    try {
      shell.settings = await api.lookBackgroundClear();
      shell.backgroundUrl = null;
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }

  // ---- setups ----
  let setups = $state<Setup[]>([]);
  let setupName = $state("");
  let renaming = $state<string | null>(null);
  let renameText = $state("");
  let confirmDelete = $state<string | null>(null);
  async function loadSetups() {
    try {
      setups = await api.setupsList();
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
  async function setupAction(run: () => Promise<unknown>) {
    error = "";
    try {
      await run();
      await loadSetups();
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
  const saveSetup = () =>
    setupAction(async () => {
      const st = await api.setupSave(setupName);
      setupName = "";
      shell.notice = { kind: "info", text: `Zapisano zestaw „${st.name}”.` };
    });
  const applySetup = (st: Setup) => whole(() => api.setupApply(st.id), `Zastosowano zestaw „${st.name}”.`);
  const fmtDate = (t: number) => new Date(t * 1000).toLocaleDateString("pl-PL", { day: "numeric", month: "short" });

  let confirmReset = $state(false);
  async function resetAll() {
    if (await whole(() => api.lookReset())) {
      confirmReset = false;
      shell.backgroundUrl = null;
    }
  }

  // ---- keyboard: Ctrl+Z / Ctrl+Y outside text fields ----
  function keys(e: KeyboardEvent) {
    const t = e.target as HTMLElement;
    if (t.closest("input, textarea, select") || !e.ctrlKey || e.altKey) return;
    if (e.code === "KeyZ" && !e.shiftKey) {
      e.preventDefault();
      e.stopPropagation();
      void shell.undoLook();
    } else if (e.code === "KeyY" || (e.code === "KeyZ" && e.shiftKey)) {
      e.preventDefault();
      e.stopPropagation();
      void shell.redoLook();
    }
  }

  let first: HTMLButtonElement | undefined = $state();
  $effect(() => first?.focus());
</script>

{#snippet seg<T extends string>(label: string, value: T, options: [T, string][], set: (v: T) => void)}
  {#if m(label)}
    <div class="row">
      <span>{label}</span>
      <div class="seg" role="radiogroup" aria-label={label}>
        {#each options as [v, l] (v)}
          <button role="radio" aria-checked={value === v} class:on={value === v} onclick={() => set(v)}>{l}</button>
        {/each}
      </div>
    </div>
  {/if}
{/snippet}

{#snippet head(id: ResetGroup, title: string)}
  <div class="shead">
    <h3>{title}</h3>
    {#if !q}<button class="link" disabled={!defaults} onclick={() => resetGroup(id)}>Przywróć sekcję</button>{/if}
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="drawer" class:left={shell.sidebarRight} role="dialog" aria-label="Dostosuj wygląd" data-nova="drawer" tabindex="-1" onkeydown={keys}>
  <header>
    <h2>Dostosuj</h2>
    <div class="tools">
      <button class="icon-btn" aria-label="Cofnij (Ctrl+Z)" title="Cofnij (Ctrl+Z)" disabled={!shell.lookSteps.undo} onclick={() => shell.undoLook()}><Icon name="undo" /></button>
      <button class="icon-btn" aria-label="Ponów (Ctrl+Y)" title="Ponów (Ctrl+Y)" disabled={!shell.lookSteps.redo} onclick={() => shell.redoLook()}><Icon name="redo" /></button>
      <button bind:this={first} class="icon-btn" aria-label="Zamknij" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
    </div>
  </header>
  <input class="search" type="search" placeholder="Szukaj opcji, np. rogi, czcionka, tło" aria-label="Szukaj opcji wyglądu" bind:value={query} />
  {#if !q}
    <nav class="tabs" aria-label="Sekcje">
      {#each SECTIONS as [id, label] (id)}
        <button class:on={section === id} aria-current={section === id ? "true" : undefined} onclick={() => (section = id)}>{label}</button>
      {/each}
    </nav>
  {/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}

  {#if showSection("colors")}
    {#if !q}
      <h3>Styl przeglądarki</h3>
      <div class="looks" role="radiogroup" aria-label="Styl przeglądarki">
        {#each BROWSER_STYLES as b (b.id)}
          {@const pa = b.patch.appearance}
          <button role="radio" aria-checked={styleNow === b.id} class="look" class:on={styleNow === b.id} title={b.hint} data-style={b.id} onclick={() => save(b.patch)}>
            <!-- A tiny window drawn from the style's own settings. -->
            <span class="mini" class:top={pa.layout === "topBar"} class:tabs={pa.layout === "tabs"} class:hidden={b.patch.sidebar.autoHide} class:round={pa.corners === "round"} style:--g="{(pa.pageGap ?? 8) / 3}px" aria-hidden="true">
              {#if pa.layout === "topBar"}<span class="mbar">{#if pa.captionStyle !== "mac"}<i class="sq"></i>{/if}</span>{/if}
              {#if pa.layout === "tabs"}
                <span class="mbar mtabs"><i class="mtab on"></i><i class="mtab"></i><i class="mtab"></i><i class="sq"></i></span>
                <span class="mbar mtool"><i class="maddr"></i></span>
              {:else if !b.patch.sidebar.autoHide}
                <span class="mside">
                  {#if pa.captionStyle === "mac"}<span class="dots"><i></i><i></i><i></i></span>{/if}
                  <i class="tabline on"></i><i class="tabline"></i><i class="tabline"></i>
                </span>
              {:else}<span class="medge"></span>{/if}
              <span class="mpage">{#if pa.layout === "vertical" && pa.captionStyle !== "mac"}<i class="sq"></i>{/if}</span>
            </span>
            <b>{b.label}</b>
          </button>
        {/each}
      </div>
      <p class="hint">{BROWSER_STYLES.find((b) => b.id === styleNow)?.hint ?? "Własne ustawienia — wybierz styl, aby zacząć od gotowego."}</p>
      <h3 class="minor">Szybkie zmiany</h3>
      <div class="styles">
        {#each STYLES as st (st.id)}
          <button class="style" onclick={() => save(st.patch)}><b>{st.label}</b><small>{st.hint}</small></button>
        {/each}
      </div>
    {/if}
    {@render head("colors", "Kolory")}
    {#if m("Motyw kolory")}
      <div class="themes" role="radiogroup" aria-label="Motyw">
        {#each cards as p (p)}
          {@const c = swatch(p)}
          <button role="radio" aria-checked={a.preset === p} class="theme" class:on={a.preset === p} title={presetLabel(p)} onclick={() => save({ appearance: { preset: p } })}>
            <span class="sw" style:background={c.chrome}><i style:background={c.surface}></i><i style:background={c.accent}></i></span>
            <small>{presetLabel(p)}</small>
          </button>
        {/each}
      </div>
    {/if}
    {@render seg("Tryb", a.theme, [["dark", "Ciemny"], ["light", "Jasny"], ["system", "Systemowy"]], (v) => save({ appearance: { theme: v, schedule: { ...a.schedule, enabled: false } } }))}
    {#if m("Akcent kolor")}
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
    {/if}
    {#if m("Akcent obszar roboczy kolor obszaru")}
      <div class="row">
        <span>Akcent w kolorze obszaru roboczego</span>
        <input type="checkbox" checked={a.workspaceAccent} aria-label="Akcent w kolorze aktywnego obszaru roboczego"
          onchange={(e) => save({ appearance: { workspaceAccent: e.currentTarget.checked } })} />
      </div>
      {#if a.workspaceAccent}<p class="hint">Każdy obszar roboczy ma swój akcent — jego kolor ustawisz prawym przyciskiem na obszarze.</p>{/if}
    {/if}
    {@render seg("Tło okna", a.backdrop, [["mica", "Mica"], ["micaAlt", "Mica Alt"], ["acrylic", "Akryl"], ["solid", "Jednolite"]], (v) => save({ appearance: { backdrop: v } }))}
    {#if m("Przezroczystość krycie")}
      <label class="row">
        <span>Krycie koloru</span>
        <input type="range" min="0" max="90" step="5" value={a.tint} aria-label="Krycie koloru motywu"
          oninput={(e) => shell.previewAppearance({ tint: Number(e.currentTarget.value) })}
          onchange={(e) => save({ appearance: { tint: Number(e.currentTarget.value) } })} />
      </label>
    {/if}
    {@render seg("Wypełnienie", a.chromeFill, [["theme", "Kolor"], ["gradient", "Gradient"], ["image", "Obraz"]], (v) => (v === "image" && !shell.backgroundUrl ? pickImage() : save({ appearance: { chromeFill: v } })))}
    {#if a.chromeFill === "image" && m("Obraz tła")}
      <div class="row">
        <span>Obraz tła</span>
        <div class="inline">
          <button class="small" onclick={pickImage}>Zmień…</button>
          <button class="small" onclick={clearImage}>Usuń</button>
        </div>
      </div>
      <label class="row">
        <span>Przyciemnienie</span>
        <input type="range" min="0" max="90" step="5" value={a.imageDim} aria-label="Przyciemnienie obrazu"
          oninput={(e) => shell.previewAppearance({ imageDim: Number(e.currentTarget.value) })}
          onchange={(e) => save({ appearance: { imageDim: Number(e.currentTarget.value) } })} />
      </label>
      <label class="row">
        <span>Rozmycie</span>
        <input type="range" min="0" max="40" step="2" value={a.imageBlur} aria-label="Rozmycie obrazu w pikselach"
          oninput={(e) => shell.previewAppearance({ imageBlur: Number(e.currentTarget.value) })}
          onchange={(e) => save({ appearance: { imageBlur: Number(e.currentTarget.value) } })} />
      </label>
      <label class="row">
        <span>Widoczność obrazu</span>
        <input type="range" min="10" max="100" step="5" value={a.imageOpacity} aria-label="Widoczność obrazu w procentach"
          oninput={(e) => shell.previewAppearance({ imageOpacity: Number(e.currentTarget.value) })}
          onchange={(e) => save({ appearance: { imageOpacity: Number(e.currentTarget.value) } })} />
      </label>
      {#if !q}<p class="hint">Przy tle Mica lub Akryl mniejsza widoczność obrazu i mniejsze krycie koloru pokazują pulpit pod oknem.</p>{/if}
    {/if}
    {#if m("Harmonogram jasny ciemny godzina")}
      <div class="row">
        <span>Jasny i ciemny o godzinie</span>
        <input type="checkbox" checked={a.schedule.enabled} aria-label="Zmieniaj jasny i ciemny o stałych godzinach"
          onchange={(e) => void save({ appearance: { schedule: { ...a.schedule, enabled: e.currentTarget.checked } } }).then(() => shell.applySchedule())} />
      </div>
      {#if a.schedule.enabled}
        <div class="row sub">
          <span>Jasny od</span><input type="time" value={a.schedule.lightFrom} onchange={(e) => void save({ appearance: { schedule: { ...a.schedule, lightFrom: e.currentTarget.value } } }).then(() => shell.applySchedule())} />
          <span>Ciemny od</span><input type="time" value={a.schedule.darkFrom} onchange={(e) => void save({ appearance: { schedule: { ...a.schedule, darkFrom: e.currentTarget.value } } }).then(() => shell.applySchedule())} />
        </div>
      {/if}
    {/if}
    {#if !q}<p class="more">Własny motyw z pięciu kolorów, pliki .novatheme i motywy z Chrome: Ustawienia → Wygląd.</p>{/if}
  {/if}

  {#if showSection("layout")}
    {@render head("layout", "Układ")}
    {@render seg("Układ", a.layout, [["vertical", "Pionowy"], ["topBar", "Z górnym paskiem"], ["tabs", "Karty u góry"]], (v) => save({ appearance: { layout: v } }))}
    {#if a.layout === "tabs" && !q}<p class="hint">Karty w pasku u góry okna, jak w większości przeglądarek. Paska bocznego wtedy nie ma; obszary robocze są obok kart.</p>{/if}
    {#if a.layout === "topBar"}
      {@render seg("Górny pasek", s.arrangement.barPosition, [["top", "Na górze"], ["bottom", "Na dole"]], (v) => save({ arrangement: { barPosition: v } }))}
    {/if}
    {@render seg("Pasek boczny", a.sidebarSide, [["left", "Z lewej"], ["right", "Z prawej"]], (v) => save({ appearance: { sidebarSide: v } }))}
    {#if a.sidebarSide === "left" && a.layout === "vertical"}
      {@render seg("Przyciski okna", a.captionPlacement, [["abovePage", "Nad stroną"], ["sidebar", "W pasku"]], (v) => save({ appearance: { captionPlacement: v } }))}
    {/if}
    {@render seg("Pasek boczny widoczny", sidebarMode, [["shown", "Zawsze"], ["rail", "Wąski"], ["hidden", "Chowany"]], (v) => save({ sidebar: { collapsed: v === "rail", autoHide: v === "hidden" } }))}
    {#if sidebarMode === "hidden" && !q}<p class="hint">Pasek wysuwa się, gdy wskaźnik dotknie krawędzi okna obok strony. Przypniesz go przyciskiem na dole paska albo z Ctrl+K.</p>{/if}
    {@render seg("Styl przycisków okna", a.captionStyle, [["windows", "Windows"], ["mac", "macOS"]], (v) => save({ appearance: { captionStyle: v } }))}
    {#if m("Odstęp wokół strony margines")}
      <label class="row">
        <span>Odstęp wokół strony</span>
        <input type="range" min="0" max="24" step="2" value={a.pageGap} aria-label="Odstęp wokół strony w pikselach"
          oninput={(e) => shell.previewAppearance({ pageGap: Number(e.currentTarget.value) })}
          onchange={(e) => save({ appearance: { pageGap: Number(e.currentTarget.value) } })} />
      </label>
    {/if}
    {#if m("Szerokość paska")}
      <label class="row">
        <span>Szerokość paska</span>
        <input type="range" min="180" max="480" step="10" value={s.sidebar.width} onchange={(e) => save({ sidebar: { width: Number(e.currentTarget.value) } })} />
      </label>
    {/if}
    {@render seg("Zwijaj w wąskim oknie", String(s.arrangement.autoCollapseBelow) as "0" | "900" | "1100" | "1300", [["0", "Nie"], ["900", "< 900 px"], ["1100", "< 1100 px"], ["1300", "< 1300 px"]], (v) => save({ arrangement: { autoCollapseBelow: Number(v) } }))}
    {@render seg("Tryb skupienia", s.arrangement.focusMode ? "yes" : "no", [["no", "Wyłączony"], ["yes", "Włączony"]], (v) => save({ arrangement: { focusMode: v === "yes" } }))}
    {#if m("Kolejność paska bocznego bloki")}
      <h3 class="minor">Kolejność paska bocznego</h3>
      <p class="hint">Przeciągnij albo użyj strzałek. {a.layout === "topBar" ? "W układzie z górnym paskiem nawigacja i adres są u góry." : ""}</p>
      <ol class="order" aria-label="Kolejność paska bocznego">
        {#each order as b, i (b)}
          <li
            draggable="true"
            class:dragging={dragFrom === i}
            ondragstart={(e) => { dragFrom = i; e.dataTransfer?.setData("text/plain", b); }}
            ondragover={(e) => e.preventDefault()}
            ondrop={(e) => { e.preventDefault(); if (dragFrom !== null && dragFrom !== i) void moveTo(dragFrom, i); dragFrom = null; }}
            ondragend={() => (dragFrom = null)}
          >
            <span class="grip" aria-hidden="true">⋮⋮</span>
            <span class="bname">{BLOCK_LABELS[b as SidebarBlock]}</span>
            <button class="icon-btn" aria-label={`${BLOCK_LABELS[b as SidebarBlock]} wyżej`} disabled={i === 0} onclick={() => moveTo(i, i - 1)}><Icon name="up" /></button>
            <button class="icon-btn" aria-label={`${BLOCK_LABELS[b as SidebarBlock]} niżej`} disabled={i === order.length - 1} onclick={() => moveTo(i, i + 1)}><Icon name="down" /></button>
          </li>
        {/each}
      </ol>
    {/if}
  {/if}

  {#if showSection("elements")}
    {@render head("elements", "Wygląd elementów")}
    {@render seg("Rogi", a.corners, [["sharp", "Ostre"], ["normal", "Zwykłe"], ["round", "Okrągłe"]], (v) => save({ appearance: { corners: v } }))}
    {@render seg("Czcionka", a.font, [["system", "Segoe"], ["narrow", "Wąska"], ["serif", "Szeryfowa"], ["mono", "Stała"]], (v) => { family = ""; void save({ appearance: { font: v, fontFamily: "" } }); })}
    {#if m("Czcionka własna font")}
      <label class="row">
        <span>Dowolna czcionka</span>
        <input class="text" maxlength="60" bind:value={family} placeholder="np. Aptos, Comic Sans MS" aria-label="Nazwa zainstalowanej czcionki"
          onchange={() => save({ appearance: { fontFamily: family.trim() } })} />
      </label>
    {/if}
    {@render seg("Grubość tekstu", a.bold ? "bold" : "normal", [["normal", "Zwykła"], ["bold", "Pogrubiona"]], (v) => save({ appearance: { bold: v === "bold" } }))}
    {@render seg("Wielkość", a.textSize, [["small", "Mała"], ["normal", "Zwykła"], ["large", "Duża"]], (v) => save({ appearance: { textSize: v } }))}
    {@render seg("Karty", a.tabDensity, [["comfortable", "Wygodne"], ["compact", "Gęste"]], (v) => save({ appearance: { tabDensity: v } }))}
    {@render seg("Aktywna karta", a.tabStyle, [["filled", "Wypełniona"], ["outline", "Obrys"], ["minimal", "Znacznik"]], (v) => save({ appearance: { tabStyle: v } }))}
    {@render seg("Przycisk ×", a.closeButton, [["hover", "Po najechaniu"], ["always", "Zawsze"], ["never", "Nigdy"]], (v) => save({ appearance: { closeButton: v } }))}
    {@render seg("Cienie", a.shadows ? "yes" : "no", [["yes", "Tak"], ["no", "Nie"]], (v) => save({ appearance: { shadows: v === "yes" } }))}
    {@render seg("Ruch", a.motion, [["smooth", "Płynny"], ["spring", "Sprężysty"]], (v) => save({ appearance: { motion: v } }))}
    {@render seg("Animacje", !a.animations ? "off" : a.animationSpeed, [["slow", "Wolne"], ["normal", "Zwykłe"], ["fast", "Szybkie"], ["off", "Wyłączone"]], (v) =>
      save({ appearance: v === "off" ? { animations: false } : { animations: true, animationSpeed: v } }))}
  {/if}

  {#if showSection("buttons")}
    {@render head("buttons", "Przyciski i sekcje")}
    {#if !q}<p class="hint">Ukryte przyciski zostają pod Ctrl+K i skrótami.</p>{/if}
    <div class="checks">
      {#each BUTTONS.filter((b) => m(`${b.label} ${b.where}`)) as b (b.key)}
        <label class="check">
          <input type="checkbox" checked={s.toolbar[b.key]} onchange={(e) => save({ toolbar: { [b.key]: e.currentTarget.checked } })} />
          <span>{b.label}</span><small>{b.where}</small>
        </label>
      {/each}
    </div>
  {/if}

  {#if showSection("newTab")}
    {@render head("newTab", "Nowa karta")}
    {#if m("Powitanie")}
      <label class="row">
        <span>Powitanie</span>
        <input class="text" maxlength="60" bind:value={greeting} placeholder="(bez napisu)" onchange={() => save({ newTab: { greeting: greeting.trim() } })} />
      </label>
    {/if}
    {@render seg("Zegar", s.newTab.clock ? "yes" : "no", [["no", "Nie"], ["yes", "Tak"]], (v) => save({ newTab: { clock: v === "yes" } }))}
    {#if s.newTab.clock}
      {@render seg("Wygląd zegara", s.newTab.clockStyle, [["digital", "Cyfrowy"], ["analog", "Wskazówki"]], (v) => save({ newTab: { clockStyle: v } }))}
      {@render seg("Miejsce zegara", s.newTab.clockPlace, [["center", "Środek"], ["topLeft", "Róg ↖"], ["bottomLeft", "Róg ↙"], ["bottomRight", "Róg ↘"]], (v) => save({ newTab: { clockPlace: v } }))}
      {@render seg("Wielkość zegara", s.newTab.clockSize, [["small", "Mały"], ["medium", "Średni"], ["large", "Duży"]], (v) => save({ newTab: { clockSize: v } }))}
      {@render seg("Sekundy", s.newTab.clockSeconds ? "yes" : "no", [["no", "Nie"], ["yes", "Tak"]], (v) => save({ newTab: { clockSeconds: v === "yes" } }))}
      {@render seg("Data pod zegarem", s.newTab.clockDate ? "yes" : "no", [["no", "Nie"], ["yes", "Tak"]], (v) => save({ newTab: { clockDate: v === "yes" } }))}
    {/if}
    {@render seg("Skróty z zakładek", s.newTab.shortcuts ? "yes" : "no", [["no", "Nie"], ["yes", "Tak"]], (v) => save({ newTab: { shortcuts: v === "yes" } }))}
    {@render seg("Tło nowej karty", s.newTab.background, [["theme", "Motyw"], ["accent", "Akcent"], ["color", "Kolor"], ["image", "Obraz"]], (v) => (v === "image" && !shell.backgroundUrl ? pickNtpImage() : save({ newTab: { background: v } })))}
    {#if s.newTab.background === "image" && !q}<p class="hint">Ten sam obraz co w „Kolory → Wypełnienie”, z tym samym rozmyciem i przyciemnieniem.</p>{/if}
    {#if s.newTab.background === "color" && m("Kolor tła")}
      <label class="row"><span>Kolor tła</span><input type="color" value={s.newTab.color} onchange={(e) => save({ newTab: { color: e.currentTarget.value.toLowerCase() } })} /></label>
    {/if}
    {#if m("Karty widżety notatka zadania kalendarz odwiedzane")}
      <h3 class="minor">Karty</h3>
      <p class="hint">Pod skrótami. Wszystko zostaje na tym komputerze.</p>
      <ol class="order" aria-label="Karty na nowej karcie">
        {#each widgetRows(widgets) as w (w.kind)}
          {@const i = widgets.indexOf(w.kind)}
          <li>
            <input type="checkbox" checked={w.on} aria-label={`Pokaż kartę: ${WIDGET_LABELS[w.kind]}`}
              onchange={(e) => save({ newTab: { widgets: e.currentTarget.checked ? [...widgets, w.kind] : widgets.filter((k) => k !== w.kind) } })} />
            <span class="bname">{WIDGET_LABELS[w.kind]}</span>
            {#if w.on}
              <button class="icon-btn" aria-label={`${WIDGET_LABELS[w.kind]} wcześniej`} disabled={i === 0} onclick={() => save({ newTab: { widgets: moveBlock(widgets, i, i - 1) } })}><Icon name="up" /></button>
              <button class="icon-btn" aria-label={`${WIDGET_LABELS[w.kind]} dalej`} disabled={i === widgets.length - 1} onclick={() => save({ newTab: { widgets: moveBlock(widgets, i, i + 1) } })}><Icon name="down" /></button>
            {/if}
          </li>
        {/each}
      </ol>
      {@render seg("Kolumny kart", String(s.newTab.columns) as "1" | "2" | "3", [["1", "1"], ["2", "2"], ["3", "3"]], (v) => save({ newTab: { columns: Number(v) } }))}
    {/if}
  {/if}

  {#if showSection("setups") && (!q || m("Zestawy plik zapisz wczytaj przywróć"))}
    <h3>Zestawy</h3>
    {#if !q}<p class="hint">Zestaw to cały wygląd naraz: kolory, układ, przyciski, nowa karta i CSS. Zapisz kilka i przełączaj jednym kliknięciem.</p>{/if}
    <div class="row">
      <input class="text grow" maxlength="40" bind:value={setupName} placeholder="Nazwa, np. Praca, Gry, Wieczór" aria-label="Nazwa nowego zestawu"
        onkeydown={(e) => { if (e.key === "Enter" && setupName.trim()) void saveSetup(); }} />
      <button class="small" disabled={!setupName.trim()} onclick={saveSetup}>Zapisz obecny</button>
    </div>
    {#if setups.length}
      <ul class="setups" aria-label="Zapisane zestawy">
        {#each setups as st (st.id)}
          <li>
            {#if renaming === st.id}
              <input class="text grow" maxlength="40" bind:value={renameText} aria-label="Nowa nazwa zestawu"
                onkeydown={(e) => { if (e.key === "Enter") void setupAction(async () => { await api.setupRename(st.id, renameText); renaming = null; }); if (e.key === "Escape") renaming = null; }} />
              <button class="small" onclick={() => setupAction(async () => { await api.setupRename(st.id, renameText); renaming = null; })}>OK</button>
            {:else if confirmDelete === st.id}
              <span class="sname">Usunąć „{st.name}”?</span>
              <button class="small danger" onclick={() => setupAction(async () => { await api.setupDelete(st.id); confirmDelete = null; })}>Usuń</button>
              <button class="small" onclick={() => (confirmDelete = null)}>Anuluj</button>
            {:else}
              <button class="apply" title="Zastosuj ten zestaw" onclick={() => applySetup(st)}><span class="sname">{st.name}</span><small>{fmtDate(st.savedAt)}</small></button>
              <button class="icon-btn" aria-label={`Nadpisz „${st.name}” obecnym wyglądem`} title="Nadpisz obecnym wyglądem" onclick={() => setupAction(() => api.setupSave(st.name))}><Icon name="save" /></button>
              <button class="icon-btn" aria-label={`Zmień nazwę „${st.name}”`} title="Zmień nazwę" onclick={() => { renaming = st.id; renameText = st.name; }}><Icon name="edit" /></button>
              <button class="icon-btn" aria-label={`Duplikuj „${st.name}”`} title="Duplikuj" onclick={() => setupAction(() => api.setupDuplicate(st.id))}><Icon name="copy" /></button>
              <button class="icon-btn" aria-label={`Usuń „${st.name}”`} title="Usuń" onclick={() => (confirmDelete = st.id)}><Icon name="trash" /></button>
            {/if}
          </li>
        {/each}
      </ul>
    {:else if !q}
      <p class="hint">Brak zapisanych zestawów.</p>
    {/if}
    <h3 class="minor">Plik wyglądu</h3>
    {#if !q}<p class="hint">Cały wygląd w jednym pliku .novalook, np. na drugi komputer albo dla znajomego. Obraz tła nie jest w pliku.</p>{/if}
    <div class="actions">
      <button onclick={() => api.lookExportFile().then((ok) => { if (ok) shell.notice = { kind: "info", text: "Zapisano wygląd do pliku." }; }, (e) => (error = api.toApiError(e).message))}>Zapisz do pliku</button>
      <button onclick={() => whole(() => api.lookImportFile(), "Wczytano wygląd z pliku.")}>Wczytaj z pliku</button>
      {#if confirmReset}
        <button class="danger" onclick={resetAll}>Tak, przywróć wszystko</button>
        <button onclick={() => (confirmReset = false)}>Anuluj</button>
      {:else}
        <button onclick={() => (confirmReset = true)}>Przywróć cały wygląd</button>
      {/if}
    </div>
    {#if !q}<p class="hint">Gdyby wygląd się popsuł: uruchom NOVA z opcją <code>--safe-mode</code> (skrót „NOVA (tryb awaryjny)” w menu Start). Pokaże domyślny wygląd bez własnego CSS.</p>{/if}
  {/if}

  {#if showSection("advanced") && (!q || m("CSS własny styl zaawansowane"))}
    {@render head("advanced", "Własny CSS")}
    {#if !q}
      <p class="hint">Styl tylko dla interfejsu NOVA, nigdy dla stron. Nie pobiera niczego z sieci. Zmiany widać od razu po zapisaniu.</p>
    {/if}
    <div class="row">
      <span>Włączony</span>
      <input type="checkbox" checked={s.advanced.cssEnabled} aria-label="Włącz własny CSS" onchange={(e) => save({ advanced: { cssEnabled: e.currentTarget.checked } })} />
    </div>
    <textarea class="css" spellcheck="false" bind:value={css} aria-label="Własny CSS" placeholder={'[data-nova="tab"][data-active] {\n  font-weight: 700;\n}'}></textarea>
    {#if cssError}<p class="err" role="alert">{cssError}</p>{/if}
    <div class="actions">
      <button disabled={!!cssError || css === s.advanced.customCss} onclick={() => save({ advanced: { customCss: css, cssEnabled: true } })}>Zapisz i zastosuj</button>
      <button disabled={css === s.advanced.customCss} onclick={() => (css = s.advanced.customCss)}>Odrzuć zmiany</button>
    </div>
    {#if shell.info?.safeMode}<p class="hint">Tryb awaryjny: własny CSS jest teraz wyłączony.</p>{/if}
    <details>
      <summary>Selektory NOVA</summary>
      <ul class="hooks">
        {#each CSS_HOOKS as [k, d] (k)}<li><code>[data-nova="{k}"]</code> {d}</li>{/each}
        <li><code>--accent</code>, <code>--chrome</code>, <code>--surface</code>, <code>--text</code>, <code>--radius-tab</code>, <code>--dur</code> i inne zmienne motywu</li>
      </ul>
    </details>
  {/if}
</div>

<style>
  .drawer {
    position: fixed; z-index: 42; top: 8px; bottom: 8px; right: 8px; width: min(420px, calc(100vw - 32px)); overflow: auto;
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    padding: 6px 16px 16px; user-select: text; outline: none;
  }
  .drawer.left { right: auto; left: 8px; }
  header { display: flex; align-items: center; justify-content: space-between; position: sticky; top: -6px; background: var(--chrome); padding-top: 4px; z-index: 1; }
  .tools { display: flex; gap: 2px; }
  h2 { font-size: 17px; font-weight: 600; margin: 6px 0; }
  h3 { font-size: 13px; font-weight: 600; margin: 18px 0 6px; }
  h3.minor { margin-top: 14px; }
  .shead { display: flex; align-items: baseline; justify-content: space-between; }
  .link { color: var(--muted); font-size: 12px; text-decoration: underline; text-underline-offset: 2px; }
  .link:hover:not(:disabled) { color: var(--text); }
  .search { width: 100%; margin: 4px 0 8px; background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 6px 10px; }
  .tabs { display: flex; flex-wrap: wrap; gap: 2px; border-bottom: 1px solid var(--line); padding-bottom: 6px; }
  .tabs button { padding: 4px 9px; border-radius: var(--radius-field); font-size: 12.5px; color: var(--muted); }
  .tabs button:hover { color: var(--text); background: var(--hover); }
  .tabs button.on { color: var(--text); background: var(--surface); box-shadow: inset 0 -2px 0 var(--accent); }
  .hint, .more { color: var(--muted); font-size: 12px; margin: 2px 0 6px; }
  .err { color: var(--danger); font-size: 12px; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 10px; min-height: 34px; }
  .row > span { flex: none; font-size: 12.5px; }
  .row.sub { justify-content: flex-end; gap: 6px; }
  .row.sub span { color: var(--muted); }
  .inline { display: flex; gap: 6px; }
  .seg { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 2px; background: var(--field); border-radius: var(--radius-field); padding: 2px; }
  .seg button { padding: 4px 8px; border-radius: calc(var(--radius-field) - 2px); font-size: 12px; color: var(--muted); }
  .seg button:hover { color: var(--text); }
  .seg button.on { background: var(--surface); color: var(--text); box-shadow: 0 1px 2px rgb(0 0 0 / 0.2); }
  /* Browser styles (D-029): a tiny window per style, drawn from that style's settings. */
  .looks { display: grid; grid-template-columns: repeat(5, 1fr); gap: 6px; }
  .look {
    display: flex; flex-direction: column; align-items: center; gap: 5px; padding: 6px 4px 5px;
    border: 1px solid var(--line); border-radius: var(--radius-field); font-size: 12px;
  }
  .look:hover { background: var(--hover); }
  .look.on { border-color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }
  .look b { font-weight: 600; }
  .mini {
    position: relative; width: 100%; aspect-ratio: 16 / 11; border-radius: 5px; overflow: hidden;
    display: grid; grid-template-columns: 30% 1fr; grid-template-rows: 1fr; background: var(--chrome-2);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .mini.top { grid-template-rows: 18% 1fr; }
  .mini.hidden { grid-template-columns: 6% 1fr; }
  .mini.tabs { grid-template-columns: 1fr; grid-template-rows: 13% 13% 1fr; }
  .mtabs { justify-content: flex-start; align-items: flex-end; gap: 1.5px; padding: 0 3px; }
  .mtabs .sq { margin-left: auto; align-self: center; }
  .mtab { display: block; width: 18%; height: 70%; border-radius: 2px 2px 0 0; background: var(--line); }
  .mtab.on { background: var(--surface); box-shadow: inset 0 1.5px 0 var(--accent); }
  .mtool { justify-content: flex-start; background: var(--surface); padding: 0 4px; }
  .maddr { display: block; width: 70%; height: 45%; border-radius: 2px; background: var(--chrome-2); }
  .mbar { grid-column: 1 / -1; display: flex; justify-content: flex-end; align-items: center; padding: 0 3px; background: var(--chrome); }
  .mside { display: flex; flex-direction: column; gap: 2px; padding: 3px; background: var(--chrome); }
  .medge { background: var(--chrome); }
  .mpage {
    position: relative; margin: var(--g); background: var(--surface); border-radius: 2px;
    box-shadow: 0 0 0 0.5px var(--line);
  }
  .mini.round .mpage { border-radius: 4px; }
  .tabline { display: block; height: 3px; border-radius: 2px; background: var(--line); }
  .tabline.on { background: var(--accent); }
  .dots { display: flex; gap: 1.5px; margin-bottom: 1px; }
  .dots i { width: 3px; height: 3px; border-radius: 50%; background: #ff5f57; }
  .dots i:nth-child(2) { background: #febc2e; }
  .dots i:nth-child(3) { background: #28c840; }
  .sq { position: absolute; top: 2px; right: 2px; width: 9px; height: 3px; border-radius: 1px; background: var(--muted); opacity: 0.6; }
  .mbar .sq { position: static; }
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
  .text { width: 190px; background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 5px 8px; }
  .text.grow { flex: 1; width: auto; min-width: 0; }
  input[type="range"] { width: 170px; accent-color: var(--accent); }
  input[type="checkbox"] { accent-color: var(--accent); width: 16px; height: 16px; }
  input[type="time"] { background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field); padding: 3px 6px; color-scheme: inherit; }
  .order { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .order li { display: flex; align-items: center; gap: 6px; padding: 2px 4px 2px 8px; border: 1px solid var(--line); border-radius: var(--radius-field); background: var(--surface); cursor: grab; }
  .order li.dragging { opacity: 0.5; }
  .order .icon-btn { width: 28px; height: 28px; }
  .grip { color: var(--muted); letter-spacing: -3px; font-size: 12px; }
  .bname { flex: 1; font-size: 12.5px; }
  .setups { list-style: none; margin: 6px 0 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .setups li { display: flex; align-items: center; gap: 2px; border: 1px solid var(--line); border-radius: var(--radius-field); padding: 2px 4px; }
  .setups .icon-btn { width: 28px; height: 28px; }
  .apply { flex: 1; min-width: 0; display: flex; align-items: baseline; gap: 8px; text-align: left; padding: 5px 6px; border-radius: calc(var(--radius-field) - 2px); }
  .apply:hover { background: var(--hover); }
  .sname { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12.5px; }
  .apply small { color: var(--muted); font-size: 11px; flex: none; }
  .small { padding: 4px 9px; border-radius: var(--radius-field); border: 1px solid var(--line); font-size: 12px; flex: none; }
  .small:hover:not(:disabled) { background: var(--hover); }
  .small:disabled { opacity: 0.45; cursor: default; }
  .small.danger, .actions .danger { background: var(--danger); color: #fff; border-color: transparent; }
  .actions { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 4px; }
  .actions button { padding: 5px 10px; border-radius: var(--radius-field); border: 1px solid var(--line); font-size: 12.5px; }
  .actions button:hover:not(:disabled) { background: var(--hover); }
  .actions button:disabled { opacity: 0.45; cursor: default; }
  .css {
    width: 100%; min-height: 180px; resize: vertical; margin-top: 6px; padding: 8px 10px; tab-size: 2;
    font: 12px/1.5 "Cascadia Mono", Consolas, monospace; color: var(--text);
    background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field);
  }
  details { margin-top: 10px; font-size: 12px; }
  summary { cursor: pointer; color: var(--muted); }
  .hooks { margin: 6px 0 0; padding-left: 16px; display: flex; flex-direction: column; gap: 3px; color: var(--muted); }
  code { font: 11.5px "Cascadia Mono", Consolas, monospace; color: var(--text); }
</style>
