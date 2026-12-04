<script lang="ts">
  // Ad blocking for the current page (D-021): how many requests were blocked and a per-site switch. The count
  // lives in memory only; turning the site off stores just the site name in this profile's exceptions.
  import * as api from "../api";
  import type { AdblockStatus } from "../bindings/AdblockStatus";
  import type { PageBlock } from "../bindings/PageBlock";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  let page = $state<PageBlock | null>(null);
  let status = $state<AdblockStatus | null>(null);
  let error = $state("");
  let busy = $state(false);
  let first: HTMLButtonElement | undefined = $state();

  async function load() {
    try {
      [page, status] = await Promise.all([api.adblockPage(), api.adblockStatus()]);
      requestAnimationFrame(() => first?.focus());
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }
  $effect(() => {
    void shell.adblockTick;
    void load();
  });

  // Live count while the popover is open.
  const count = $derived(page && shell.blocked.tab === page.tab ? Math.max(shell.blocked.n, page.blocked) : (page?.blocked ?? 0));

  async function toggle() {
    if (!page) return;
    busy = true;
    await shell.setSiteBlocking(!page.allowed);
    busy = false;
  }

  async function openSettings() {
    shell.settingsFocus = "adblock";
    await shell.switchOverlay("settings");
  }

  const left = $derived(Math.max(8, Math.min(shell.loginsAnchor.x + shell.loginsAnchor.width - 300, window.innerWidth - 308)));
  const top = $derived(shell.loginsAnchor.height ? shell.loginsAnchor.y + 6 : 56);
</script>

<div class="pop" role="dialog" aria-label="Blokowanie reklam na tej stronie" style:left="{left}px" style:top="{top}px">
  {#if error}
    <p class="err">{error}</p>
  {:else if !page || !status}
    <p class="hint">Wczytuję…</p>
  {:else}
    <p class="site">{page.site || "Ta strona"}</p>
    {#if !status.enabled}
      <p class="state"><Icon name="shieldOff" />Blokowanie reklam jest wyłączone.</p>
    {:else if page.allowed}
      <p class="state"><Icon name="shieldOff" />Na tej stronie nic nie jest blokowane.</p>
    {:else}
      <p class="big"><b>{count}</b><span>{count === 1 ? "zablokowany element" : "zablokowanych elementów"} na tej stronie</span></p>
      {#if !status.ready}<p class="hint">{status.updating ? "Pobieram listy filtrów…" : "Listy filtrów nie są jeszcze pobrane."}</p>{/if}
    {/if}

    {#if status.enabled && page.site}
      <button bind:this={first} class="switch" role="switch" aria-checked={!page.allowed} disabled={busy} onclick={toggle}>
        <span class="lbl">Blokuj na tej stronie</span>
        <span class="track" aria-hidden="true"><span class="knob"></span></span>
      </button>
      <p class="hint">Zmiana odświeży stronę.</p>
    {/if}
  {/if}
  <footer>
    <button class="link" onclick={openSettings}>Ustawienia blokowania</button>
  </footer>
</div>

<style>
  .pop {
    position: fixed; z-index: 42; width: 300px; background: var(--chrome); border: 1px solid var(--line);
    border-radius: var(--radius-panel); box-shadow: var(--shadow); padding: 12px 14px; animation: drop var(--dur) var(--ease);
  }
  .site { margin: 0 0 8px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .big { display: flex; align-items: baseline; gap: 8px; margin: 0 0 10px; }
  .big b { font-size: 28px; font-weight: 600; font-variant-numeric: tabular-nums; line-height: 1; }
  .big span { color: var(--muted); font-size: 12px; }
  .state { display: flex; align-items: center; gap: 8px; margin: 0 0 10px; color: var(--muted); font-size: 13px; }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 0; }
  .err { color: var(--danger); font-size: 12px; }
  .switch { display: flex; align-items: center; justify-content: space-between; width: 100%; padding: 6px 0; }
  .switch:disabled { opacity: 0.5; cursor: default; }
  .track { width: 34px; height: 20px; border-radius: 10px; background: var(--field); box-shadow: inset 0 0 0 1px var(--line); position: relative; transition: background var(--dur) var(--ease); }
  .knob { position: absolute; top: 3px; left: 3px; width: 14px; height: 14px; border-radius: 50%; background: var(--muted); transition: transform var(--dur) var(--ease), background var(--dur) var(--ease); }
  .switch[aria-checked="true"] .track { background: var(--accent); box-shadow: none; }
  .switch[aria-checked="true"] .knob { transform: translateX(14px); background: var(--accent-ink); }
  .switch:focus-visible .track { outline: 2px solid var(--accent); outline-offset: 2px; }
  footer { border-top: 1px solid var(--line); margin-top: 10px; padding-top: 8px; display: flex; justify-content: flex-end; }
  .link { color: var(--muted); font-size: 12px; }
  .link:hover { color: var(--text); }
  @keyframes drop { from { opacity: 0; transform: translateY(-4px); } }
</style>
