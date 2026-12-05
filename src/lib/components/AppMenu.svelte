<script lang="ts">
  // The top bar's "⋯" menu (D-031): with the sidebar hidden this is where the panels and settings are reached.
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";
  import type { KeyId } from "../shortcuts";
  import type { ComponentProps } from "svelte";

  type Entry = { label: string; icon: ComponentProps<typeof Icon>["name"]; key?: KeyId; run: () => unknown } | "sep";
  const entries = $derived<Entry[]>([
    { label: "Nowa karta", icon: "plus", key: "newTab", run: () => shell.newTab() },
    ...(shell.canReopen ? [{ label: "Przywróć zamkniętą kartę", icon: "reopen", key: "reopenClosedTab", run: () => shell.reopenClosed() } as const] : []),
    { label: shell.autoHide ? "Pokaż pasek boczny" : "Ukryj pasek boczny", icon: "sidebar", run: () => shell.toggleSidebarPinned() },
    "sep",
    { label: "Zakładki", icon: "star", run: () => shell.openOverlay("bookmarks") },
    { label: "Historia", icon: "clock", key: "history", run: () => shell.openOverlay("history") },
    { label: "Pobrane", icon: "download", key: "downloads", run: () => shell.openOverlay("downloads") },
    { label: "Hasła", icon: "key", run: () => shell.openOverlay("passwords") },
    { label: "Rozszerzenia", icon: "puzzle", run: () => shell.openOverlay("extensions") },
    "sep",
    { label: "Szukaj w kartach", icon: "search", key: "searchTabs", run: () => shell.openOverlay("tabsearch") },
    { label: "Paleta poleceń", icon: "keyboard", key: "palette", run: () => shell.openOverlay("palette") },
    { label: "Tryb skupienia", icon: "eye", key: "focusMode", run: () => shell.toggleFocusMode() },
    "sep",
    { label: "Dostosuj wygląd", icon: "brush", run: () => shell.openOverlay("customize") },
    { label: "Ustawienia", icon: "settings", run: () => shell.openOverlay("settings") },
  ]);

  let box: HTMLDivElement | undefined = $state();
  let pos = $state({ x: 0, y: 0 });
  $effect(() => {
    if (!box) return;
    const a = shell.appMenuAnchor;
    const r = box.getBoundingClientRect();
    pos = { x: Math.max(8, Math.min(a.x + a.width - r.width, innerWidth - r.width - 8)), y: a.y + a.height + 4 };
    box.querySelector<HTMLElement>("button")?.focus();
  });

  async function run(f: () => unknown) {
    await shell.closeOverlay();
    await f();
  }

  function keys(e: KeyboardEvent) {
    const items = [...(box?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = items.length;
      items[(i + (e.key === "ArrowDown" ? 1 : n - 1)) % n]?.focus();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="catch" onclick={() => shell.closeOverlay()}></div>
<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="menu" bind:this={box} role="menu" tabindex="-1" aria-label="Menu" data-nova="app-menu-list" style:left="{pos.x}px" style:top="{pos.y}px" onkeydown={keys}>
  {#each entries as e, i (i)}
    {#if e === "sep"}<hr />
    {:else}
      <button role="menuitem" onclick={() => run(e.run)}>
        <Icon name={e.icon} /><span class="t">{e.label}</span>{#if e.key && shell.keyLabel(e.key)}<kbd>{shell.keyLabel(e.key)}</kbd>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .catch { position: fixed; inset: 0; z-index: 41; }
  .menu {
    position: fixed; z-index: 43; width: 280px; max-height: calc(100vh - 60px); overflow: auto; padding: 4px;
    display: flex; flex-direction: column;
    background: var(--surface); border: 1px solid var(--line); border-radius: 10px; box-shadow: var(--shadow);
    animation: drop calc(var(--dur) * 1.2) var(--ease);
  }
  @keyframes drop { from { opacity: 0; transform: translateY(-4px); } }
  button { display: flex; align-items: center; gap: 10px; padding: 7px 10px; border-radius: 6px; text-align: left; }
  button:hover, button:focus-visible { background: var(--hover); outline: none; }
  button :global(svg) { color: var(--muted); }
  .t { flex: 1; }
  kbd { font: inherit; color: var(--muted); font-size: 12px; }
  hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }
</style>
