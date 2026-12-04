<script lang="ts">
  // Passwords manager (D-020): list, search, add/edit, show/copy, generator, CSV import, backup, settings.
  import * as api from "../api";
  import type { CsvImportReport } from "../bindings/CsvImportReport";
  import type { EntryInput } from "../bindings/EntryInput";
  import type { EntrySummary } from "../bindings/EntrySummary";
  import type { GeneratorOptions } from "../bindings/GeneratorOptions";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";
  import VaultGate from "./VaultGate.svelte";

  type View = { kind: "none" } | { kind: "edit"; id: string | null } | { kind: "tools" };

  let entries = $state<EntrySummary[]>([]);
  let query = $state("");
  let view = $state<View>({ kind: "none" });
  let form = $state<EntryInput>({ title: "", url: "", username: "", password: "", notes: "" });
  let shown = $state(false); // password visible in the form
  let revealed = $state(false); // form.password holds the saved password (not just a new one)
  let gen = $state<GeneratorOptions>({ length: 20, lowercase: true, uppercase: true, digits: true, symbols: true, avoidAmbiguous: true });
  let genOpen = $state(false);
  let status = $state("");
  let error = $state("");
  let confirmDelete = $state(false);

  // tools
  let csv = $state<CsvImportReport | null>(null);
  let csvDeleted = $state(false);
  let backupPw = $state("");
  let backupPw2 = $state("");
  let restoreFile = $state<string | null>(null);
  let restorePw = $state("");
  let curPw = $state("");
  let newPw = $state("");
  let newPw2 = $state("");

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter((e) => [e.title, e.site, e.username, e.url].some((s) => s.toLowerCase().includes(q)));
  });
  const editing = $derived.by(() => {
    const v = view;
    return v.kind === "edit" ? (entries.find((e) => e.id === v.id) ?? null) : null;
  });

  async function load() {
    try {
      entries = await api.vaultEntries();
    } catch (e) {
      fail(e);
    }
  }

  $effect(() => {
    if (shell.vault.unlocked) void load();
  });

  function fail(e: unknown) {
    const err = api.toApiError(e);
    status = "";
    if (err.code === "locked") {
      void shell.refreshVault();
      return;
    }
    if (err.code === "validation" && err.field === "url") error = "Podaj adres strony (http lub https).";
    else if (err.code === "validation" && err.field === "password") error = err.message === "empty" ? "Podaj hasło." : "Hasło jest za długie.";
    else if (err.code === "denied") error = "Nieprawidłowe hasło.";
    else error = err.message;
  }

  function clearMessages() {
    error = "";
    status = "";
    confirmDelete = false;
  }

  async function open(e: EntrySummary | null) {
    clearMessages();
    shown = revealed = genOpen = false;
    view = { kind: "edit", id: e?.id ?? null };
    form = { title: e?.title ?? "", url: e?.url ?? (e ? "" : (shell.page?.url.startsWith("http") ? new URL(shell.page.url).origin : "")), username: e?.username ?? "", password: "", notes: "" };
    if (e?.hasNotes) {
      try {
        form.notes = await api.vaultNotes(e.id);
      } catch (err) {
        fail(err);
      }
    }
  }

  async function toggleShow() {
    if (!shown && editing && !revealed && !form.password) {
      try {
        form.password = await api.vaultReveal(editing.id);
        revealed = true;
      } catch (e) {
        return fail(e);
      }
    }
    shown = !shown;
  }

  async function copy(field: "username" | "password") {
    clearMessages();
    try {
      if (editing && (field === "username" || !form.password || revealed)) await api.vaultCopy(editing.id, field);
      else await api.vaultCopyText(field === "password" ? form.password : form.username);
      status = field === "password" ? "Hasło skopiowane. Zniknie ze schowka po 30 s." : "Nazwa użytkownika skopiowana.";
    } catch (e) {
      fail(e);
    }
  }

  async function generate() {
    try {
      form.password = await api.vaultGenerate(gen);
      shown = true;
      revealed = false;
    } catch (e) {
      error = "Wybierz co najmniej jeden rodzaj znaków.";
      void e;
    }
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    clearMessages();
    try {
      // An empty password field on an existing login keeps the saved password (Rust side).
      const input = { ...form };
      const saved = editing ? await api.vaultUpdate(editing.id, input) : await api.vaultAdd(input);
      await load();
      view = { kind: "edit", id: saved.id };
      form.password = "";
      shown = revealed = genOpen = false;
      status = "Zapisano.";
    } catch (err) {
      fail(err);
    }
  }

  async function remove() {
    if (!editing) return;
    if (!confirmDelete) return void (confirmDelete = true);
    try {
      await api.vaultDelete(editing.id);
      await load();
      view = { kind: "none" };
      status = "";
      confirmDelete = false;
    } catch (e) {
      fail(e);
    }
  }

  // ---- tools ----

  async function importCsv() {
    clearMessages();
    csvDeleted = false;
    try {
      const r = await api.vaultImportCsv();
      if (r) {
        csv = r;
        await load();
      }
    } catch (e) {
      fail(e);
    }
  }

  async function deleteCsv() {
    try {
      await api.vaultDeleteCsv();
      csvDeleted = true;
    } catch (e) {
      fail(e);
    }
  }

  async function exportBackup(e: SubmitEvent) {
    e.preventDefault();
    clearMessages();
    if ([...backupPw].length < 8) return void (error = "Hasło kopii musi mieć co najmniej 8 znaków.");
    if (backupPw !== backupPw2) return void (error = "Hasła kopii nie są takie same.");
    try {
      const name = await api.vaultExportBackup(backupPw);
      if (name) {
        status = `Kopia zapisana: ${name}`;
        backupPw = backupPw2 = "";
      }
    } catch (err) {
      fail(err);
    }
  }

  async function pickBackup() {
    clearMessages();
    try {
      restoreFile = await api.vaultPickBackup();
    } catch (e) {
      fail(e);
    }
  }

  async function restore(e: SubmitEvent) {
    e.preventDefault();
    clearMessages();
    try {
      const s = await api.vaultImportBackup(restorePw);
      restorePw = "";
      restoreFile = null;
      await load();
      status = `Przywrócono: dodano ${s.added}, pominięto duplikaty: ${s.duplicates}.`;
    } catch (err) {
      fail(err);
    }
  }

  async function changePassword(e: SubmitEvent) {
    e.preventDefault();
    clearMessages();
    if ([...newPw].length < 8) return void (error = "Nowe hasło główne musi mieć co najmniej 8 znaków.");
    if (newPw !== newPw2) return void (error = "Nowe hasła nie są takie same.");
    try {
      await api.vaultChangePassword(curPw, newPw);
      curPw = newPw = newPw2 = "";
      status = "Hasło główne zmienione.";
    } catch (err) {
      const x = api.toApiError(err);
      error = x.code === "denied" ? "Obecne hasło główne jest nieprawidłowe." : x.code === "rateLimited" ? "Zbyt wiele prób. Poczekaj chwilę." : x.message;
    }
  }

  const autolock = [1, 5, 15, 30, 60, 240];
</script>

<div class="panel" role="dialog" aria-modal="true" aria-labelledby="pw-title">
  <header>
    <h2 id="pw-title">Hasła</h2>
    <div class="actions">
      {#if shell.vault.unlocked}
        <button class="tool" onclick={() => open(null)}><Icon name="plus" />Dodaj</button>
        <button class="tool" class:on={view.kind === "tools"} onclick={() => { clearMessages(); view = { kind: "tools" }; }}><Icon name="settings" />Narzędzia</button>
        <button class="icon-btn" aria-label="Zablokuj sejf" title="Zablokuj sejf" onclick={() => shell.lockVault()}><Icon name="lock" /></button>
      {/if}
      <button class="icon-btn" aria-label="Zamknij" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
    </div>
  </header>

  {#if !shell.vault.unlocked}
    <div class="gate"><VaultGate ondone={() => shell.refreshVault()} /></div>
  {:else}
    <div class="body">
      <aside>
        <input class="search" type="search" bind:value={query} placeholder="Szukaj w hasłach" aria-label="Szukaj w hasłach" />
        {#if entries.length === 0}
          <p class="hint">Sejf jest pusty. Dodaj login lub zaimportuj hasła z pliku CSV w Narzędziach.</p>
        {:else if filtered.length === 0}
          <p class="hint">Nic nie pasuje do „{query}”.</p>
        {/if}
        <ul>
          {#each filtered as e (e.id)}
            <li>
              <button class:sel={view.kind === "edit" && view.id === e.id} onclick={() => open(e)}>
                <b>{e.title}</b><small>{e.username || e.site}</small>
              </button>
            </li>
          {/each}
        </ul>
      </aside>

      <section>
        {#if view.kind === "none"}
          <p class="hint center">Wybierz login z listy albo dodaj nowy.</p>
        {:else if view.kind === "edit"}
          <form onsubmit={save}>
            <h3>{editing ? editing.title : "Nowy login"}</h3>
            <label>Nazwa<input bind:value={form.title} placeholder="np. Poczta" maxlength="200" /></label>
            <label>Adres strony<input bind:value={form.url} placeholder="https://example.com" spellcheck="false" /></label>
            <label>Nazwa użytkownika
              <span class="field"><input bind:value={form.username} spellcheck="false" autocomplete="off" />
                <button type="button" class="icon-btn" aria-label="Kopiuj nazwę użytkownika" title="Kopiuj" onclick={() => copy("username")}><Icon name="copy" /></button></span>
            </label>
            <label>Hasło
              <span class="field">
                <input type={shown ? "text" : "password"} bind:value={form.password} placeholder={editing && !revealed ? "•••••••• (bez zmian)" : ""} spellcheck="false" autocomplete="off" class="mono" />
                <button type="button" class="icon-btn" aria-label={shown ? "Ukryj hasło" : "Pokaż hasło"} title={shown ? "Ukryj" : "Pokaż"} onclick={toggleShow}><Icon name={shown ? "eyeOff" : "eye"} /></button>
                <button type="button" class="icon-btn" aria-label="Kopiuj hasło" title="Kopiuj (30 s)" onclick={() => copy("password")} disabled={!editing && !form.password}><Icon name="copy" /></button>
                <button type="button" class="icon-btn" class:on={genOpen} aria-label="Generator haseł" title="Generator haseł" onclick={() => (genOpen = !genOpen)}><Icon name="dice" /></button>
              </span>
            </label>
            {#if genOpen}
              <div class="gen">
                <label class="len">Długość: {gen.length}<input type="range" min="8" max="64" bind:value={gen.length} /></label>
                <div class="opts">
                  <label><input type="checkbox" bind:checked={gen.lowercase} />a–z</label>
                  <label><input type="checkbox" bind:checked={gen.uppercase} />A–Z</label>
                  <label><input type="checkbox" bind:checked={gen.digits} />0–9</label>
                  <label><input type="checkbox" bind:checked={gen.symbols} />!#$</label>
                  <label><input type="checkbox" bind:checked={gen.avoidAmbiguous} />bez podobnych (0/O, 1/l)</label>
                </div>
                <button type="button" class="tool" onclick={generate}><Icon name="dice" />Wygeneruj</button>
              </div>
            {/if}
            <label>Notatki<textarea bind:value={form.notes} rows="3"></textarea></label>
            {#if error}<p class="err" role="alert">{error}</p>{/if}
            {#if status}<p class="ok" role="status">{status}</p>{/if}
            <div class="row">
              <button class="primary">Zapisz</button>
              {#if editing}
                <button type="button" class="danger" onclick={remove}><Icon name="trash" />{confirmDelete ? "Na pewno usunąć?" : "Usuń"}</button>
              {/if}
            </div>
          </form>
        {:else}
          <div class="tools">
            {#if error}<p class="err" role="alert">{error}</p>{/if}
            {#if status}<p class="ok" role="status">{status}</p>{/if}

            <h3>Import z pliku CSV</h3>
            <p class="hint">Plik wyeksportowany z Chrome, Edge, Firefoksa lub Bitwardena. Duplikaty są pomijane.</p>
            <button class="tool" onclick={importCsv}><Icon name="import" />Wybierz plik CSV</button>
            {#if csv}
              <p class="ok">Dodano {csv.stats.added}, duplikaty: {csv.stats.duplicates}, pominięte wiersze: {csv.stats.invalid}.</p>
              {#if csvDeleted}
                <p class="ok">Plik {csv.fileName} usunięty.</p>
              {:else}
                <p class="warn">Plik {csv.fileName} zawiera hasła zapisane jawnym tekstem. Usuń go, jeśli już go nie potrzebujesz. Usunięcie jest trwałe (bez Kosza).</p>
                <button class="danger" onclick={deleteCsv}><Icon name="trash" />Usuń plik {csv.fileName}</button>
              {/if}
            {/if}

            <h3>Kopia zapasowa</h3>
            <p class="hint">Zaszyfrowany plik .novavault z wszystkimi loginami. Ustaw dla niego osobne hasło.</p>
            <form class="inline" onsubmit={exportBackup}>
              <input type="password" bind:value={backupPw} placeholder="Hasło kopii" autocomplete="new-password" />
              <input type="password" bind:value={backupPw2} placeholder="Powtórz" autocomplete="new-password" />
              <button class="tool" disabled={!backupPw}>Zapisz kopię…</button>
            </form>
            <div class="inline">
              <button class="tool" onclick={pickBackup}>Przywróć z kopii…</button>
              {#if restoreFile}<span class="hint">{restoreFile}</span>{/if}
            </div>
            {#if restoreFile}
              <form class="inline" onsubmit={restore}>
                <input type="password" bind:value={restorePw} placeholder="Hasło kopii" autocomplete="off" />
                <button class="tool" disabled={!restorePw}>Przywróć</button>
              </form>
            {/if}

            <h3>Hasło główne</h3>
            <form class="stack" onsubmit={changePassword}>
              <input type="password" bind:value={curPw} placeholder="Obecne hasło główne" autocomplete="current-password" />
              <input type="password" bind:value={newPw} placeholder="Nowe hasło główne" autocomplete="new-password" />
              <input type="password" bind:value={newPw2} placeholder="Powtórz nowe hasło" autocomplete="new-password" />
              <button class="tool" disabled={!curPw || !newPw}>Zmień hasło główne</button>
            </form>
            <p class="hint">Klucz odzyskiwania pozostaje ten sam.</p>

            <h3>Automatyczna blokada</h3>
            <label class="inline">Zablokuj po
              <select value={shell.settings?.vault.autolockMinutes ?? 15} onchange={(e) => shell.updateSettings({ vault: { autolockMinutes: Number(e.currentTarget.value) } })}>
                {#each autolock as m (m)}<option value={m}>{m} min</option>{/each}
              </select>
              bez aktywności
            </label>
            <p class="hint">Sejf blokuje się też, gdy zablokujesz Windows, komputer przejdzie w uśpienie lub zamkniesz NOVA.</p>
          </div>
        {/if}
      </section>
    </div>
  {/if}
</div>

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(780px, calc(100vw - 32px));
    height: min(560px, calc(100vh - 48px)); display: flex; flex-direction: column; background: var(--chrome);
    border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow); padding: 8px 16px 16px;
  }
  header { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  h2 { font-size: 18px; font-weight: 600; margin: 8px 0; }
  .actions { display: flex; align-items: center; gap: 4px; }
  .gate { width: min(380px, 100%); margin: 24px auto; }
  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: 250px minmax(0, 1fr); gap: 14px; }
  aside { display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--line); padding-right: 12px; }
  .search { background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 6px 10px; margin-bottom: 6px; }
  .search:focus { border-color: var(--accent); outline: none; }
  ul { list-style: none; margin: 0; padding: 0; overflow: auto; }
  li button { display: flex; flex-direction: column; width: 100%; text-align: left; padding: 6px 8px; border-radius: 8px; }
  li button:hover { background: var(--hover); }
  li button.sel { background: var(--surface); box-shadow: inset 3px 0 0 var(--accent); }
  li b { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  li small { color: var(--muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  section { min-height: 0; overflow: auto; padding-right: 4px; }
  form, .tools { display: flex; flex-direction: column; gap: 9px; }
  h3 { font-size: 14px; font-weight: 600; margin: 6px 0 0; }
  label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
  input:not([type="checkbox"]):not([type="range"]), textarea, select {
    background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 6px 10px; color: var(--text); font-size: 13px;
  }
  input:focus, textarea:focus, select:focus { border-color: var(--accent); outline: none; }
  textarea { resize: vertical; font-family: inherit; }
  .mono { font-family: "Cascadia Mono", Consolas, monospace; }
  .field { display: flex; align-items: center; gap: 2px; }
  .field input { flex: 1; min-width: 0; }
  .icon-btn.on { color: var(--accent); }
  .gen { display: flex; flex-direction: column; gap: 8px; padding: 10px; border: 1px solid var(--line); border-radius: 8px; background: var(--chrome-2); }
  .len input { accent-color: var(--accent); }
  .opts { display: flex; flex-wrap: wrap; gap: 4px 14px; }
  .opts label { flex-direction: row; align-items: center; gap: 6px; color: var(--text); }
  input[type="checkbox"] { accent-color: var(--accent); }
  .row, .inline { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  label.inline { flex-direction: row; color: var(--text); font-size: 13px; }
  .inline input { flex: 1; min-width: 120px; }
  .stack { gap: 6px; }
  .tool { display: inline-flex; align-items: center; gap: 6px; align-self: flex-start; padding: 5px 10px; border-radius: 8px; box-shadow: inset 0 0 0 1px var(--line); }
  .tool:hover, .tool.on { background: var(--hover); }
  .tool:disabled { opacity: 0.45; cursor: default; }
  .primary { padding: 7px 16px; border-radius: 8px; background: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .danger { display: inline-flex; align-items: center; gap: 6px; align-self: flex-start; padding: 6px 10px; border-radius: 8px; color: var(--danger); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--danger) 45%, var(--line)); }
  .danger:hover { background: color-mix(in srgb, var(--danger) 12%, transparent); }
  .hint { color: var(--muted); font-size: 12px; margin: 0; line-height: 1.5; }
  .center { text-align: center; margin-top: 40px; }
  .err { color: var(--danger); font-size: 12px; margin: 0; }
  .ok { color: var(--text); font-size: 12px; margin: 0; }
  .warn { font-size: 12px; margin: 0; padding: 8px 10px; border-radius: 8px; border: 1px solid color-mix(in srgb, var(--danger) 45%, var(--line)); }
</style>
