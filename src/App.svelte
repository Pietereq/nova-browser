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
    root.dataset.tabDensity = a?.tabDensity ?? "comfortable";
    root.dataset.tabStyle = a?.tabStyle ?? "filled";
    // Customization (D-026): corners, interface font and text size, tab close buttons.
    root.dataset.corners = a?.corners ?? "normal";
    root.dataset.font = a?.font ?? "system";
    root.dataset.textSize = a?.textSize ?? "normal";
    root.dataset.closeButton = a?.closeButton ?? "hover";
    root.style.setProperty("--tint", `${a?.tint ?? 45}%`);
    if (shell.palette) for (const [k, v] of Object.entries(cssVars(shell.theme, shell.palette))) root.style.setProperty(k, v);
  });

  // With the sidebar on the right the caption buttons always sit in it, i.e. in the window's top-right corner.
  const strip = $derived(shell.layout === "vertical" && shell.captionPlacement === "abovePage" && !shell.sidebarRight);

  // Sidebar resize: live width while dragging, persisted once on release.
  let dragWidth = $state<number | null>(null);
  const width = $derived(shell.collapsed ? "var(--rail)" : `${dragWidth ?? shell.sidebarWidth}px`);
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
  <div class="app {shell.layout}" class:right={shell.sidebarRight} style:--sidebar-w={width}>
    {#if shell.layout === "topBar"}<header class="top"><TopBar /></header>{/if}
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
    <main class="main" class:strip>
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
  .app.topBar { grid-template-rows: var(--topbar-h) minmax(0, 1fr); }
  .top { grid-column: 1 / -1; min-width: 0; }
  /* Sidebar on the right (D-026): the page column comes first. */
  .app.right { grid-template-columns: minmax(0, 1fr) var(--sidebar-w); }
  .app.right .side { grid-column: 2; grid-row: -2; }
  .app.right .main { grid-column: 1; grid-row: -2; padding: 8px 0 8px 8px; }
  .app.right .resize { right: auto; left: -3px; }
  .side { position: relative; min-width: 0; min-height: 0; }
  .side > :global(.sidebar), .top > :global(*) { zoom: var(--ui-zoom, 1); }
  .main { display: flex; flex-direction: column; min-width: 0; min-height: 0; padding: 8px 8px 8px 0; }
  .main.strip, .topBar .main, .app.right .main.strip, .app.right.topBar .main { padding-top: 0; }
  .main > :global(.slot) { flex: 1; }
  .resize { position: absolute; top: 0; bottom: 0; right: -3px; width: 6px; cursor: col-resize; z-index: 2; }
  .resize:hover, .resize:focus-visible { background: color-mix(in srgb, var(--accent) 40%, transparent); outline: none; }
  .boot { height: 100vh; display: flex; align-items: flex-start; }
  .msg { flex: 1; align-self: stretch; padding-left: 12px; line-height: 32px; color: var(--muted); }
</style>
