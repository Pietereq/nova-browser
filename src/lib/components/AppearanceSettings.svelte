<script lang="ts">
  // Settings section "Wygląd" (D-013, D-016, D-023): theme, mode, accent, custom theme editor, theme files,
  // tab look, window background, animations, layout.
  import * as api from "../api";
  import type { Backdrop } from "../bindings/Backdrop";
  import type { CaptionPlacement } from "../bindings/CaptionPlacement";
  import type { CustomTheme } from "../bindings/CustomTheme";
  import type { ImportedTheme } from "../bindings/ImportedTheme";
  import type { Layout } from "../bindings/Layout";
  import type { TabDensity } from "../bindings/TabDensity";
  import type { TabStyle } from "../bindings/TabStyle";
  import type { Theme } from "../bindings/Theme";
  import type { ThemePreset } from "../bindings/ThemePreset";
  import { shell } from "../shell.svelte";
  import { ACCENTS, PRESETS, asCustom, contrast, derive, isHex, isLight } from "../themes";

  const a = $derived(shell.settings!.appearance);
  const modes: [Theme, string][] = [["dark", "Ciemny"], ["light", "Jasny"], ["system", "Systemowy"]];
  const layouts: [Layout, string][] = [["vertical", "Pionowy"], ["topBar", "Sidebar + górny pasek"], ["tabs", "Karty u góry"]];
  const backdrops: [Backdrop, string][] = [["mica", "Mica"], ["micaAlt", "Mica Alt"], ["acrylic", "Akryl"], ["solid", "Jednolite"]];
  const caps: [CaptionPlacement, string][] = [["abovePage", "Nad stroną"], ["sidebar", "W sidebarze"]];
  const densities: [TabDensity, string][] = [["comfortable", "Wygodna"], ["compact", "Kompaktowa"]];
  const styles: [TabStyle, string][] = [["filled", "Wypełniona"], ["outline", "Obrys"], ["minimal", "Minimalna"]];
  const fields: [keyof CustomTheme, string][] = [
    ["background", "Tło"], ["surface", "Panele i aktywna karta"], ["line", "Linie"], ["text", "Tekst"], ["muted", "Tekst drugorzędny"],
  ];

  let link = $state("");
  let busy = $state<string | null>(null);
  let error = $state("");

  const custom = $derived(a.preset === "custom");
  const accentOn = $derived(custom || a.customAccent);
  const pal = $derived(shell.palette);
  const accentContrast = $derived(pal ? contrast(pal.accent, pal.chrome) : 21);
  const textContrast = $derived(contrast(a.customTheme.text, a.customTheme.background));

  const save = (patch: Parameters<typeof shell.updateSettings>[0]["appearance"]) => shell.updateSettings({ appearance: patch });

  function pickPreset(p: ThemePreset) {
    void save({ preset: p });
  }

  /** The editor starts from what is on screen. */
  function copyCurrent() {
    if (!pal) return;
    const name = custom ? a.customTheme.name : `${PRESETS[a.preset as Exclude<ThemePreset, "custom">]?.label ?? "Mój"} (kopia)`;
    void save({ preset: "custom", customTheme: asCustom(pal, name), accentColor: pal.accent });
  }

  function editColor(k: keyof CustomTheme, v: string, commit: boolean) {
    const t = { ...a.customTheme, [k]: v };
    if (commit) void save({ customTheme: t });
    else shell.previewAppearance({ customTheme: t });
  }

  function setAccent(v: string, commit: boolean) {
    if (!isHex(v)) return;
    if (commit) void save({ accentColor: v.toLowerCase(), customAccent: true });
    else shell.previewAppearance({ accentColor: v, customAccent: true });
  }

  async function imported(f: () => Promise<ImportedTheme | null>, key: string) {
    busy = key;
    error = "";
    try {
      const t = await f();
      if (t) await shell.applyImportedTheme(t);
      if (t && key === "chrome") link = "";
    } catch (e) {
      error = api.toApiError(e).message;
    }
    busy = null;
  }

  async function exportTheme() {
    if (!pal) return;
    busy = "export";
    error = "";
    try {
      const t = custom ? a.customTheme : asCustom(pal, PRESETS[a.preset as Exclude<ThemePreset, "custom">].label);
      if (await api.themeExportFile(t, pal.accent)) shell.notice = { kind: "info", text: `Zapisano motyw „${t.name}”.` };
    } catch (e) {
      error = api.toApiError(e).message;
    }
    busy = null;
  }

  /** Swatch colours of a preset card in the current mode. */
  function swatch(p: ThemePreset) {
    if (p === "custom") return derive(a.customTheme, a.accentColor);
    return PRESETS[p][shell.theme];
  }
  const cards: ThemePreset[] = ["halpha", "graphite", "forest", "ocean", "paper", "contrast", "custom"];
</script>

<section>
  <h3>Wygląd</h3>

  <div class="themes" role="radiogroup" aria-label="Motyw kolorów">
    {#each cards as p (p)}
      {@const s = swatch(p)}
      <button class="card" role="radio" aria-checked={a.preset === p} onclick={() => pickPreset(p)}>
        <span class="preview" style:background={s.chrome} style:border-color={s.line}>
          <span class="bar" style:background={s.surface}><span class="dot" style:background={s.accent}></span></span>
          <span class="txt" style:background={s.text}></span>
          <span class="txt short" style:background={s.muted}></span>
        </span>
        <span class="name">{p === "custom" ? a.customTheme.name : PRESETS[p].label}</span>
      </button>
    {/each}
  </div>

  <div class="row" class:off={custom}><span>Tryb</span>
    <div class="seg" role="radiogroup" aria-label="Tryb">
      {#each modes as [v, l] (v)}
        <button role="radio" disabled={custom} aria-checked={a.theme === v} onclick={() => save({ theme: v })}>{l}</button>
      {/each}
    </div>
  </div>
  {#if custom}<p class="hint">Własny motyw jest {isLight(a.customTheme) ? "jasny" : "ciemny"}, bo tak wynika z koloru tła.</p>{/if}

  <div class="row"><span>Kolor akcentu</span>
    {#if !custom}
      <label class="inline"><input type="checkbox" checked={a.customAccent} onchange={(e) => save({ customAccent: e.currentTarget.checked })} />własny</label>
    {/if}
  </div>
  <div class="accents" class:off={!accentOn}>
    {#each ACCENTS as c (c)}
      <button
        class="sw"
        style:background={c}
        aria-label={`Akcent ${c}`}
        aria-pressed={accentOn && a.accentColor.toLowerCase() === c}
        onclick={() => setAccent(c, true)}
      ></button>
    {/each}
    <label class="pick" title="Dowolny kolor">
      <input type="color" value={a.accentColor} oninput={(e) => setAccent(e.currentTarget.value, false)} onchange={(e) => setAccent(e.currentTarget.value, true)} aria-label="Dowolny kolor akcentu" />
    </label>
  </div>
  {#if accentContrast < 3}
    <p class="warn">Akcent słabo odróżnia się od tła (kontrast {accentContrast.toFixed(1)}:1, zalecane co najmniej 3:1).</p>
  {/if}
  <p class="hint">Tekst na przyciskach w kolorze akcentu dobiera się sam (biały albo ciemny), żeby był czytelny.</p>

  {#if custom}
    <div class="editor">
      <label class="nm"><span>Nazwa</span>
        <input value={a.customTheme.name} maxlength="40" onchange={(e) => e.currentTarget.value.trim() && save({ customTheme: { ...a.customTheme, name: e.currentTarget.value.trim() } })} />
      </label>
      {#each fields as [k, l] (k)}
        <label class="col">
          <input type="color" value={a.customTheme[k]} oninput={(e) => editColor(k, e.currentTarget.value, false)} onchange={(e) => editColor(k, e.currentTarget.value, true)} />
          <span>{l}</span><code>{a.customTheme[k]}</code>
        </label>
      {/each}
      {#if textContrast < 4.5}
        <p class="warn">Tekst słabo czytelny na tle (kontrast {textContrast.toFixed(1)}:1, zalecane co najmniej 4,5:1).</p>
      {/if}
    </div>
  {/if}
  <div class="buttons">
    <button class="btn" onclick={copyCurrent}>{custom ? "Zacznij od nowa z tego motywu" : "Edytuj kopię tego motywu"}</button>
    <button class="btn" disabled={busy !== null} onclick={exportTheme}>Eksportuj…</button>
    <button class="btn" disabled={busy !== null} onclick={() => imported(api.themeImportFile, "file")}>Importuj plik…</button>
  </div>
  <form class="chrome" onsubmit={(e) => { e.preventDefault(); void imported(() => api.themeImportChrome(link.trim()), "chrome"); }}>
    <input bind:value={link} placeholder="Link do motywu w Chrome Web Store" aria-label="Link do motywu Chrome" spellcheck="false" />
    <button class="btn" type="submit" disabled={!link.trim() || busy !== null}>{busy === "chrome" ? "Pobieram…" : "Pobierz kolory"}</button>
    <button class="btn" type="button" disabled={busy !== null} onclick={() => imported(api.themeImportCrx, "crx")}>Z pliku .crx…</button>
  </form>
  <p class="hint">Z motywów Chrome bierzemy tylko kolory (bez obrazków). Import zastępuje Twój własny motyw.</p>
  {#if error}<p class="err" role="alert">{error}</p>{/if}

  <h4>Karty</h4>
  <div class="row"><span>Gęstość</span>
    <div class="seg" role="radiogroup" aria-label="Gęstość kart">
      {#each densities as [v, l] (v)}
        <button role="radio" aria-checked={a.tabDensity === v} onclick={() => save({ tabDensity: v })}>{l}</button>
      {/each}
    </div>
  </div>
  <div class="row"><span>Aktywna karta</span>
    <div class="seg" role="radiogroup" aria-label="Wygląd aktywnej karty">
      {#each styles as [v, l] (v)}
        <button role="radio" aria-checked={a.tabStyle === v} onclick={() => save({ tabStyle: v })}>{l}</button>
      {/each}
    </div>
  </div>

  <h4>Okno</h4>
  <div class="row"><span>Tło okna</span>
    <div class="seg" role="radiogroup" aria-label="Tło okna">
      {#each backdrops as [v, l] (v)}
        <button role="radio" aria-checked={a.backdrop === v} onclick={() => save({ backdrop: v })}>{l}</button>
      {/each}
    </div>
  </div>
  <label class="row" class:off={a.backdrop === "solid"}><span>Zabarwienie paska</span>
    <span class="slider">
      <input
        type="range" min="0" max="90" step="5" value={a.tint} disabled={a.backdrop === "solid"}
        oninput={(e) => shell.previewAppearance({ tint: +e.currentTarget.value })}
        onchange={(e) => save({ tint: +e.currentTarget.value })}
        aria-label="Zabarwienie paska w procentach"
      /><output>{a.tint}%</output>
    </span>
  </label>
  <p class="hint">Mica i Mica Alt pokazują odcień tapety, Akryl rozmywa to, co jest pod oknem (Windows 11). Mniejsze zabarwienie = więcej tapety. Strony i panele zawsze mają pełne tło.</p>
  <div class="row"><span>Układ</span>
    <div class="seg" role="radiogroup" aria-label="Układ">
      {#each layouts as [v, l] (v)}
        <button role="radio" aria-checked={shell.layout === v} onclick={() => save({ layout: v })}>{l}</button>
      {/each}
    </div>
  </div>
  <div class="row" class:off={shell.layout !== "vertical"}><span>Przyciski okna</span>
    <div class="seg" role="radiogroup" aria-label="Przyciski okna">
      {#each caps as [v, l] (v)}
        <button role="radio" disabled={shell.layout !== "vertical"} aria-checked={shell.captionPlacement === v} onclick={() => save({ captionPlacement: v })}>{l}</button>
      {/each}
    </div>
  </div>
  {#if shell.layout !== "vertical"}<p class="hint">W układzie z górnym paskiem przyciski okna są zawsze w górnym pasku.</p>{/if}
  <div class="row"><span>Animacje</span>
    <span class="inline-group">
      <div class="seg" role="radiogroup" aria-label="Szybkość animacji">
        <button role="radio" aria-checked={a.animations && a.animationSpeed === "normal"} onclick={() => save({ animations: true, animationSpeed: "normal" })}>Normalne</button>
        <button role="radio" aria-checked={a.animations && a.animationSpeed === "fast"} onclick={() => save({ animations: true, animationSpeed: "fast" })}>Szybkie</button>
        <button role="radio" aria-checked={!a.animations} onclick={() => save({ animations: false })}>Wyłączone</button>
      </div>
    </span>
  </div>
  <p class="hint">Gdy w Windows włączone jest ograniczenie animacji, NOVA też ich nie pokazuje.</p>
</section>

<style>
  h3 { font-size: 14px; font-weight: 600; margin: 18px 0 8px; }
  h4 { font-size: 13px; font-weight: 600; margin: 16px 0 4px; color: var(--muted); }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 36px; }
  .row.off > span:first-child { color: var(--muted); }
  .seg { display: flex; background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 2px; }
  .seg button { padding: 4px 10px; border-radius: 6px; color: var(--muted); }
  .seg button[aria-checked="true"] { background: var(--surface); color: var(--text); box-shadow: inset 0 -2px 0 var(--accent); }
  .seg button:disabled { cursor: default; opacity: 0.6; }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 0; }
  .warn { color: var(--danger); font-size: 12px; margin: 4px 0; }
  .err { color: var(--danger); font-size: 12px; margin: 6px 0; }
  .themes { display: grid; grid-template-columns: repeat(auto-fill, minmax(112px, 1fr)); gap: 8px; margin-bottom: 8px; }
  .card { display: flex; flex-direction: column; gap: 6px; padding: 6px; border-radius: 10px; border: 1px solid transparent; text-align: left; }
  .card:hover { background: var(--hover); }
  .card[aria-checked="true"] { border-color: var(--accent); background: var(--hover); }
  .preview { display: flex; flex-direction: column; gap: 5px; height: 58px; padding: 7px; border-radius: 7px; border: 1px solid; overflow: hidden; }
  .bar { height: 14px; border-radius: 4px; display: flex; align-items: center; padding: 0 5px; }
  .dot { width: 6px; height: 6px; border-radius: 50%; }
  .txt { height: 4px; border-radius: 2px; width: 80%; opacity: 0.9; }
  .txt.short { width: 55%; }
  .name { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .inline { display: flex; gap: 6px; align-items: center; color: var(--muted); font-size: 12px; }
  .accents { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; margin: 2px 0 4px; }
  .accents.off { opacity: 0.45; }
  .sw { width: 24px; height: 24px; border-radius: 50%; box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.2); }
  .sw[aria-pressed="true"] { outline: 2px solid var(--text); outline-offset: 2px; }
  .pick input { width: 30px; height: 26px; padding: 0; border: 1px solid var(--line); border-radius: 6px; background: none; cursor: pointer; }
  .editor { display: grid; gap: 6px; margin: 8px 0; padding: 10px 12px; border-radius: 10px; background: var(--field); border: 1px solid var(--line); }
  .nm { display: flex; align-items: center; gap: 10px; }
  .nm input { flex: 1; background: var(--chrome); border: 1px solid var(--line); border-radius: 6px; padding: 4px 8px; }
  .col { display: flex; align-items: center; gap: 10px; }
  .col input { width: 34px; height: 24px; padding: 0; border: 1px solid var(--line); border-radius: 6px; background: none; cursor: pointer; }
  .col span { flex: 1; }
  .col code { color: var(--muted); font-size: 12px; }
  .buttons { display: flex; gap: 6px; flex-wrap: wrap; margin: 8px 0 6px; }
  .btn { padding: 6px 12px; border-radius: 8px; border: 1px solid var(--line); }
  .btn:hover:not(:disabled) { background: var(--hover); }
  .btn:disabled { opacity: 0.45; cursor: default; }
  .chrome { display: flex; gap: 6px; flex-wrap: wrap; }
  .chrome input { flex: 1; min-width: 180px; background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 6px 10px; }
  .slider { display: flex; align-items: center; gap: 8px; }
  .slider input { width: 160px; accent-color: var(--accent); }
  .slider output { width: 36px; text-align: right; font-variant-numeric: tabular-nums; color: var(--muted); }
  input[type="checkbox"] { accent-color: var(--accent); }
</style>
