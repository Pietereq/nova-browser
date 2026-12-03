<script lang="ts">
  // Context menu of a tab (right click, Menu key, Shift+F10).
  import { shell } from "../shell.svelte";

  const m = $derived(shell.menu);
  const tab = $derived(m ? shell.tabs.find((t) => t.id === m.tab) : undefined);
  let box: HTMLDivElement | undefined = $state();
  let pos = $state({ x: 0, y: 0 });

  // Keep the menu inside the window.
  $effect(() => {
    if (!m || !box) return;
    const r = box.getBoundingClientRect();
    pos = { x: Math.min(m.x, innerWidth - r.width - 8), y: Math.min(m.y, innerHeight - r.height - 8) };
    box.querySelector<HTMLButtonElement>("button")?.focus();
  });

  async function run(f: () => unknown) {
    await shell.closeOverlay();
    await f();
  }

  function keys(e: KeyboardEvent) {
    const items = [...(box?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = items.length;
      items[(i + (e.key === "ArrowDown" ? 1 : n - 1)) % n]?.focus();
    }
  }
</script>

{#if m && tab}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="catch" onclick={() => shell.closeOverlay()} oncontextmenu={(e) => { e.preventDefault(); void shell.closeOverlay(); }}></div>
  <div class="menu" role="menu" tabindex="-1" aria-label="Menu karty" bind:this={box} style:left="{pos.x}px" style:top="{pos.y}px" onkeydown={keys}>
    <button role="menuitem" onclick={() => run(() => shell.setPinned(tab.id, !tab.pinned))}>{tab.pinned ? "Odepnij kartę" : "Przypnij kartę"}</button>
    <button role="menuitem" onclick={() => run(() => shell.history("reload"))} disabled={tab.id !== shell.activeId || !tab.url}>Odśwież</button>
    <hr />
    <button role="menuitem" onclick={() => run(() => shell.close(tab.id))}>Zamknij kartę <kbd>Ctrl+W</kbd></button>
    <button role="menuitem" onclick={() => run(() => shell.reopenClosed())} disabled={!shell.canReopen}>Otwórz ponownie zamkniętą kartę <kbd>Ctrl+Shift+T</kbd></button>
  </div>
{/if}

<style>
  .catch { position: fixed; inset: 0; z-index: 41; }
  .menu {
    position: fixed; z-index: 43; min-width: 240px; padding: 4px; display: flex; flex-direction: column;
    background: var(--surface); border: 1px solid var(--line); border-radius: 10px; box-shadow: var(--shadow);
  }
  button { display: flex; justify-content: space-between; gap: 16px; padding: 7px 10px; border-radius: 6px; text-align: left; }
  button:hover:not(:disabled), button:focus-visible { background: var(--hover); outline: none; }
  button:disabled { opacity: 0.4; cursor: default; }
  kbd { font: inherit; color: var(--muted); font-size: 12px; }
  hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }
</style>
