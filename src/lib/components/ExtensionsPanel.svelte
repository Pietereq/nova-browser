<script lang="ts">
  // Extensions of the active profile (D-022): add from a store link, a .crx file or a folder; turn on and off,
  // pin, remove, accept updates that ask for more, check for updates.
  import * as api from "../api";
  import type { ExtensionView } from "../bindings/ExtensionView";
  import { PERMISSIONS, SOURCES, sortPermissions } from "../extensions";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  let link = $state("");
  let error = $state("");
  let info = $state("");
  let busy = $state<string | null>(null);
  let confirmRemove = $state<string | null>(null);
  let first: HTMLButtonElement | undefined = $state();
  $effect(() => first?.focus());

  const profile = $derived(shell.activeProfile);

  async function run(key: string, f: () => Promise<string | null | void>) {
    busy = key;
    error = "";
    info = "";
    try {
      error = (await f()) ?? "";
    } catch (e) {
      error = api.toApiError(e).message;
    }
    busy = null;
  }

  const addLink = (e: SubmitEvent) => {
    e.preventDefault();
    return run("link", () => shell.prepareStoreLink(link.trim()));
  };
  const addFile = () => run("file", () => shell.prepareInstall((p) => api.extPrepareFile(p)));
  const addFolder = () => run("folder", () => shell.prepareInstall((p) => api.extPrepareFolder(p)));

  const setEnabled = (x: ExtensionView, on: boolean) =>
    run(x.id, async () => {
      if (profile) await api.extSetEnabled(profile.id, x.id, on);
    });
  const remove = (x: ExtensionView) =>
    run(x.id, async () => {
      confirmRemove = null;
      if (profile) await api.extRemove(profile.id, x.id);
      info = `Usunięto „${x.name}”.`;
    });
  const acceptUpdate = (x: ExtensionView) =>
    run(x.id, async () => {
      if (!profile) return;
      const v = await api.extAcceptUpdate(profile.id, x.id);
      info = `Zaktualizowano „${v.name}” do ${v.version}.`;
    });
  const checkUpdates = () =>
    run("updates", async () => {
      const r = await api.extUpdateNow();
      const parts = [`Sprawdzono: ${r.checked}`];
      parts.push(r.updated.length ? `zaktualizowano: ${r.updated.join(", ")}` : "brak nowych wersji");
      if (r.waitingForConsent.length) parts.push(`czeka na zgodę: ${r.waitingForConsent.join(", ")}`);
      info = parts.join(" · ");
      if (r.errors.length) return `Nie udało się sprawdzić: ${r.errors.join("; ")}`;
    });
</script>

<div class="panel" role="dialog" aria-modal="true" aria-labelledby="ext-title">
  <header>
    <h2 id="ext-title">Rozszerzenia</h2>
    <button bind:this={first} class="icon-btn" aria-label="Zamknij" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
  </header>
  <p class="hint">Rozszerzenia działają w profilu „{profile?.name ?? "?"}” i we wszystkich jego obszarach roboczych. Okna prywatne ich nie mają.</p>

  <section>
    <h3>Dodaj</h3>
    <form class="add" onsubmit={addLink}>
      <input bind:value={link} placeholder="Link do Chrome Web Store lub Edge Add-ons" aria-label="Link do rozszerzenia w sklepie" spellcheck="false" />
      <button type="submit" class="btn primary" disabled={!link.trim() || busy !== null}>{busy === "link" ? "Pobieram…" : "Dodaj"}</button>
    </form>
    <div class="more">
      <button class="btn" disabled={busy !== null} onclick={addFile}>Z pliku .crx…</button>
      <button class="btn" disabled={busy !== null} onclick={addFolder}>Z folderu (dla twórców)…</button>
    </div>
    <p class="hint">Przed instalacją zobaczysz, o jakie uprawnienia prosi rozszerzenie. Pakiety są sprawdzane podpisem.</p>
  </section>

  <section>
    <h3>Zainstalowane{shell.extensions.length ? ` (${shell.extensions.length})` : ""}</h3>
    {#if shell.extensions.length === 0}
      <p class="hint">Brak rozszerzeń w tym profilu.</p>
    {:else}
      <ul class="list">
        {#each shell.extensions as x (x.id)}
          <li class:off={!x.enabled}>
            <div class="row">
              {#if x.icon}<img class="logo" src={x.icon} alt="" />{:else}<span class="logo ph"><Icon name="puzzle" /></span>{/if}
              <div class="who">
                <span class="name">{x.name}</span>
                <span class="meta">{x.version} · {SOURCES[x.source]}</span>
              </div>
              <button
                class="icon-btn"
                class:on={x.pinned}
                aria-pressed={x.pinned}
                aria-label={x.pinned ? `Odepnij ${x.name}` : `Przypnij ${x.name} do paska adresu`}
                title={x.pinned ? "Odepnij od paska adresu" : "Przypnij do paska adresu"}
                disabled={x.broken}
                onclick={() => shell.setExtPinned(x.id, !x.pinned)}><Icon name="pin" /></button
              >
              <button
                class="switch"
                role="switch"
                aria-checked={x.enabled}
                aria-label={`${x.name}: włączone`}
                disabled={busy !== null || x.broken}
                onclick={() => setEnabled(x, !x.enabled)}
              ><span class="track" aria-hidden="true"><span class="knob"></span></span></button>
              <button class="icon-btn" aria-label={`Usuń ${x.name}`} title="Usuń" disabled={busy !== null} onclick={() => (confirmRemove = x.id)}><Icon name="trash" /></button>
            </div>
            {#if x.broken}
              <p class="warn">Rozszerzenie jest niekompletne (brak plików lub wpisu). Usuń je i dodaj ponownie.</p>
            {/if}
            {#if confirmRemove === x.id}
              <div class="confirm">
                <span>Usunąć „{x.name}” razem z jego danymi?</span>
                <button class="btn" onclick={() => (confirmRemove = null)}>Anuluj</button>
                <button class="btn danger" onclick={() => remove(x)}>Usuń</button>
              </div>
            {/if}
            {#if x.pendingUpdate}
              <div class="update">
                <p>Wersja {x.pendingUpdate.version} prosi o nowe uprawnienia:</p>
                <ul>{#each x.pendingUpdate.added as perm (perm)}<li>{PERMISSIONS[perm].label}</li>{/each}</ul>
                <button class="btn primary" disabled={busy !== null} onclick={() => acceptUpdate(x)}>Zgadzam się, zaktualizuj</button>
              </div>
            {/if}
            {#if x.permissions.length}
              <details>
                <summary>Uprawnienia</summary>
                <ul class="perms">
                  {#each sortPermissions(x.permissions) as perm (perm)}<li class:risky={PERMISSIONS[perm].risky}>{PERMISSIONS[perm].label}</li>{/each}
                </ul>
                {#if x.sites.length}<p class="meta">Strony: {x.sites.join(", ")}</p>{/if}
              </details>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <section>
    <h3>Aktualizacje</h3>
    <p class="hint">Rozszerzenia ze sklepów są sprawdzane raz na dobę. Aktualizacja, która prosi o więcej uprawnień, czeka na Twoją zgodę.</p>
    <button class="btn" disabled={busy !== null} onclick={checkUpdates}>{busy === "updates" ? "Sprawdzam…" : "Sprawdź teraz"}</button>
    <p class="hint">Ograniczenie: okienko rozszerzenia nie widzi aktywnej karty, więc działania „na tej stronie” uruchamiane z okienka mogą nie działać. Skrypty rozszerzeń na stronach działają normalnie.</p>
  </section>

  {#if error}<p class="err" role="alert">{error}</p>{/if}
  {#if info}<p class="ok" role="status">{info}</p>{/if}
</div>

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(600px, calc(100vw - 32px));
    max-height: calc(100vh - 48px); overflow: auto; background: var(--chrome); border: 1px solid var(--line);
    border-radius: var(--radius-panel); box-shadow: var(--shadow); padding: 8px 20px 18px; user-select: text;
  }
  header { display: flex; align-items: center; justify-content: space-between; }
  h2 { font-size: 18px; font-weight: 600; margin: 8px 0; }
  h3 { font-size: 14px; font-weight: 600; margin: 18px 0 8px; }
  .hint { color: var(--muted); font-size: 12px; margin: 6px 0; }
  .add { display: flex; gap: 6px; }
  .add input { flex: 1; min-width: 0; background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 6px 10px; }
  .more { display: flex; gap: 6px; margin-top: 6px; flex-wrap: wrap; }
  .btn { padding: 6px 12px; border-radius: 8px; border: 1px solid var(--line); }
  .btn:hover:not(:disabled) { background: var(--hover); }
  .btn.primary { background: var(--accent); color: var(--accent-ink); border-color: transparent; font-weight: 600; }
  .btn.primary:hover:not(:disabled) { background: var(--accent); filter: brightness(1.08); }
  .btn.danger { color: var(--danger); }
  .btn:disabled { opacity: 0.45; cursor: default; }
  .list { list-style: none; margin: 0; padding: 0; }
  .list > li { padding: 8px 0; border-top: 1px solid var(--line); }
  .list > li:first-child { border-top: 0; }
  .row { display: flex; align-items: center; gap: 8px; }
  .off .logo, .off .name { opacity: 0.5; }
  .logo { width: 28px; height: 28px; object-fit: contain; flex: none; }
  .ph { display: grid; place-items: center; border-radius: 8px; background: var(--field); color: var(--muted); }
  .who { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { color: var(--muted); font-size: 12px; overflow-wrap: anywhere; }
  .icon-btn.on { color: var(--accent); }
  .switch { padding: 4px; }
  .switch:disabled { opacity: 0.45; cursor: default; }
  .track { display: block; width: 34px; height: 20px; border-radius: 10px; background: var(--field); box-shadow: inset 0 0 0 1px var(--line); position: relative; transition: background var(--dur) var(--ease); }
  .knob { position: absolute; top: 3px; left: 3px; width: 14px; height: 14px; border-radius: 50%; background: var(--muted); transition: transform var(--dur) var(--ease), background var(--dur) var(--ease); }
  .switch[aria-checked="true"] .track { background: var(--accent); box-shadow: none; }
  .switch[aria-checked="true"] .knob { transform: translateX(14px); background: var(--accent-ink); }
  .switch:focus-visible .track { outline: 2px solid var(--accent); outline-offset: 2px; }
  .confirm { display: flex; align-items: center; gap: 6px; margin: 8px 0 0 36px; font-size: 13px; flex-wrap: wrap; }
  .confirm span { flex: 1; min-width: 160px; }
  .update { margin: 8px 0 0 36px; padding: 8px 10px; border-radius: 8px; background: var(--field); font-size: 13px; }
  .update p { margin: 0 0 4px; }
  .update ul { margin: 0 0 8px; padding-left: 18px; color: var(--muted); }
  .warn { margin: 6px 0 0 36px; color: var(--danger); font-size: 12px; }
  details { margin: 6px 0 0 36px; font-size: 12px; }
  summary { color: var(--muted); cursor: pointer; }
  .perms { margin: 4px 0; padding-left: 18px; color: var(--muted); }
  .perms .risky { color: var(--text); }
  .err { color: var(--danger); font-size: 12px; margin: 12px 0 0; }
  .ok { color: var(--muted); font-size: 12px; margin: 12px 0 0; }
</style>
