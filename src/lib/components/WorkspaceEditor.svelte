<script lang="ts">
  // Create or edit a workspace: name, icon, colour; the profile is chosen once, at creation (D-017).
  import { GROUP_COLORS, shell } from "../shell.svelte";

  const edit = $derived(shell.workspaceEdit);
  const existing = $derived(edit?.mode === "edit" ? shell.workspaces.find((w) => w.id === edit.id) : undefined);
  const tabCount = $derived(existing ? shell.allTabs.filter((t) => t.workspaceId === existing.id).length : 0);

  let name = $state("");
  let icon = $state("");
  let color = $state(GROUP_COLORS[4]!);
  let profileId = $state("");
  let confirmDelete = $state(false);
  let busy = $state(false);
  let first: HTMLInputElement | undefined = $state();

  // Fill the form once per opened editor.
  $effect(() => {
    if (!edit) return;
    if (existing) {
      name = existing.name;
      icon = existing.icon;
      color = existing.color;
      profileId = existing.profileId;
    } else {
      name = "";
      icon = "";
      color = GROUP_COLORS[shell.workspaces.length % GROUP_COLORS.length]!;
      profileId = shell.activeProfile?.id ?? shell.profiles[0]?.id ?? "";
    }
    confirmDelete = false;
    queueMicrotask(() => first?.focus());
  });

  /** Polish accusative plural of "karta". */
  function tabsWord(n: number) {
    if (n === 1) return "kartę";
    const d = n % 10;
    const t = n % 100;
    return d >= 2 && d <= 4 && (t < 12 || t > 14) ? "karty" : "kart";
  }

  const iconPreview =$derived(icon.trim() || (name.trim()[0] ?? "?").toUpperCase());
  const valid = $derived(name.trim().length > 0 && [...icon.trim()].length <= 4 && !!profileId);

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!valid || busy) return;
    busy = true;
    const ok = existing
      ? await shell.updateWorkspace(existing.id, { name: name.trim(), color, icon: iconPreview })
      : await shell.createWorkspace(name.trim(), profileId, color, icon);
    busy = false;
    if (ok) await shell.closeOverlay();
  }

  async function remove() {
    if (!existing) return;
    if (!confirmDelete) {
      confirmDelete = true;
      return;
    }
    busy = true;
    const ok = await shell.deleteWorkspace(existing.id);
    busy = false;
    if (ok) await shell.closeOverlay();
  }
</script>

{#if edit}
  <div class="panel" role="dialog" aria-modal="true" aria-label={existing ? "Edytuj obszar" : "Nowy obszar"}>
  <form onsubmit={save}>
    <header>
      <span class="preview" style:background={color}>{iconPreview}</span>
      <h2>{existing ? "Edytuj obszar" : "Nowy obszar"}</h2>
    </header>

    <label class="field"><span>Nazwa</span>
      <input bind:this={first} bind:value={name} maxlength="40" placeholder="np. Praca, Studia, Zakupy" required />
    </label>
    <label class="field"><span>Ikona</span>
      <input bind:value={icon} maxlength="8" placeholder="Litera lub emoji (domyślnie pierwsza litera nazwy)" />
    </label>
    <div class="field"><span id="ws-color">Kolor</span>
      <div class="colors" role="radiogroup" aria-labelledby="ws-color">
        {#each GROUP_COLORS as c (c)}
          <button type="button" role="radio" class="color" aria-checked={color === c} aria-label={`Kolor ${c}`} style:background={c} onclick={() => (color = c)}></button>
        {/each}
      </div>
    </div>
    <label class="field"><span>Profil</span>
      {#if existing}
        <output>{shell.profiles.find((p) => p.id === existing.profileId)?.name ?? "?"}</output>
      {:else}
        <select bind:value={profileId}>
          {#each shell.profiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        </select>
      {/if}
    </label>
    <p class="hint">
      {#if existing}Profilu obszaru nie można zmienić: jego karty mają logowania i ciasteczka tego profilu.
      {:else}Profil decyduje o logowaniach, ciasteczkach, historii i zakładkach kart w tym obszarze. Nie można go później zmienić.{/if}
    </p>

    <footer>
      {#if existing}
        <button type="button" class="danger" disabled={busy || shell.workspaces.length <= 1} onclick={remove}
          title={shell.workspaces.length <= 1 ? "Ostatniego obszaru nie można usunąć." : undefined}>
          {confirmDelete ? `Usuń i zamknij ${tabCount} ${tabsWord(tabCount)}` : "Usuń obszar"}
        </button>
      {/if}
      <span class="grow"></span>
      <button type="button" onclick={() => shell.closeOverlay()}>Anuluj</button>
      <button type="submit" class="primary" disabled={!valid || busy}>{existing ? "Zapisz" : "Utwórz"}</button>
    </footer>
    {#if confirmDelete}<p class="hint warn">Karty tego obszaru zostaną zamknięte i nie trafią do listy zamkniętych kart. Kliknij jeszcze raz, aby potwierdzić.</p>{/if}
  </form>
  </div>
{/if}

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(440px, calc(100vw - 32px));
    max-height: calc(100vh - 48px); overflow: auto; background: var(--chrome); border: 1px solid var(--line);
    border-radius: var(--radius-panel); box-shadow: var(--shadow); padding: 18px 20px;
  }
  form { display: flex; flex-direction: column; gap: 12px; }
  header { display: flex; align-items: center; gap: 12px; }
  h2 { margin: 0; font-size: 16px; font-weight: 600; }
  .preview { width: 36px; height: 36px; border-radius: 10px; display: grid; place-items: center; color: #fff; font-weight: 600; font-size: 16px; }
  .field { display: grid; grid-template-columns: 70px 1fr; align-items: center; gap: 10px; }
  .field > span { color: var(--muted); }
  input, select {
    height: 32px; padding: 0 10px; border-radius: 6px; border: 1px solid var(--line); background: var(--field); color: var(--text); min-width: 0;
  }
  output { padding: 0 2px; }
  .colors { display: flex; gap: 8px; flex-wrap: wrap; }
  .color { width: 22px; height: 22px; border-radius: 50%; padding: 0; }
  .color[aria-checked="true"] { box-shadow: 0 0 0 2px var(--chrome), 0 0 0 4px var(--text); }
  .hint { margin: 0; color: var(--muted); font-size: 12px; }
  .warn { color: var(--danger); }
  footer { display: flex; align-items: center; gap: 8px; margin-top: 4px; }
  .grow { flex: 1; }
  footer button { height: 32px; padding: 0 14px; border-radius: 6px; box-shadow: inset 0 0 0 1px var(--line); }
  footer button:hover:not(:disabled) { background: var(--hover); }
  footer button:disabled { opacity: 0.45; cursor: default; }
  .primary { background: var(--accent); color: var(--accent-ink); box-shadow: none; }
  .primary:hover:not(:disabled) { background: color-mix(in srgb, var(--accent) 85%, white); }
  .danger { color: var(--danger); }
</style>
