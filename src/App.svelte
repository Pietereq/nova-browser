<script lang="ts">
  // NOVA shell (Stage 3). Two layouts (D-013): "vertical" (everything in the sidebar) and "topBar"
  // (navigation + address in a top bar, tabs in the sidebar). Exactly one CaptionButtons is mounted.
  import { onMount } from "svelte";
  import CaptionButtons from "./lib/components/CaptionButtons.svelte";
  import CaptionStrip from "./lib/components/CaptionStrip.svelte";
  import ContentArea from "./lib/components/ContentArea.svelte";
  import Notice from "./lib/components/Notice.svelte";
  import OverlayLayer from "./lib/components/OverlayLayer.svelte";
  import Sidebar from "./lib/components/Sidebar.svelte";
  import TabStrip from "./lib/components/TabStrip.svelte";
  import TopBar from "./lib/components/TopBar.svelte";
  import { shell } from "./lib/shell.svelte";
  import { cssVars } from "./lib/themes";

  // Mirrors SIDEBAR_MIN / SIDEBAR_MAX in nova-data (validated there as well).
  const MIN = 180;
  const MAX = 480;

  onMount(() => void shell.init());

  // Theme (D-023): the palette goes onto :root as CSS variables; theme.css holds the Hα defaults until settings load.
  $effect(() => {
    const root = document.documentElement;
    const a = shell.settings?.appearance;
    root.dataset.theme = shell.theme;
    root.dataset.backdrop = shell.backdrop;
    root.dataset.animations = String(a?.animations ?? true);
    root.dataset.speed = a?.animationSpeed ?? "normal";
    root.dataset.motion = a?.motion ?? "smooth";
    root.style.setProperty("--gap", `${a?.pageGap ?? 8}px`);
    // Bookmarks bar under the top bar (D-031): the header grows by its height.
    root.style.setProperty("--tabstrip-h", shell.tabsTop && !shell.focusMode ? "42px" : "0px");
    const bm = shell.hasTopBar && !shell.focusMode && shell.show?.bookmarksBar !== false && !shell.bookmarksBarEmpty;
    root.style.setProperty("--bm-h", bm ? "30px" : "0px");
    root.dataset.tabDensity = a?.tabDensity ?? "comfortable";
    root.dataset.tabStyle = a?.tabStyle ?? "filled";
    // Customization (D-026): corners, interface font and text size, tab close buttons.
    root.dataset.corners = a?.corners ?? "normal";
    root.dataset.font = a?.font ?? "system";
    root.dataset.textSize = a?.textSize ?? "normal";
    root.dataset.closeButton = a?.closeButton ?? "hover";
    root.style.setProperty("--tint", `${a?.tint ?? 45}%`);
    if (shell.palette) for (const [k, v] of Object.entries(cssVars(shell.theme, shell.palette))) root.style.setProperty(k, v);
    // Customize center (D-027): any installed font, weight, shadows, what fills the window.
    root.dataset.bold = String(a?.bold ?? false);
    const family = a?.fontFamily.trim();
    for (const v of ["--font", "--font-text"]) {
      if (family) root.style.setProperty(v, `"${family}", "Segoe UI", system-ui, sans-serif`);
      else root.style.removeProperty(v);
    }
    if (a && !a.shadows) root.style.setProperty("--shadow", "none");
    const fill = a?.chromeFill ?? "theme";
    root.dataset.fill = fill === "image" && !shell.backgroundUrl ? "theme" : fill;
    root.style.setProperty("--dim", `${a?.imageDim ?? 55}%`);
    root.style.setProperty("--img-blur", `${a?.imageBlur ?? 0}px`);
    root.style.setProperty("--img-opacity", String((a?.imageOpacity ?? 100) / 100));
    if (shell.backgroundUrl) root.style.setProperty("--bg-image", `url("${shell.backgroundUrl}")`);
    else root.style.removeProperty("--bg-image");
    if (fill === "image" && shell.backgroundUrl) root.style.setProperty("--fill-image", `url("${shell.backgroundUrl}")`);
    else root.style.removeProperty("--fill-image");
  });

  // User CSS (D-027): NOVA's own interface only; off in safe mode.
  $effect(() => {
    const adv = shell.settings?.advanced;
    const css = adv?.cssEnabled && !shell.info?.safeMode ? adv.customCss : "";
    let el = document.getElementById("nova-user-css");
    if (!css) {
      el?.remove();
      return;
    }
    if (!el) {
      el = document.createElement("style");
      el.id = "nova-user-css";
      document.head.append(el);
    }
    el.textContent = css;
  });

  // With the sidebar on the right the caption buttons always sit in it, i.e. in the window's top-right corner.
  // Focus mode and a bottom bar keep the caption buttons in a strip above the page.
  // A hidden sidebar (D-029) also puts them there: the strip is the window's only handle then.
  const strip = $derived(
    shell.focusMode ||
      (shell.layout === "topBar" && shell.barBottom) ||
      (shell.layout === "vertical" && (shell.autoHide || (shell.captionPlacement === "abovePage" && !shell.sidebarRight))),
  );

  // Hidden sidebar (D-033, behaviour taken from Zen's compact mode): the pointer on the window edge slides the sidebar
  // out at once and the page moves over (it stays live: covering a native page would freeze it into a snapshot).
  // It stays out while the pointer is on it, while a menu or panel is open, and when the pointer left through the
  // window's own edge; otherwise it slides back shortly after the pointer leaves.
  const KEEP_MS = 300;
  const OUTSIDE_MS = 1500;
  let hideTimer = 0;
  let onSide = false;
  function edgeEnter() {
    clearTimeout(hideTimer);
    shell.peek = true;
  }
  function sideEnter() {
    onSide = true;
    clearTimeout(hideTimer);
  }
  function scheduleHide(ms: number) {
    clearTimeout(hideTimer);
    hideTimer = window.setTimeout(() => {
      if (!onSide && !shell.overlay) shell.peek = false;
    }, ms);
  }
  function sideLeave(e: MouseEvent) {
    onSide = false;
    if (!shell.autoHide || !shell.peek) return;
    // Left through the window edge (within 10 px, as Zen checks): give the pointer time to come back.
    const out = e.clientX <= 10 || e.clientX >= innerWidth - 10 || e.clientY <= 0 || e.clientY >= innerHeight - 1;
    scheduleHide(out ? OUTSIDE_MS : KEEP_MS);
  }
  // A menu opened from the sidebar keeps it out; when it closes with the pointer elsewhere, it slides back.
  // Only on the moment the overlay closes: sliding out must never start a hide timer by itself, or a pointer
  // resting on the edge would see the sidebar come and go.
  let hadOverlay = false;
  $effect(() => {
    const open = !!shell.overlay;
    if (hadOverlay && !open && shell.peek && !onSide) scheduleHide(KEEP_MS);
    hadOverlay = open;
  });
  $effect(() => {
    if (!shell.autoHide) shell.peek = false;
  });

  // Sidebar resize: live width while dragging, persisted once on release.
  let dragWidth = $state<number | null>(null);
  const width = $derived(shell.autoHide ? (shell.peek ? `${shell.sidebarWidth}px` : "0px") : shell.collapsed ? "var(--rail)" : `${dragWidth ?? shell.sidebarWidth}px`);
  const clamp = (w: number) => Math.round(Math.min(MAX, Math.max(MIN, w)));

  function startResize(e: PointerEvent) {
    if (shell.collapsed || e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startW = shell.sidebarWidth;
    const dir = shell.sidebarRight ? -1 : 1;
    const move = (m: PointerEvent) => (dragWidth = clamp(startW + dir * (m.clientX - startX)));
    const up = async () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      if (dragWidth !== null && dragWidth !== shell.sidebarWidth) await shell.updateSettings({ sidebar: { width: dragWidth } });
      dragWidth = null;
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  }

  function resizeKey(e: KeyboardEvent) {
    if (shell.collapsed || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
    e.preventDefault();
    const grow = (e.key === "ArrowRight") !== shell.sidebarRight;
    void shell.updateSettings({ sidebar: { width: clamp(shell.sidebarWidth + (grow ? 16 : -16)) } });
  }
</script>

<svelte:window onkeydown={(e) => shell.onKeydown(e)} onpointerdown={() => shell.closeExtPopup()} />

{#if shell.settings}
  <div class="app {shell.tabsTop ? 'topBar tabs' : shell.layout}" class:right={shell.sidebarRight} class:focus={shell.focusMode} class:bottom={shell.barBottom} class:autohide={shell.autoHide} style:--sidebar-w={shell.tabsTop ? "0px" : width}>
    {#if shell.hasTopBar && !shell.focusMode}
      <header class="top" data-nova="topbar">
        {#if shell.tabsTop}<TabStrip />{/if}
        <TopBar captions={!shell.barBottom && !shell.tabsTop} />
      </header>
    {/if}
    {#if shell.tabsTop}
      <!-- Tabs on top (D-035): no sidebar. -->
    {:else if shell.autoHide}
      {#if !shell.peek}<button class="edge" data-nova="edge" tabindex="-1" aria-label="Pokaż pasek boczny" onmouseenter={edgeEnter} onclick={edgeEnter}></button>{/if}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="side peek" class:out={shell.peek} style:--peek-w="{shell.sidebarWidth}px" onmouseenter={sideEnter} onmouseleave={sideLeave} inert={!shell.peek}>
        <Sidebar floating />
      </div>
    {:else if !shell.focusMode}
    <div class="side">
      <Sidebar />
      {#if !shell.collapsed}
        <div
          class="resize"
          role="slider"
          tabindex="0"
          aria-label="Szerokość paska bocznego"
          aria-orientation="horizontal"
          aria-valuemin={MIN}
          aria-valuemax={MAX}
          aria-valuenow={dragWidth ?? shell.sidebarWidth}
          onpointerdown={startResize}
          onkeydown={resizeKey}
        ></div>
      {/if}
    </div>
    {/if}
    <main class="main" class:strip data-nova="content">
      {#if strip}<CaptionStrip />{/if}
      <Notice />
      <ContentArea />
    </main>
  </div>
  <OverlayLayer />
{:else}
  <!-- Settings not loaded yet (or failed): keep the window movable and closable. -->
  <div class="boot">
    <span class="msg" data-tauri-drag-region>{shell.notice?.text ?? ""}</span>
    <CaptionButtons />
  </div>
{/if}

<style>
  .app {
    display: grid; height: 100vh;
    grid-template-columns: var(--sidebar-w) minmax(0, 1fr); grid-template-rows: minmax(0, 1fr);
  }
  .app.topBar { grid-template-rows: var(--header-h) minmax(0, 1fr); }
  .top { grid-column: 1 / -1; min-width: 0; }
  /* Tabs on top (D-035): the page column starts at the window edge, framed by the gap on both sides. */
  .app.tabs, .app.tabs.right { grid-template-columns: minmax(0, 1fr); }
  .app.tabs .main, .app.tabs.right .main { grid-column: 1; grid-row: 2; padding: 0 var(--gap) var(--gap) var(--gap); }
  /* The toolbar continues the active tab's colour, as in most browsers. */
  .app.tabs .top > :global(.topbar) { background: color-mix(in srgb, var(--surface) 88%, transparent); }
  /* Sidebar on the right (D-026): the page column comes first. */
  .app.right { grid-template-columns: minmax(0, 1fr) var(--sidebar-w); }
  .app.right .side { grid-column: 2; grid-row: -2; }
  .app.right .main { grid-column: 1; grid-row: -2; padding: var(--gap) 0 var(--gap) var(--gap); }
  .app.right .resize { right: auto; left: -3px; }
  .side { position: relative; min-width: 0; min-height: 0; }
  .side > :global(.sidebar), .top > :global(*) { zoom: var(--ui-zoom, 1); }
  .main { display: flex; flex-direction: column; min-width: 0; min-height: 0; padding: var(--gap) var(--gap) var(--gap) 0; }
  .main.strip, .topBar .main, .app.right .main.strip, .app.right.topBar .main { padding-top: 0; }
  .main > :global(.slot) { flex: 1; }
  /* Top bar at the bottom of the window (D-027). */
  .app.topBar.bottom { grid-template-rows: minmax(0, 1fr) var(--header-h); }
  .app.topBar.bottom .top { grid-row: 2; }
  .app.topBar.bottom .side, .app.topBar.bottom .main { grid-row: 1; }
  .app.topBar.bottom .main { padding-bottom: 0; }
  /* Focus mode (D-027): only the page and the caption strip. */
  .app.focus { grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); }
  .app.focus .main, .app.right.focus .main { grid-column: 1; grid-row: 1; padding: 0 var(--gap) var(--gap) var(--gap); }
  /* Hidden sidebar (D-029, D-033): the column is 0 wide and slides open beside the page, which moves over. A strip of
     window edge stays free beside the page to reach for it. Out: a short spring like Zen's; back: quicker, plain. */
  .app.autohide { transition: grid-template-columns 0.15s ease; }
  .app.autohide:has(.side.out) { transition: grid-template-columns 0.25s cubic-bezier(0.34, 1.2, 0.64, 1); }
  .app.autohide .main { padding-left: max(var(--gap), 6px); padding-right: max(var(--gap), 6px); }
  .app.autohide:has(.side.out):not(.right) .main { padding-left: 0; }
  .app.right.autohide:has(.side.out) .main { padding-right: 0; }
  .side.peek { overflow: hidden; }
  /* A fixed width is zoomed with the interface size: divide it so the zoomed sidebar fills exactly its column. */
  .side.peek > :global(.sidebar) { width: calc(var(--peek-w) / var(--ui-zoom, 1)); }
  :global(:root[data-animations="false"]) .app.autohide { transition: none; }
  .edge { position: fixed; z-index: 3; top: 0; bottom: 0; left: 0; width: max(var(--gap), 6px); border-radius: 0; cursor: default; }
  .edge:active { transform: none; }
  .app.right .edge { left: auto; right: 0; }
  .app.topBar:not(.bottom) .edge { top: var(--header-h); }
  .app.topBar.bottom .edge { bottom: var(--header-h); }
  .edge:hover { background: linear-gradient(to right, color-mix(in srgb, var(--accent) 30%, transparent), transparent); }
  .app.right .edge:hover { background: linear-gradient(to left, color-mix(in srgb, var(--accent) 30%, transparent), transparent); }
  .resize { position: absolute; top: 0; bottom: 0; right: -3px; width: 6px; cursor: col-resize; z-index: 2; }
  .resize:hover, .resize:focus-visible { background: color-mix(in srgb, var(--accent) 40%, transparent); outline: none; }
  .boot { height: 100vh; display: flex; align-items: flex-start; }
  .msg { flex: 1; align-self: stretch; padding-left: 12px; line-height: 32px; color: var(--muted); }
</style>
