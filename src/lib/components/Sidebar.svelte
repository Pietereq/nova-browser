<script lang="ts">
  import { shell } from "../shell.svelte";
  import AddressBar from "./AddressBar.svelte";
  import ExtensionStrip from "./ExtensionStrip.svelte";
  import CaptionButtons from "./CaptionButtons.svelte";
  import Icon from "./Icon.svelte";
  import NavButtons from "./NavButtons.svelte";
  import TabList from "./TabList.svelte";
  import WorkspaceBar from "./WorkspaceBar.svelte";

  // `floating`: the full sidebar shown above the page, from the collapsed rail or the hidden sidebar (D-029).
  let { floating = false }: { floating?: boolean } = $props();
  const vertical = $derived(shell.layout === "vertical");
  const compact = $derived(!floating && shell.collapsed);
  const capsHere = $derived(!floating && vertical && (shell.captionPlacement === "sidebar" || shell.sidebarRight));

  // Collapsed rail: hovering opens the full panel above the page (snapshot overlay, D-014).
  let hoverTimer = 0;
  function enter() {
    if (floating || !shell.collapsed || shell.overlay) return;
    clearTimeout(hoverTimer);
    hoverTimer = window.setTimeout(() => void shell.openOverlay("flyout"), 140);
  }
  function leave() {
    clearTimeout(hoverTimer);
  }
</script>

<aside class="sidebar" class:collapsed={compact} class:floating aria-label="Pasek boczny" data-nova="sidebar" onmouseenter={enter} onmouseleave={leave}>
  <!-- Blocks in the user's order (D-027); in the top-bar layout navigation and address live in the top bar. -->
  {#each shell.sidebarOrder as block (block)}
    {#if block === "navigation"}
      <div class="head" class:stack={compact}>
        {#if capsHere && shell.macCaptions}<CaptionButtons vertical={compact} />{/if}
        {#if vertical}<NavButtons showForward={!compact} />{/if}
        {#if !compact}<span class="drag" data-tauri-drag-region></span>{/if}
        {#if capsHere && !shell.macCaptions}<CaptionButtons vertical={compact} />{/if}
      </div>
    {:else if block === "address"}
      {#if vertical && !compact}<div data-nova="address"><AddressBar /></div>{/if}
    {:else if block === "tabs"}
      <div class="tabs">
        {#if !compact && (shell.show?.tabsLabel !== false || (vertical && shell.show?.extensions !== false))}
          <div class="label">{#if shell.show?.tabsLabel !== false}{vertical ? "Karty" : (shell.workspace?.name ?? "Karty")}{/if}{#if vertical && shell.show?.extensions !== false}<ExtensionStrip />{/if}</div>
        {/if}
        <TabList compact={compact} />
        <div class="spacer" data-tauri-drag-region></div>
      </div>
    {:else if block === "workspaces"}
      {#if shell.show?.workspaces !== false}<div data-nova="workspaces"><WorkspaceBar compact={compact} /></div>{/if}
    {:else}
      <div class="foot" class:stack={compact} data-nova="footer">
        <button class="profile" onclick={() => shell.openOverlay("settings")} aria-label="Profil i ustawienia" title={`Profil obszaru: ${shell.activeProfile?.name ?? "?"}`}>
          <span class="dot" style:background={shell.activeProfile?.color ?? "var(--accent)"}>{(shell.activeProfile?.name ?? "?")[0]}</span>
          {#if !compact}<span class="pname">{shell.activeProfile?.name ?? "Profil"}</span>{/if}
        </button>
        {#if shell.show?.history !== false}<button class="icon-btn" aria-label={`Historia${shell.keyHint("history")}`} title={`Historia${shell.keyHint("history")}`} onclick={() => shell.openOverlay("history")}><Icon name="clock" /></button>{/if}
        {#if shell.show?.downloads !== false || shell.activeDownloads.length}
        <button class="icon-btn dl" class:busy={shell.activeDownloads.length > 0} aria-label={`Pobrane${shell.keyHint("downloads")}${shell.activeDownloads.length ? `, trwa: ${shell.activeDownloads.length}` : ""}`} title={`Pobrane${shell.keyHint("downloads")}`} onclick={() => shell.openOverlay("downloads")}>
          <Icon name="download" />
          {#if shell.activeDownloads.length}
            <svg class="ring" viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="8.5" pathLength="100" stroke-dasharray={shell.downloadProgress === null ? "25 75" : `${Math.max(4, shell.downloadProgress * 100)} 100`} class:spin={shell.downloadProgress === null} /></svg>
          {/if}
        </button>
        {/if}
        {#if shell.show?.bookmarks !== false}<button class="icon-btn" aria-label="Zakładki" title="Zakładki" onclick={() => shell.openOverlay("bookmarks")}><Icon name="star" /></button>{/if}
        {#if shell.show?.passwords !== false}<button class="icon-btn" aria-label="Hasła" title="Hasła" onclick={() => shell.openOverlay("passwords")}><Icon name="key" /></button>{/if}
        <button class="icon-btn" aria-label="Dostosuj wygląd" title="Dostosuj wygląd" onclick={() => shell.openOverlay("customize")}><Icon name="brush" /></button>
        {#if shell.show?.settings !== false}<button class="icon-btn" aria-label="Ustawienia" title="Ustawienia" onclick={() => shell.openOverlay("settings")}><Icon name="settings" /></button>{/if}
        <button class="icon-btn" aria-label={shell.autoHide ? "Przypnij pasek boczny" : compact ? "Rozwiń pasek boczny" : "Zwiń pasek boczny"}
          title={shell.autoHide ? "Przypnij pasek boczny" : undefined}
          onclick={() => (shell.autoHide ? shell.pinSidebar() : shell.toggleSidebar())}>
          <Icon name="sidebar" />
        </button>
      </div>
    {/if}
  {/each}
</aside>

<style>
  .sidebar { display: flex; flex-direction: column; gap: 6px; padding: 8px 6px; min-width: 0; height: 100%; }
  .head { display: flex; align-items: center; gap: 2px; min-height: 32px; }
  .head.stack, .foot.stack { flex-direction: column; }
  .drag { flex: 1; align-self: stretch; }
  .label { color: var(--muted); font-size: 12px; padding: 6px 2px 0 8px; display: flex; align-items: center; justify-content: space-between; min-height: 32px; }
  .tabs { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 6px; }
  .spacer { flex: 1; min-height: 8px; }
  .foot { display: flex; align-items: center; gap: 0; flex-wrap: wrap; }
  .foot:not(.stack) .icon-btn { width: 28px; }
  .foot:not(.stack) .profile { min-width: 40px; }
  .dl { position: relative; }
  .dl.busy { color: var(--accent); }
  .ring { position: absolute; inset: 2px; width: calc(100% - 4px); height: calc(100% - 4px); rotate: -90deg; pointer-events: none; }
  .ring circle { fill: none; stroke: var(--accent); stroke-width: 1.6; stroke-linecap: round; transition: stroke-dasharray 0.3s; }
  .ring .spin { animation: ring-spin 1.2s linear infinite; transform-origin: center; }
  @keyframes ring-spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .ring .spin { animation: none; } }
  .profile { display: flex; align-items: center; gap: 8px; padding: 4px 8px; border-radius: 6px; flex: 1; min-width: 0; text-align: left; }
  .stack .profile { justify-content: center; padding: 6px 0; flex: none; }
  .profile:hover { background: var(--hover); }
  .pname { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .dot {
    width: 18px; height: 18px; border-radius: 50%; flex: none; display: grid; place-items: center;
    color: #fff; font-size: 10px; font-weight: 600;
  }
</style>
