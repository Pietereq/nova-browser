<script lang="ts">
  // Top bar (D-031, laid out like Zen): sidebar button, navigation, an address field across the whole width,
  // extensions, the "⋯" menu and the caption buttons. The bookmarks bar sits under it.
  import AddressBar from "./AddressBar.svelte";
  import BookmarksBar from "./BookmarksBar.svelte";
  import CaptionButtons from "./CaptionButtons.svelte";
  import DownloadButton from "./DownloadButton.svelte";
  import ExtensionStrip from "./ExtensionStrip.svelte";
  import Icon from "./Icon.svelte";
  import NavButtons from "./NavButtons.svelte";
  import { shell } from "../shell.svelte";

  /** False when the bar sits at the bottom: the caption buttons then stay in the strip above the page (D-027). */
  let { captions = true }: { captions?: boolean } = $props();
  const sideLabel = $derived(shell.autoHide ? "Pokaż pasek boczny" : "Ukryj pasek boczny");

  function rectOf(el: HTMLElement) {
    const r = el.getBoundingClientRect();
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }
</script>

<div class="topbar">
  {#if captions && shell.macCaptions}<CaptionButtons />{/if}
{#if !shell.tabsTop}
    <button class="icon-btn" data-nova="sidebar-toggle" aria-label={`${sideLabel}${shell.autoHide ? `, kart: ${shell.tabs.length}` : ""}`} title={`${sideLabel}${shell.autoHide ? ` (kart w obszarze: ${shell.tabs.length})` : ""}`} aria-pressed={!shell.autoHide} onclick={() => shell.toggleSidebarPinned()}>
    <Icon name="sidebar" />
    {#if shell.autoHide && shell.tabs.length > 1}<span class="count" aria-hidden="true">{shell.tabs.length > 99 ? "99+" : shell.tabs.length}</span>{/if}
  </button>
  {/if}
  <NavButtons />
  <div class="addr" data-nova="topbar-address"><AddressBar compact /></div>
  <span class="drag" data-tauri-drag-region></span>
  {#if shell.show?.downloads !== false && (shell.activeDownloads.length || shell.recentDownload)}<DownloadButton />{/if}
  {#if shell.show?.extensions !== false}<ExtensionStrip />{/if}
  <button
    class="icon-btn"
    class:on={shell.overlay === "appmenu"}
    data-nova="app-menu"
    aria-label="Menu"
    title="Menu"
    aria-haspopup="menu"
    aria-expanded={shell.overlay === "appmenu"}
    onclick={(e) => shell.openAppMenu(rectOf(e.currentTarget))}
  >
    <Icon name="more" />
  </button>
  {#if captions && !shell.macCaptions}<CaptionButtons />{/if}
</div>
{#if shell.show?.bookmarksBar !== false}<BookmarksBar />{/if}

<style>
  .topbar { display: flex; align-items: center; gap: 2px; height: var(--topbar-h); padding-left: 6px; min-width: 0; }
  .addr { flex: 1 1 auto; min-width: 160px; margin-left: 6px; }
  .drag { flex: 0 0 14px; align-self: stretch; }
  .on { color: var(--accent); }
  [data-nova="sidebar-toggle"] { position: relative; }
  /* Tabs in this workspace while the sidebar is hidden (D-032): nothing gets lost out of sight. */
  .count {
    position: absolute; right: 0; bottom: 1px; min-width: 14px; height: 13px; padding: 0 3px; border-radius: 7px;
    background: var(--surface); border: 1px solid var(--line); color: var(--text); font-size: 9px; font-weight: 700;
    line-height: 11px; font-variant-numeric: tabular-nums; pointer-events: none;
  }
</style>
