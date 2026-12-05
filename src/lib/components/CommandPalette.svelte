<script lang="ts">
  // Command palette and quick search (Ctrl+K, Stage 11): browser commands, open tabs of every workspace,
  // bookmarks and history of this profile, and a web search. Enter runs the highlighted entry.
  import * as api from "../api";
  import type { Suggestion } from "../bindings/Suggestion";
  import { hostOf } from "../messages";
  import { score } from "../palette";
  import { shell } from "../shell.svelte";
  import { BROWSER_STYLES } from "../look";
  import Favicon from "./Favicon.svelte";
  import Icon from "./Icon.svelte";

  type Entry = { key: string; group: string; label: string; hint?: string; run: () => unknown; tab?: (typeof shell.allTabs)[number] };

  let query = $state("");
  let index = $state(0);
  let found = $state<Suggestion[]>([]);
  let input: HTMLInputElement | undefined = $state();
  let list: HTMLUListElement | undefined = $state();

  const close = () => shell.closeOverlay();
  const then = (f: () => unknown) => async () => {
    await close();
    await f();
  };
  const page = $derived(shell.page);
  const a = $derived(shell.settings?.appearance);

  /** Commands: label, keywords (other words people type), action. */
  const commands = $derived<[string, string, () => unknown, boolean?][]>([
    ["Nowa karta", "new tab otworz", then(() => shell.newTab())],
    ["Zamknij kartę", "close tab", then(() => shell.tabShortcut({ kind: "closeTab" })), !page],
    ["Przywróć zamkniętą kartę", "reopen undo closed", then(() => shell.reopenClosed()), !shell.canReopen],
    ["Odśwież stronę", "reload refresh", then(() => shell.history("reload")), !page?.url],
    [shell.activeBookmarked ? "Usuń z zakładek" : "Dodaj do zakładek", "bookmark gwiazdka ulubione", then(() => shell.toggleBookmark()), !page?.url],
    ["Szukaj w otwartych kartach", "tabs search karty", () => shell.switchOverlay("tabsearch")],
    ["Historia", "history", () => shell.switchOverlay("history")],
    ["Pobrane", "downloads pobieranie", () => shell.switchOverlay("downloads")],
    ["Tryb czytania", "reader czytnik artykul f9", then(() => shell.openReader()), !page?.url?.startsWith("http")],
    ["Zakładki", "bookmarks ulubione", () => shell.switchOverlay("bookmarks")],
    ["Hasła", "passwords sejf loginy", () => shell.switchOverlay("passwords")],
    ["Rozszerzenia", "extensions dodatki puzzle", () => shell.switchOverlay("extensions")],
    ["Ustawienia", "settings opcje preferencje", () => shell.switchOverlay("settings")],
    ["Dostosuj wygląd", "customize kolory uklad motyw przyciski wyglad personalizacja", () => shell.switchOverlay("customize")],
    [shell.sidebarRight ? "Pasek boczny z lewej" : "Pasek boczny z prawej", "sidebar strona prawa lewa", then(() => shell.updateLook({ appearance: { sidebarSide: shell.sidebarRight ? "left" : "right" } }))],
    [shell.focusMode ? "Zakończ tryb skupienia" : "Tryb skupienia", "focus skupienie zen pelny ekran ukryj pasek ctrl+shift+f", then(() => shell.toggleFocusMode())],
    ["Cofnij zmianę wyglądu", "undo cofnij wyglad", then(() => shell.undoLook())],
    ["Importuj z innej przeglądarki", "import chrome edge firefox", () => shell.switchOverlay("import")],
    ["Nowy obszar roboczy", "workspace przestrzen", then(() => shell.openWorkspaceEditor({ mode: "create" }))],
    ["Podziel widok z nową kartą", "split view obok", then(() => page && shell.splitWith(page.id, null)), !page || !!shell.splitOf(page.id)],
    ["Zakończ podział widoku", "split end", then(() => page && shell.endSplit(page.id)), !page || !shell.splitOf(page.id)],
    [page?.muted ? "Włącz dźwięk karty" : "Wycisz kartę", "mute wycisz dzwiek audio glosnik", then(() => page && shell.toggleMute(page)), !page?.live],
    ["Kopiuj adres strony", "copy url link skopiuj adres", then(() => page && shell.copyUrl(page.url)), !page?.url],
    ["Duplikuj kartę", "duplicate kopia karty", then(() => page && shell.openInNewTab(page.url, false)), !page?.url],
    ["Narzędzia deweloperskie", "devtools f12 inspect konsola", then(() => page && shell.openDevTools(page.id)), !page?.url],
    [shell.collapsed ? "Rozwiń pasek boczny" : "Zwiń pasek boczny", "sidebar", then(() => shell.updateSettings({ sidebar: { collapsed: !shell.collapsed } })), shell.autoHide],
    [shell.autoHide ? "Przypnij pasek boczny" : "Chowaj pasek boczny", "sidebar zen ukryj autoukrywanie wysuwany", then(() => (shell.autoHide ? shell.pinSidebar() : shell.updateLook({ sidebar: { autoHide: true } })))],
    ...BROWSER_STYLES.map((b): [string, string, () => unknown] => [`Styl: ${b.label}`, `styl wyglad ${b.id} ${b.hint}`, then(() => shell.updateLook(b.patch))]),
    [shell.theme === "dark" ? "Motyw jasny" : "Motyw ciemny", "theme dark light tryb", then(() => shell.updateSettings({ appearance: { theme: shell.theme === "dark" ? "light" : "dark" } })), a?.preset === "custom"],
    ["Zablokuj sejf haseł", "lock vault", then(() => shell.lockVault()), !shell.vault.unlocked],
  ]);

  // Bookmarks and history of this profile (debounced).
  let timer = 0;
  $effect(() => {
    const q = query.trim();
    const profile = shell.activeProfile?.id;
    clearTimeout(timer);
    if (!q || !profile) {
      found = [];
      return;
    }
    timer = window.setTimeout(async () => {
      found = await api.suggest(profile, q).catch(() => []);
    }, 80);
  });

  const entries = $derived.by<Entry[]>(() => {
    const q = query.trim();
    const cmds = commands
      .filter(([, , , off]) => !off)
      .map(([label, kw, run]) => ({ label, s: score(q, label, kw), run }))
      .filter((c) => c.s > 0)
      .sort((x, y) => y.s - x.s)
      .slice(0, q ? 6 : 20)
      .map((c): Entry => ({ key: `c:${c.label}`, group: "Polecenia", label: c.label, run: c.run }));
    if (!q) return cmds;
    const tabs = shell.allTabs
      .map((t) => ({ t, s: score(q, t.title || hostOf(t.url), t.url) }))
      .filter((x) => x.s > 0)
      .sort((x, y) => y.s - x.s)
      .slice(0, 5)
      .map(({ t }): Entry => ({ key: `t:${t.id}`, group: "Otwarte karty", label: t.title || hostOf(t.url) || "Nowa karta", hint: t.url, tab: t, run: then(() => shell.activate(t.id)) }));
    const open = new Set(shell.allTabs.map((t) => t.url));
    const pages = found
      .filter((f) => !open.has(f.url))
      .slice(0, 6)
      .map((f): Entry => ({ key: `p:${f.url}`, group: f.kind === "bookmark" ? "Zakładki" : "Historia", label: f.title || hostOf(f.url), hint: f.url, run: then(() => shell.go(f.url)) }));
    const web: Entry = { key: "w", group: "Internet", label: `Szukaj „${q}”`, hint: shell.settings?.search.engineName, run: then(() => shell.go(q)) };
    return [...cmds, ...tabs, ...pages, web];
  });

  $effect(() => {
    input?.focus();
  });
  $effect(() => {
    void query;
    index = 0;
  });
  $effect(() => {
    list?.querySelector<HTMLElement>(`[data-i="${index}"]`)?.scrollIntoView({ block: "nearest" });
  });

  function keys(e: KeyboardEvent) {
    const n = entries.length;
    if (e.key === "ArrowDown" && n) {
      e.preventDefault();
      index = (index + 1) % n;
    } else if (e.key === "ArrowUp" && n) {
      e.preventDefault();
      index = (index + n - 1) % n;
    } else if (e.key === "Enter") {
      e.preventDefault();
      void entries[index]?.run();
    }
  }
</script>

<div class="box" role="dialog" aria-label="Paleta poleceń">
  <input
    bind:this={input}
    bind:value={query}
    onkeydown={keys}
    placeholder="Wpisz polecenie, kartę, zakładkę lub szukaj w internecie"
    aria-label="Paleta poleceń"
    aria-controls="palette-list"
    aria-activedescendant={entries.length ? `pal-${index}` : undefined}
    role="combobox"
    aria-expanded="true"
    spellcheck="false"
  />
  <ul id="palette-list" role="listbox" bind:this={list}>
    {#each entries as e, i (e.key)}
      {#if i === 0 || entries[i - 1]!.group !== e.group}<li class="group" role="presentation">{e.group}</li>{/if}
      <li id={`pal-${i}`} data-i={i} role="option" aria-selected={i === index}>
        <button tabindex="-1" class:sel={i === index} onmouseenter={() => (index = i)} onclick={() => e.run()}>
          {#if e.tab}<Favicon tab={e.tab} />{:else if e.group === "Polecenia"}<Icon name="chevron" />{:else if e.group === "Internet"}<Icon name="globe" />{:else if e.group === "Zakładki"}<Icon name="star" />{:else}<Icon name="clock" />{/if}
          <span class="text">
            <span class="title">{e.label}</span>
            {#if e.hint}<span class="url">{e.hint}</span>{/if}
          </span>
        </button>
      </li>
    {/each}
  </ul>
  <footer><span>↑↓ wybór</span><span>Enter uruchom</span><span>Esc zamknij</span></footer>
</div>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="catch" onclick={close}></div>

<style>
  .catch { position: fixed; inset: 0; z-index: 41; background: var(--scrim); }
  .box {
    position: fixed; z-index: 42; left: 50%; top: 56px; translate: -50% 0; width: min(620px, calc(100vw - 32px));
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    display: flex; flex-direction: column; overflow: hidden; animation: drop var(--dur) var(--ease);
  }
  input {
    height: 48px; padding: 0 16px; border: 0; border-bottom: 1px solid var(--line); background: transparent; color: var(--text);
    font-size: 15px; outline: none;
  }
  ul { list-style: none; margin: 0; padding: 4px; max-height: min(460px, calc(100vh - 160px)); overflow: auto; }
  .group { padding: 8px 10px 3px; color: var(--muted); font-size: 11px; }
  button { display: flex; align-items: center; gap: 10px; width: 100%; padding: 7px 10px; border-radius: 8px; text-align: left; color: var(--text); }
  button :global(svg) { color: var(--muted); }
  button.sel { background: var(--hover); }
  button.sel :global(svg) { color: var(--accent); }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .title, .url { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .url { color: var(--muted); font-size: 12px; }
  footer { display: flex; gap: 14px; padding: 6px 14px; border-top: 1px solid var(--line); color: var(--muted); font-size: 11px; }
  @keyframes drop { from { opacity: 0; transform: translateY(-4px); } }
</style>
