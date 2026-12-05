<script lang="ts">
  // Everything drawn above the page (D-014). While an overlay is open the native page is hidden and its
  // snapshot is painted in its place, so HTML can cover it.
  import { shell } from "../shell.svelte";
  import CommandPalette from "./CommandPalette.svelte";
  import DownloadsPanel from "./DownloadsPanel.svelte";
  import ReaderView from "./ReaderView.svelte";
  import ExtensionConsent from "./ExtensionConsent.svelte";
  import ExtensionMenu from "./ExtensionMenu.svelte";
  import ExtensionsPanel from "./ExtensionsPanel.svelte";
  import BookmarksPanel from "./BookmarksPanel.svelte";
  import HistoryPanel from "./HistoryPanel.svelte";
  import ImportWizard from "./ImportWizard.svelte";
  import LoginPicker from "./LoginPicker.svelte";
  import PasswordsPanel from "./PasswordsPanel.svelte";
  import ShieldPopover from "./ShieldPopover.svelte";
  import SettingsPanel from "./SettingsPanel.svelte";
  import Suggestions from "./Suggestions.svelte";
  import TabMenu from "./TabMenu.svelte";
  import TabSearch from "./TabSearch.svelte";
  import VaultDialog from "./VaultDialog.svelte";
  import WorkspaceEditor from "./WorkspaceEditor.svelte";
  import CustomizePanel from "./CustomizePanel.svelte";
  import Sidebar from "./Sidebar.svelte";
  import AppMenu from "./AppMenu.svelte";
  import BookmarkFolderMenu from "./BookmarkFolderMenu.svelte";

  let leaveTimer = 0;
  // A layout change under an open overlay (a style picked in Dostosuj) moves the page: its snapshot follows (D-033).
  function placed(r: { x: number; y: number; width: number; height: number }) {
    const b = shell.snapshotBase;
    const c = shell.contentRect;
    if (!b.width || !b.height) return r;
    const sx = c.width / b.width;
    const sy = c.height / b.height;
    return { x: c.x + (r.x - b.x) * sx, y: c.y + (r.y - b.y) * sy, width: r.width * sx, height: r.height * sy };
  }
  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape" && shell.overlay && !e.defaultPrevented && !shell.recordingKeys) void shell.closeOverlay();
  }
  const modal = $derived(shell.overlay === "history" || shell.overlay === "bookmarks" || shell.overlay === "workspace" || shell.overlay === "import" || shell.overlay === "passwords" || shell.overlay === "vault" || shell.overlay === "extconsent" || shell.overlay === "extensions" || shell.overlay === "downloads");
</script>

<svelte:window onkeydown={keydown} />

{#each shell.snapshots as s, i (i)}
  {@const p = placed(s.rect)}
  <img
    class="snap"
    src={s.dataUrl}
    alt=""
    style:left="{p.x}px"
    style:top="{p.y}px"
    style:width="{p.width}px"
    style:height="{p.height}px"
  />
{/each}

{#if modal}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={() => shell.closeOverlay()}></div>
{/if}
{#if shell.overlay === "settings"}<SettingsPanel />
{:else if shell.overlay === "history"}<HistoryPanel />
{:else if shell.overlay === "downloads"}<DownloadsPanel />
{:else if shell.overlay === "reader"}<ReaderView />
{:else if shell.overlay === "bookmarks"}<BookmarksPanel />
{:else if shell.overlay === "menu"}<TabMenu />
{:else if shell.overlay === "suggest"}<Suggestions />
{:else if shell.overlay === "tabsearch"}<TabSearch />
{:else if shell.overlay === "workspace"}<WorkspaceEditor />
{:else if shell.overlay === "import"}<ImportWizard />
{:else if shell.overlay === "passwords"}<PasswordsPanel />
{:else if shell.overlay === "vault"}<VaultDialog />
{:else if shell.overlay === "logins"}<LoginPicker />
{:else if shell.overlay === "shield"}<ShieldPopover />
{:else if shell.overlay === "extmenu"}<ExtensionMenu />
{:else if shell.overlay === "extconsent"}<ExtensionConsent />
{:else if shell.overlay === "extensions"}<ExtensionsPanel />
{:else if shell.overlay === "palette"}<CommandPalette />
{:else if shell.overlay === "customize"}<CustomizePanel />
{:else if shell.overlay === "appmenu"}<AppMenu />
{:else if shell.overlay === "bmfolder"}<BookmarkFolderMenu />
{:else if shell.overlay === "flyout"}
  <!-- The whole sidebar above the page: from the collapsed rail (D-014) or the hidden sidebar (D-029). -->
  <div
    class="flyout"
    class:right={shell.sidebarRight}
    class:edge={shell.autoHide}
    class:below={shell.layout === "topBar" && !shell.barBottom && !shell.focusMode}
    style:width="{shell.sidebarWidth}px"
    role="dialog"
    aria-label="Pasek boczny"
    tabindex="-1"
    data-nova="flyout"
    onmouseenter={() => clearTimeout(leaveTimer)}
    onmouseleave={() => (leaveTimer = window.setTimeout(() => void shell.closeOverlay(), 260))}
  >
    <Sidebar floating />
  </div>
{/if}

<style>
  .snap {
    position: fixed; z-index: 40; pointer-events: none; border-radius: var(--page-radius); object-fit: cover; object-position: left top;
    transition: left calc(var(--dur) * 1.4) var(--ease), top calc(var(--dur) * 1.4) var(--ease), width calc(var(--dur) * 1.4) var(--ease), height calc(var(--dur) * 1.4) var(--ease);
  }
  .scrim { position: fixed; inset: 0; z-index: 41; background: var(--scrim); backdrop-filter: blur(2px); }
  .flyout {
    position: fixed; z-index: 42; top: 8px; bottom: 8px; left: calc(var(--rail) + 4px); max-width: calc(100vw - 80px);
    display: flex; flex-direction: column;
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    animation: fly calc(var(--dur) * 1.4) var(--ease);
  }
  .flyout.edge { left: 6px; }
  /* Under the top bar and bookmarks bar, like Zen's floating sidebar (D-031). */
  .flyout.below { top: calc(var(--header-h) + 2px); }
  .flyout.right { left: auto; right: calc(var(--rail) + 4px); animation-name: fly-left; }
  .flyout.right.edge { right: 6px; }
  .flyout > :global(.sidebar) { flex: 1; min-height: 0; }
  @keyframes fly { from { opacity: 0; transform: translateX(-14px) scale(0.985); } }
  @keyframes fly-left { from { opacity: 0; transform: translateX(14px) scale(0.985); } }
</style>
