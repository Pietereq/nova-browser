<script lang="ts">
  // Settings section "Skróty klawiszowe" (D-028): move or turn off a shortcut, find a command, go back to defaults.
  // The same keymap works in the interface and inside pages (the engine takes it from the settings).
  import { shell } from "../shell.svelte";
  import { chordLabel, chordOf, chordsOf, KEY_ACTIONS, KEY_OFF, keyProblem, type KeyId } from "../shortcuts";

  const keys = $derived(shell.settings?.keys);
  let query = $state("");
  let recording = $state<KeyId | null>(null);
  let problem = $state<{ id: KeyId; text: string } | null>(null);

  const shown = $derived(
    KEY_ACTIONS.filter((a) => {
      const q = query.trim().toLowerCase();
      if (!q) return true;
      return a.label.toLowerCase().includes(q) || chordsOf(keys, a.id).some((c) => chordLabel(c).toLowerCase().includes(q));
    }),
  );
  const changed = $derived(KEY_ACTIONS.some((a) => (keys?.[a.id] ?? "") !== ""));

  const set = (id: KeyId, value: string) => shell.updateSettings({ keys: { [id]: value } });

  function record(id: KeyId) {
    problem = null;
    recording = recording === id ? null : id;
  }

  // While recording, every key press belongs to this editor: none of them may run a shortcut.
  $effect(() => {
    if (!recording) return;
    const id = recording;
    shell.recordingKeys = true;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopImmediatePropagation();
      if (e.key === "Escape") {
        recording = null;
        return;
      }
      if (["Control", "Shift", "Alt", "Meta", "AltGraph"].includes(e.key)) return; // wait for the real key
      const chord = e.getModifierState("AltGraph") ? null : chordOf(e);
      if (!chord) {
        problem = { id, text: "Tego klawisza nie można użyć. Wybierz literę, cyfrę, Tab lub F1–F12." };
        return;
      }
      const why = keyProblem(keys, id, chord);
      if (why) {
        problem = { id, text: `${chordLabel(chord)}: ${why}` };
        return;
      }
      recording = null;
      problem = null;
      const isDefault = KEY_ACTIONS.find((a) => a.id === id)?.defaults[0] === chord && chordsOf(undefined, id).length === 1;
      void set(id, isDefault ? "" : chord);
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      shell.recordingKeys = false;
    };
  });
</script>

{#if keys}
  <section data-nova="keys">
    <h3>Skróty klawiszowe</h3>
    <p class="hint">Działają w całej przeglądarce, także gdy kursor jest na stronie. Kliknij skrót i naciśnij nowe klawisze; Esc anuluje.</p>
    <input class="search" type="search" placeholder="Szukaj polecenia lub skrótu" bind:value={query} aria-label="Szukaj skrótów" />
    <ul class="list">
      {#each shown as a (a.id)}
        {@const chords = chordsOf(keys, a.id)}
        <li class:changed={keys[a.id] !== ""}>
          <span class="name">{a.label}</span>
          <button
            class="chord"
            class:rec={recording === a.id}
            aria-label={`Zmień skrót: ${a.label}`}
            onclick={() => record(a.id)}
          >
            {#if recording === a.id}Naciśnij klawisze…{:else if chords.length}{chords.map(chordLabel).join(" · ")}{:else}wyłączony{/if}
          </button>
          {#if keys[a.id] !== KEY_OFF}
            <button class="small" title="Wyłącz ten skrót" onclick={() => set(a.id, KEY_OFF)}>Wyłącz</button>
          {/if}
          {#if keys[a.id] !== ""}
            <button class="small" title="Przywróć domyślny skrót" onclick={() => set(a.id, "")}>Domyślny</button>
          {/if}
        </li>
        {#if problem?.id === a.id}<li class="problem" role="alert">{problem.text}</li>{/if}
      {:else}
        <li class="empty">Brak poleceń pasujących do „{query}”.</li>
      {/each}
    </ul>
    <p class="hint">Stałe: Ctrl+1…9 (karty), Ctrl+Alt+1…9 (obszary robocze), F5, F12, Alt+←/→ i skróty edycji tekstu.</p>
    {#if changed}
      <button
        class="reset"
        onclick={() => shell.updateSettings({ keys: Object.fromEntries(KEY_ACTIONS.map((a) => [a.id, ""])) })}
      >Przywróć wszystkie domyślne</button>
    {/if}
  </section>
{/if}

<style>
  h3 { font-size: 14px; font-weight: 600; margin: 18px 0 8px; }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 0 10px; }
  .search { width: 100%; background: var(--field); border: 1px solid var(--line); border-radius: 8px; padding: 6px 8px; color: var(--text); }
  .list { list-style: none; margin: 8px 0; padding: 0; display: flex; flex-direction: column; gap: 2px; }
  li { display: flex; align-items: center; gap: 6px; min-height: 32px; }
  .name { flex: 1; min-width: 0; }
  .changed .name { font-weight: 600; }
  .chord {
    font-variant-numeric: tabular-nums; font-size: 12px; padding: 4px 8px; border-radius: 6px;
    background: var(--field); border: 1px solid var(--line); color: var(--text); min-width: 96px;
  }
  .chord.rec { border-color: var(--accent); color: var(--accent); }
  .small { font-size: 11px; color: var(--muted); padding: 3px 6px; border-radius: 6px; }
  .small:hover { background: var(--hover); color: var(--text); }
  .problem { color: var(--danger, #e5484d); font-size: 12px; min-height: 0; padding: 0 0 4px; }
  .empty { color: var(--muted); font-size: 12px; }
  .reset { margin-top: 4px; padding: 5px 10px; border-radius: 8px; border: 1px solid var(--line); }
  .reset:hover { background: var(--hover); }
</style>
