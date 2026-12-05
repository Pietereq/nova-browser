<script lang="ts">
  // Settings tab "Inne" (D-030): updates, the data folder and about.
  import * as api from "../api";
  import { shell } from "../shell.svelte";

  const REPO = "https://github.com/Pietereq/nova-browser";
  let checking = $state(false);
  let installing = $state(false);
  const u = $derived(shell.update);

  $effect(() => {
    if (!shell.update) api.updateStatus().then((s) => (shell.update = s)).catch(() => {});
  });

  async function checkNow() {
    checking = true;
    try {
      shell.update = await api.updateCheck();
    } catch (e) {
      shell.showError(e);
    } finally {
      checking = false;
    }
  }

  /** Downloads, checks and runs the new version's installer; NOVA closes and starts again after it (D-034). */
  async function installNow() {
    installing = true;
    try {
      await api.updateInstall();
    } catch (e) {
      shell.showError(e);
      installing = false;
    }
  }

  /** Opens a page in a new tab and closes Settings so it is visible. */
  function open(url: string | null | undefined) {
    if (!url) return;
    shell.closeOverlay();
    shell.openInNewTab(url, false);
  }

  function when(secs: number | null | undefined): string {
    if (!secs) return "jeszcze nie";
    return new Date(secs * 1000).toLocaleString("pl", { dateStyle: "medium", timeStyle: "short" });
  }
</script>

<section id="settings-updates">
  <h3>Aktualizacje</h3>
  <label class="field">
    <span>Sprawdzaj codziennie, czy jest nowa wersja</span>
    <input
      type="checkbox"
      checked={shell.settings?.updates.check ?? true}
      onchange={(e) => shell.updateSettings({ updates: { check: e.currentTarget.checked } })}
    />
  </label>
  <p class="hint">NOVA pyta GitHub o najnowsze wydanie, raz na dobę. Nic o Tobie nie wysyła. „Zaktualizuj teraz” pobiera nową wersję, sprawdza jej sumę kontrolną i instaluje ją; NOVA zamknie się na chwilę i uruchomi ponownie z Twoimi kartami. Dane zostają.</p>
  <div class="status" role="status">
    {#if u?.newer}
      <strong>Dostępna jest NOVA {u.latest}</strong> (masz {u.current}).
    {:else if u?.error}
      Nie udało się sprawdzić: {u.error}
    {:else if u?.latest}
      Masz najnowszą wersję ({u.current}).
    {:else}
      Wersja {u?.current ?? shell.info?.version}.
    {/if}
    <small>Ostatnio sprawdzono: {when(u?.checkedAt)}</small>
  </div>
  <div class="row">
    <button class="imp" onclick={checkNow} disabled={checking}>{checking ? "Sprawdzam…" : "Sprawdź teraz"}</button>
    {#if u?.newer}
      {#if u.installerUrl}
        <button class="imp primary" data-nova="update-install" onclick={installNow} disabled={installing}>
          {installing ? "Pobieram i sprawdzam…" : `Zaktualizuj teraz do ${u.latest}`}
        </button>
      {:else if u.pageUrl}
        <button class="imp primary" onclick={() => open(u.pageUrl)}>Pobierz ze strony wydania</button>
      {/if}
      {#if u.pageUrl}<button class="imp" onclick={() => open(u.pageUrl)}>Co nowego</button>{/if}
    {/if}
  </div>
</section>

<section>
  <h3>Dane</h3>
  <p class="hint">Profile, historia, zakładki, sejf haseł i ustawienia leżą w jednym folderze: {shell.info?.dataDir}</p>
  <button class="imp" onclick={() => api.openDataFolder().catch((e) => shell.showError(e))}>Otwórz folder danych</button>
</section>

<section>
  <h3>O aplikacji</h3>
  <div class="brand">
    <img src="/logo.png" alt="" width="40" height="40" />
    <p class="about">NOVA {shell.info?.version} · WebView2 {shell.info?.webview2Version}</p>
  </div>
  <div class="row">
    <button class="imp" onclick={() => open(`${REPO}/blob/main/docs/CHANGELOG.md`)}>Lista zmian</button>
    <button class="imp" onclick={() => open(`${REPO}/issues`)}>Zgłoś problem</button>
    <button class="imp" onclick={() => open(REPO)}>Kod źródłowy</button>
  </div>
</section>

<style>
  h3 { font-size: 14px; font-weight: 600; margin: 18px 0 8px; }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 0 10px; word-break: break-word; }
  .field { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 34px; }
  .status { display: flex; flex-direction: column; gap: 2px; font-size: 13px; margin: 6px 0 10px; }
  .status small { color: var(--muted); font-size: 12px; }
  .row { display: flex; gap: 6px; flex-wrap: wrap; }
  .imp { padding: 6px 12px; border-radius: 8px; border: 1px solid var(--line); }
  .imp:hover { background: var(--hover); }
  .imp:disabled { opacity: 0.5; cursor: default; }
  .primary { background: var(--accent); color: var(--accent-ink); border-color: transparent; font-weight: 600; }
  .brand { display: flex; align-items: center; gap: 12px; }
  .brand img { border-radius: 10px; flex: none; }
  .about { color: var(--muted); font-size: 12px; line-height: 1.6; }
</style>
