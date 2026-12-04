<script lang="ts">
  // Create, unlock or recover the password vault (D-020). Used by the vault dialog, the passwords panel and
  // the login list. Calls `ondone` once the vault is open.
  import * as api from "../api";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  let { ondone }: { ondone: () => unknown } = $props();

  type Step = "create" | "recoveryKey" | "unlock" | "recover";
  let step = $state<Step>(shell.vault.exists ? "unlock" : "create");
  let password = $state("");
  let confirm = $state("");
  let recoveryInput = $state("");
  let recoveryKey = $state("");
  let keySaved = $state(false);
  let error = $state("");
  let busy = $state(false);
  let wait = $state(shell.vault.waitSeconds);
  let field: HTMLInputElement | undefined = $state();

  $effect(() => {
    void step;
    field?.focus();
  });

  // Countdown after repeated wrong passwords.
  $effect(() => {
    if (wait <= 0) return;
    const t = setInterval(() => (wait = Math.max(0, wait - 1)), 1000);
    return () => clearInterval(t);
  });

  function message(e: unknown): string {
    const err = api.toApiError(e);
    if (err.code === "denied") return step === "recover" ? "Nieprawidłowy klucz odzyskiwania." : "Nieprawidłowe hasło główne.";
    if (err.code === "rateLimited") return "Zbyt wiele nieudanych prób. Poczekaj chwilę.";
    if (err.code === "validation" && err.field === "password") return "Hasło główne musi mieć co najmniej 8 znaków.";
    if (err.code === "validation") return "Klucz odzyskiwania ma 13 grup po 4 znaki.";
    return err.message;
  }

  async function run(f: () => Promise<void>) {
    busy = true;
    error = "";
    try {
      await f();
    } catch (e) {
      error = message(e);
      const s = await shell.refreshVault();
      wait = s.waitSeconds;
    } finally {
      busy = false;
    }
  }

  const tooShort = $derived([...password].length < 8);

  function create(e: SubmitEvent) {
    e.preventDefault();
    if (tooShort) return void (error = "Hasło główne musi mieć co najmniej 8 znaków.");
    if (password !== confirm) return void (error = "Hasła nie są takie same.");
    void run(async () => {
      recoveryKey = await api.vaultCreate(password);
      password = confirm = "";
      step = "recoveryKey";
    });
  }

  function unlock(e: SubmitEvent) {
    e.preventDefault();
    void run(async () => {
      await api.vaultUnlock(password);
      password = "";
      await ondone();
    });
  }

  function recover(e: SubmitEvent) {
    e.preventDefault();
    if (tooShort) return void (error = "Nowe hasło główne musi mieć co najmniej 8 znaków.");
    if (password !== confirm) return void (error = "Hasła nie są takie same.");
    void run(async () => {
      await api.vaultRecover(recoveryInput, password);
      password = confirm = recoveryInput = "";
      await ondone();
    });
  }

  async function copyKey() {
    try {
      await api.vaultCopyText(recoveryKey);
      error = "";
    } catch (e) {
      error = message(e);
    }
  }

  async function finishCreate() {
    recoveryKey = "";
    await ondone();
  }

  function go(next: Step) {
    step = next;
    error = "";
    password = confirm = "";
  }
</script>

<div class="gate">
  {#if step === "create"}
    <form onsubmit={create}>
      <h3>Utwórz sejf na hasła</h3>
      <p class="hint">Jedno hasło główne chroni wszystkie zapisane loginy. NOVA go nie zna i nie zapisuje.</p>
      <label>Hasło główne<input bind:this={field} type="password" bind:value={password} autocomplete="new-password" /></label>
      <label>Powtórz hasło<input type="password" bind:value={confirm} autocomplete="new-password" /></label>
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      <button class="primary" disabled={busy || !password}>{busy ? "Tworzę…" : "Utwórz sejf"}</button>
    </form>
  {:else if step === "recoveryKey"}
    <div>
      <h3>Zapisz klucz odzyskiwania</h3>
      <p class="hint">Jeśli zapomnisz hasła głównego, tylko ten klucz pozwoli odzyskać hasła. NOVA pokazuje go tylko teraz. Zapisz go na papierze lub w bezpiecznym miejscu poza tym komputerem.</p>
      <code class="key">{recoveryKey}</code>
      <button class="ghost" onclick={copyKey}><Icon name="copy" />Kopiuj klucz</button>
      <p class="hint">Skopiowany klucz zniknie ze schowka po 30 sekundach.</p>
      <label class="check"><input type="checkbox" bind:checked={keySaved} />Zapisałem klucz w bezpiecznym miejscu</label>
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      <button class="primary" disabled={!keySaved} onclick={finishCreate}>Gotowe</button>
    </div>
  {:else if step === "unlock"}
    <form onsubmit={unlock}>
      <h3>Odblokuj sejf</h3>
      <label>Hasło główne<input bind:this={field} type="password" bind:value={password} autocomplete="current-password" disabled={wait > 0} /></label>
      {#if wait > 0}<p class="err" role="alert">Zbyt wiele nieudanych prób. Spróbuj za {wait} s.</p>
      {:else if error}<p class="err" role="alert">{error}</p>{/if}
      <button class="primary" disabled={busy || !password || wait > 0}>{busy ? "Sprawdzam…" : "Odblokuj"}</button>
      <button type="button" class="link" onclick={() => go("recover")}>Nie pamiętam hasła</button>
    </form>
  {:else}
    <form onsubmit={recover}>
      <h3>Odzyskaj dostęp</h3>
      <p class="hint">Wpisz klucz odzyskiwania i ustaw nowe hasło główne. Zapisane hasła zostają.</p>
      <label>Klucz odzyskiwania<input bind:this={field} bind:value={recoveryInput} spellcheck="false" autocomplete="off" placeholder="XXXX-XXXX-…" disabled={wait > 0} /></label>
      <label>Nowe hasło główne<input type="password" bind:value={password} autocomplete="new-password" /></label>
      <label>Powtórz nowe hasło<input type="password" bind:value={confirm} autocomplete="new-password" /></label>
      {#if wait > 0}<p class="err" role="alert">Zbyt wiele nieudanych prób. Spróbuj za {wait} s.</p>
      {:else if error}<p class="err" role="alert">{error}</p>{/if}
      <button class="primary" disabled={busy || !recoveryInput || !password || wait > 0}>{busy ? "Sprawdzam…" : "Ustaw nowe hasło"}</button>
      <button type="button" class="link" onclick={() => go("unlock")}>Wróć</button>
    </form>
  {/if}
</div>

<style>
  .gate form, .gate > div { display: flex; flex-direction: column; gap: 10px; }
  h3 { font-size: 15px; font-weight: 600; margin: 4px 0 0; }
  .hint { color: var(--muted); font-size: 12px; margin: 0; line-height: 1.5; }
  label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
  label input { background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 7px 10px; color: var(--text); font-size: 14px; }
  label input:focus { border-color: var(--accent); outline: none; }
  .check { flex-direction: row; align-items: center; gap: 8px; color: var(--text); font-size: 13px; }
  .check input { accent-color: var(--accent); }
  .key {
    display: block; padding: 10px 12px; border-radius: 8px; background: var(--field); border: 1px dashed var(--line);
    font-family: "Cascadia Mono", Consolas, monospace; font-size: 13px; line-height: 1.7; word-spacing: 2px; user-select: all;
  }
  .err { color: var(--danger); font-size: 12px; margin: 0; }
  .primary { padding: 8px 12px; border-radius: 8px; background: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .primary:disabled { opacity: 0.4; cursor: default; }
  .ghost { display: inline-flex; align-items: center; gap: 6px; align-self: flex-start; padding: 5px 10px; border-radius: 8px; box-shadow: inset 0 0 0 1px var(--line); }
  .ghost:hover { background: var(--hover); }
  .link { align-self: center; color: var(--muted); font-size: 12px; text-decoration: underline; text-underline-offset: 2px; }
  .link:hover { color: var(--text); }
</style>
