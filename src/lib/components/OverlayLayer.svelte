<script lang="ts">
  // Everything drawn above the page (D-014). While an overlay is open the native page is hidden and its
  // snapshot is painted in its place, so HTML can cover it.
  import { shell } from "../shell.svelte";
  import AddressBar from "./AddressBar.svelte";
  import CommandPalette from "./CommandPalette.svelte";
  import DownloadsPanel from "./DownloadsPanel.svelte";
  import ReaderView from "./ReaderView.svelte";
  import ExtensionConsent from "./ExtensionConsent.svelte";
  import ExtensionMenu from "./ExtensionMenu.svelte";
  import ExtensionsPanel from "./ExtensionsPanel.svelte";
  import ExtensionStrip from "./ExtensionStrip.svelte";
  import BookmarksPanel from "./BookmarksPanel.svelte";
  import HistoryPanel from "./HistoryPanel.svelte";
  import ImportWizard from "./ImportWizard.svelte";
  import LoginPicker from "./LoginPicker.svelte";
  import PasswordsPanel from "./PasswordsPanel.svelte";
  import ShieldPopover from "./ShieldPopover.svelte";
  import SettingsPanel from "./SettingsPanel.svelte";
  import Suggestions from "./Suggestions.svelte";
  import TabList from "./TabList.svelte";
  import TabMenu from "./TabMenu.svelte";
  import TabSearch from "./TabSearch.svelte";
  import VaultDialog from "./VaultDialog.svelte";
  import WorkspaceEditor from "./WorkspaceEditor.svelte";
  import CustomizePanel from "./CustomizePanel.svelte";

  let leaveTimer = 0;
  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape" && shell.overlay && !e.defaultPrevented && !shell.recordingKeys) void shell.closeOverlay();
  }
  const modal = $derived(shell.overlay === "settings" || shell.overlay === "history" || shell.overlay === "bookmarks" || shell.overlay === "workspace" || shell.overlay === "import" || shell.overlay === "passwords" || shell.overlay === "vault" || shell.overlay === "extconsent" || shell.overlay === "extensions" || shell.overlay === "downloads");
</script>

<svelte:window onkeydown={keydown} />

{#each shell.snapshots as s, i (i)}
  <img
    class="snap"
    src={s.dataUrl}
    alt=""
    style:left="{s.rect.x}px"
    style:top="{s.rect.y}px"
    style:width="{s.rect.width}px"
    style:height="{s.rect.height}px"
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
{:else if shell.overlay === "flyout"}
  <div
    class="flyout"
    role="dialog"
    aria-label="Pasek boczny"
    tabindex="-1"
    onmouseenter={() => clearTimeout(leaveTimer)}
    onmouseleave={() => (leaveTimer = window.setTimeout(() => void shell.closeOverlay(), 220))}
  >
    <AddressBar />
    <div class="label">Karty<ExtensionStrip /></div>
    <TabList />
  </div>
{/if}

<style>
  .snap { position: fixed; z-index: 40; pointer-events: none; }
  .scrim { position: fixed; inset: 0; z-index: 41; background: var(--scrim); backdrop-filter: blur(2px); }
  .flyout {
    position: fixed; z-index: 42; top: 8px; bottom: 8px; left: calc(var(--rail) + 4px); width: 280px;
    display: flex; flex-direction: column; gap: 6px; padding: 8px 6px;
    background: var(--chrome); border: 1px solid var(--line); border-radius: 10px; box-shadow: var(--shadow);
    animation: fly var(--dur) var(--ease);
  }
  .label { color: var(--muted); font-size: 12px; padding: 6px 2px 0 8px; display: flex; align-items: center; justify-content: space-between; min-height: 32px; }
  @keyframes fly { from { opacity: 0; transform: translateX(-6px); } }
</style>
