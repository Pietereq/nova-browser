<script lang="ts">
  // Reading mode (D-024): the page's article as plain text blocks over the content area. Text only (no page
  // HTML), rendered with Svelte's escaping. Preferences are kept in localStorage (UI-only, not synced).
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  type Prefs = { size: number; font: "serif" | "sans"; width: "narrow" | "wide"; tone: "theme" | "sepia" };
  const KEY = "nova.reader";
  const SIZES = [16, 17, 18, 19, 20, 22, 24, 26];
  function load(): Prefs {
    try {
      return { size: 19, font: "serif", width: "narrow", tone: "theme", ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
    } catch {
      return { size: 19, font: "serif", width: "narrow", tone: "theme" };
    }
  }
  let prefs = $state<Prefs>(load());
  $effect(() => localStorage.setItem(KEY, JSON.stringify(prefs)));

  const doc = $derived(shell.reader?.doc ?? null);
  const r = $derived(shell.contentRect);
  let closeBtn: HTMLButtonElement | undefined = $state();
  $effect(() => closeBtn?.focus());

  function step(d: number) {
    const i = SIZES.indexOf(prefs.size);
    prefs.size = SIZES[Math.max(0, Math.min(SIZES.length - 1, (i < 0 ? 3 : i) + d))] ?? 19;
  }
  const date = $derived.by(() => {
    if (!doc?.published) return "";
    const d = new Date(doc.published);
    return Number.isNaN(d.getTime()) ? "" : d.toLocaleDateString("pl-PL", { day: "numeric", month: "long", year: "numeric" });
  });
</script>

<div
  class="reader"
  class:sepia={prefs.tone === "sepia"}
  class:sans={prefs.font === "sans"}
  class:wide={prefs.width === "wide"}
  role="dialog"
  aria-modal="true"
  aria-label="Tryb czytania"
  style:left="{r.x}px"
  style:top="{r.y}px"
  style:width="{r.width}px"
  style:height="{r.height}px"
  style:--size="{prefs.size}px"
>
  <div class="bar">
    <button bind:this={closeBtn} class="close" onclick={() => shell.closeOverlay()} title="Zamknij tryb czytania (F9 lub Esc)">
      <Icon name="back" /> WrĂłÄ‡ do strony
    </button>
    <span class="grow"></span>
    <div class="group" role="group" aria-label="Rozmiar tekstu">
      <button onclick={() => step(-1)} disabled={prefs.size <= SIZES[0]!} aria-label="Mniejszy tekst">Aâ’</button>
      <button onclick={() => step(1)} disabled={prefs.size >= SIZES[SIZES.length - 1]!} aria-label="WiÄ™kszy tekst">A+</button>
    </div>
    <div class="group" role="group" aria-label="KrĂłj pisma">
      <button aria-pressed={prefs.font === "serif"} onclick={() => (prefs.font = "serif")} class="f-serif">Szeryfowy</button>
      <button aria-pressed={prefs.font === "sans"} onclick={() => (prefs.font = "sans")}>Bezszeryfowy</button>
    </div>
    <div class="group" role="group" aria-label="SzerokoĹ›Ä‡">
      <button aria-pressed={prefs.width === "narrow"} onclick={() => (prefs.width = "narrow")}>WÄ…sko</button>
      <button aria-pressed={prefs.width === "wide"} onclick={() => (prefs.width = "wide")}>Szeroko</button>
    </div>
    <div class="group" role="group" aria-label="TĹ‚o">
      <button aria-pressed={prefs.tone === "theme"} onclick={() => (prefs.tone = "theme")}>Motyw</button>
      <button aria-pressed={prefs.tone === "sepia"} onclick={() => (prefs.tone = "sepia")}>Sepia</button>
    </div>
  </div>

  {#if doc}
    <article lang={doc.lang || undefined}>
      <p class="site">{doc.site}</p>
      <h1>{doc.title}</h1>
      <p class="meta">
        {#if doc.byline}<span>{doc.byline}</span>{/if}
        {#if date}<span>{date}</span>{/if}
        <span>{doc.minutes} min czytania</span>
      </p>
      {#each doc.blocks as b, i (i)}
        {#if b.kind === "h2"}<h2>{b.text}</h2>
        {:else if b.kind === "h3"}<h3>{b.text}</h3>
        {:else if b.kind === "li"}<p class="li">{b.text}</p>
        {:else if b.kind === "quote"}<blockquote>{b.text}</blockquote>
        {:else if b.kind === "pre"}<pre>{b.text}</pre>
        {:else if b.kind === "caption"}<p class="caption">{b.text}</p>
        {:else}<p>{b.text}</p>{/if}
      {/each}
      <p class="end">Koniec artykuĹ‚u Â· {doc.words.toLocaleString("pl-PL")} sĹ‚Ăłw</p>
    </article>
  {/if}
</div>

<style>
  .reader {
    position: fixed; z-index: 40; overflow: auto; background: var(--chrome); color: var(--text);
    user-select: text;
    --ink: var(--text); --soft: var(--muted); --rule: var(--line);
  }
  .reader.sepia { background: #f4ecd8; --ink: #3b3127; --soft: #7a6a55; --rule: #ddd0b4; color: var(--ink); }
  .bar {
    position: sticky; top: 0; display: flex; align-items: center; gap: 8px; flex-wrap: wrap; padding: 8px 12px;
    background: inherit; border-bottom: 1px solid var(--rule); z-index: 1;
  }
  .grow { flex: 1; }
  .close { display: flex; align-items: center; gap: 6px; padding: 5px 10px 5px 6px; border-radius: 8px; color: inherit; }
  .close:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); }
  .group { display: flex; border: 1px solid var(--rule); border-radius: 8px; overflow: hidden; }
  .group button { padding: 4px 10px; font-size: 12px; color: inherit; }
  .group button + button { border-left: 1px solid var(--rule); }
  .group button[aria-pressed="true"] { background: color-mix(in srgb, var(--ink) 12%, transparent); font-weight: 600; }
  .group button:disabled { opacity: 0.35; cursor: default; }
  .f-serif { font-family: Cambria, Georgia, serif; }

  article {
    --measure: 66ch;
    max-width: var(--measure); margin: 0 auto; padding: 40px 28px 96px;
    font-family: Cambria, Georgia, "Times New Roman", serif; font-size: var(--size); line-height: 1.7; color: var(--ink);
    font-kerning: normal; hanging-punctuation: first; text-wrap: pretty;
  }
  .sans article { font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; line-height: 1.6; }
  .wide article { --measure: 88ch; }
  .site { font-family: "Segoe UI Variable Text", "Segoe UI", sans-serif; font-size: 13px; color: var(--soft); margin: 0 0 10px; letter-spacing: 0.02em; }
  h1 { font-size: 2.05em; line-height: 1.18; margin: 0 0 14px; font-weight: 700; text-wrap: balance; letter-spacing: -0.01em; }
  .meta {
    font-family: "Segoe UI Variable Text", "Segoe UI", sans-serif; font-size: 13px; color: var(--soft);
    display: flex; flex-wrap: wrap; gap: 4px 16px; margin: 0 0 32px; padding-bottom: 20px; border-bottom: 1px solid var(--rule);
  }
  h2 { font-size: 1.38em; line-height: 1.3; margin: 1.8em 0 0.5em; text-wrap: balance; }
  h3 { font-size: 1.15em; line-height: 1.35; margin: 1.5em 0 0.4em; }
  p { margin: 0 0 1em; }
  .li { padding-left: 1.4em; position: relative; margin-bottom: 0.45em; }
  .li::before { content: "â€˘"; position: absolute; left: 0.35em; color: var(--accent); }
  .sepia .li::before { color: var(--soft); }
  blockquote { margin: 1.4em 0; padding: 0.1em 0 0.1em 1.1em; border-left: 3px solid var(--accent); font-style: italic; color: var(--ink); }
  .sepia blockquote { border-left-color: var(--soft); }
  pre {
    font-family: "Cascadia Mono", Consolas, monospace; font-size: 0.78em; line-height: 1.55; white-space: pre-wrap; overflow-wrap: anywhere;
    background: color-mix(in srgb, var(--ink) 6%, transparent); padding: 12px 14px; border-radius: 8px; margin: 0 0 1.2em;
  }
  .caption { font-family: "Segoe UI Variable Text", "Segoe UI", sans-serif; font-size: 0.72em; color: var(--soft); text-align: center; }
  .end { margin-top: 48px; text-align: center; font-family: "Segoe UI Variable Text", "Segoe UI", sans-serif; font-size: 13px; color: var(--soft); }
</style>
