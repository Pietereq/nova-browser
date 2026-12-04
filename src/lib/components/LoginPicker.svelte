<script lang="ts">
  // Saved logins for the current page, under the address bar (key icon, Ctrl+Shift+L). Nothing is filled
  // until the user picks a login (D-020).
  import * as api from "../api";
  import type { EntrySummary } from "../bindings/EntrySummary";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";
  import VaultGate from "./VaultGate.svelte";

  let items = $state<EntrySummary[] | null>(null);
  let error = $state("");
  let list: HTMLUListElement | undefined = $state();

  async function load() {
    try {
      items = await api.vaultMatches();
      requestAnimationFrame(() => list?.querySelector<HTMLButtonElement>("button")?.focus());
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }

  $effect(() => {
    if (shell.vault.unlocked && items === null) void load();
  });

  async function opened() {
    await shell.refreshVault();
  }

  async function fill(e: EntrySummary) {
    await shell.closeOverlay();
    try {
      const r = await api.vaultFill(e.id);
      if (r === "noFields") shell.notice = { kind: "info", text: "Na tej stronie nie ma pola logowania." };
      else if (r === "usernameOnly") shell.notice = { kind: "info", text: "Wpisano nazwę użytkownika. Hasło wpiszesz w następnym kroku logowania." };
    } catch (err) {
      const x = api.toApiError(err);
      shell.notice = { kind: "error", text: x.code === "blocked" ? "Strona zmieniła się przed wpisaniem. Nic nie wpisano." : x.message };
    }
  }

  const left = $derived(Math.max(8, Math.min(shell.loginsAnchor.x + shell.loginsAnchor.width - 320, window.innerWidth - 328)));
  const top = $derived(shell.loginsAnchor.height ? shell.loginsAnchor.y + 6 : 56);
</script>

<div class="pop" role="dialog" aria-label="Zapisane loginy dla tej strony" style:left="{left}px" style:top="{top}px">
  {#if !shell.vault.unlocked}
    <VaultGate ondone={opened} />
  {:else if error}
    <p class="err">{error}</p>
  {:else if items === null}
    <p class="hint">Wczytuję…</p>
  {:else}
    <h3>Loginy dla tej strony</h3>
    {#if items.length === 0}
      <p class="hint">Brak zapisanych loginów dla tej strony.</p>
    {:else}
      <ul bind:this={list}>
        {#each items as e (e.id)}
          <li>
            <button onclick={() => fill(e)} title="Wpisz na stronie">
              <Icon name="key" />
              <span class="t"><b>{e.username || "(bez nazwy użytkownika)"}</b><small>{e.site}</small></span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
  <footer>
    <button class="link" onclick={() => shell.switchOverlay("passwords")}>Zarządzaj hasłami</button>
  </footer>
</div>

<style>
  .pop {
    position: fixed; z-index: 42; width: 320px; max-height: calc(100vh - 80px); overflow: auto;
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    padding: 12px; animation: drop var(--dur) var(--ease);
  }
  h3 { font-size: 13px; font-weight: 600; margin: 0 0 6px; color: var(--muted); }
  ul { list-style: none; margin: 0; padding: 0; }
  li button { display: flex; align-items: center; gap: 10px; width: 100%; padding: 7px 8px; border-radius: 8px; text-align: left; }
  li button:hover, li button:focus-visible { background: var(--hover); outline: none; }
  .t { display: flex; flex-direction: column; min-width: 0; }
  .t b { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .t small { color: var(--muted); font-size: 12px; }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 0; }
  .err { color: var(--danger); font-size: 12px; }
  footer { border-top: 1px solid var(--line); margin-top: 10px; padding-top: 8px; display: flex; justify-content: flex-end; }
  .link { color: var(--muted); font-size: 12px; }
  .link:hover { color: var(--text); }
  @keyframes drop { from { opacity: 0; transform: translateY(-4px); } }
</style>
