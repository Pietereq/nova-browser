<script lang="ts">
  // Consent before an extension is installed (D-022): what it is, where it comes from and what it may do.
  import { PERMISSIONS, SOURCES, sortPermissions } from "../extensions";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  let busy = $state(false);
  let error = $state("");
  let cancel: HTMLButtonElement | undefined = $state();
  $effect(() => cancel?.focus());

  const p = $derived(shell.pendingInstall);
  const m = $derived(p?.manifest);
  const perms = $derived(m ? sortPermissions(m.permissions) : []);
  const allSites = $derived(m?.permissions.includes("allSites") ?? false);

  async function answer(accept: boolean) {
    busy = true;
    error = (await shell.confirmInstall(accept)) ?? "";
    busy = false;
  }
</script>

{#if p && m}
  <div class="panel" role="dialog" aria-modal="true" aria-labelledby="consent-title">
    <header>
      {#if p.icon}<img class="logo" src={p.icon} alt="" />{:else}<span class="logo ph"><Icon name="puzzle" /></span>{/if}
      <div class="who">
        <h2 id="consent-title">{p.replaces ? "Zaktualizować" : "Dodać"} „{m.name}”?</h2>
        <p class="meta">Wersja {m.version} · {SOURCES[p.source]}</p>
      </div>
    </header>

    {#if m.description}<p class="desc">{m.description}</p>{/if}

    {#if p.replaces}
      <p class="note"><Icon name="info" />Zastąpi zainstalowaną wersję {p.replaces}. Dane rozszerzenia zostaną zachowane.</p>
    {/if}

    <h3>To rozszerzenie będzie mogło:</h3>
    {#if perms.length === 0}
      <p class="hint">Nie prosi o żadne szczególne uprawnienia.</p>
    {:else}
      <ul>
        {#each perms as perm (perm)}
          <li class:risky={PERMISSIONS[perm].risky}>
            <Icon name={PERMISSIONS[perm].risky ? "warning" : "info"} /><span>{PERMISSIONS[perm].label}</span>
          </li>
        {/each}
      </ul>
      {#if m.sites.length && !allSites}
        <p class="sites">Strony: {m.sites.slice(0, 6).join(", ")}{m.sites.length > 6 ? ` i ${m.sites.length - 6} innych` : ""}</p>
      {/if}
      {#if m.otherPermissions.length}
        <p class="sites">Pozostałe: {m.otherPermissions.join(", ")}</p>
      {/if}
    {/if}

    {#if allSites}
      <p class="warn"><Icon name="warning" />Rozszerzenie zobaczy i może zmienić wszystko na każdej stronie, którą otworzysz w tym profilu, także hasła wpisywane w formularzach. Dodaj je tylko, jeśli ufasz wydawcy.</p>
    {/if}
    {#if p.isAdBlocker}
      <p class="note"><Icon name="shield" />NOVA ma własne blokowanie reklam. Dwa blokery naraz mogą psuć strony; możesz wyłączyć blokowanie NOVA dla wybranych stron.</p>
    {/if}
    {#if p.source === "crx" || p.source === "folder"}
      <p class="note"><Icon name="info" />Spoza sklepu: NOVA nie będzie go aktualizować.</p>
    {/if}

    {#if error}<p class="err">{error}</p>{/if}
    <footer>
      <button bind:this={cancel} class="btn" disabled={busy} onclick={() => answer(false)}>Anuluj</button>
      <button class="btn primary" disabled={busy} onclick={() => answer(true)}>
        {busy ? "Instaluję…" : p.replaces ? "Zaktualizuj" : "Dodaj rozszerzenie"}
      </button>
    </footer>
  </div>
{/if}

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(440px, calc(100vw - 32px));
    max-height: calc(100vh - 48px); overflow: auto; background: var(--chrome); border: 1px solid var(--line);
    border-radius: var(--radius-panel); box-shadow: var(--shadow); padding: 18px 20px; user-select: text;
  }
  header { display: flex; gap: 12px; align-items: center; }
  .logo { width: 40px; height: 40px; object-fit: contain; flex: none; }
  .ph { display: grid; place-items: center; border-radius: 10px; background: var(--field); color: var(--muted); }
  .who { min-width: 0; }
  h2 { font-size: 16px; font-weight: 600; margin: 0; overflow-wrap: anywhere; }
  .meta { color: var(--muted); font-size: 12px; margin: 2px 0 0; }
  .desc { font-size: 13px; margin: 12px 0 0; color: var(--text); overflow-wrap: anywhere; }
  h3 { font-size: 13px; font-weight: 600; margin: 16px 0 6px; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
  li { display: flex; gap: 8px; align-items: flex-start; font-size: 13px; color: var(--muted); }
  li.risky { color: var(--text); }
  li.risky :global(svg) { color: var(--danger); }
  .sites { color: var(--muted); font-size: 12px; margin: 6px 0 0; overflow-wrap: anywhere; }
  .warn, .note { display: flex; gap: 8px; align-items: flex-start; font-size: 12px; margin: 12px 0 0; padding: 8px 10px; border-radius: 8px; }
  .warn { background: color-mix(in srgb, var(--danger) 14%, transparent); color: var(--text); }
  .note { background: var(--field); color: var(--muted); }
  .warn :global(svg), .note :global(svg) { flex: none; margin-top: 1px; }
  .hint { color: var(--muted); font-size: 12px; margin: 0; }
  .err { color: var(--danger); font-size: 12px; margin: 10px 0 0; }
  footer { display: flex; justify-content: flex-end; gap: 8px; margin-top: 18px; }
  .btn { padding: 7px 14px; border-radius: 8px; border: 1px solid var(--line); }
  .btn:hover:not(:disabled) { background: var(--hover); }
  .btn.primary { background: var(--accent); color: var(--accent-ink); border-color: transparent; font-weight: 600; }
  .btn.primary:hover:not(:disabled) { background: var(--accent); filter: brightness(1.08); }
  .btn:disabled { opacity: 0.5; cursor: default; }
</style>
