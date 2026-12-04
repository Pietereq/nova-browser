<script lang="ts">
  // Pinned extensions and the puzzle menu button (D-022). Inside the address field in the top-bar layout, on the
  // "Karty" row in the sidebar layout (the sidebar's field is too narrow for more buttons).
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  function rectOf(el: HTMLElement) {
    const r = el.getBoundingClientRect();
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  }
</script>

<div class="strip" role="group" aria-label="Rozszerzenia">
  {#each shell.pinnedExtensions as e (e.id)}
    <button
      type="button"
      class="btn ext"
      aria-label={e.hasPopup ? `${e.name}: otwórz` : e.name}
      title={e.name}
      onclick={(ev) => e.hasPopup && shell.openExtPopup(e.id, rectOf(ev.currentTarget))}
    >
      {#if e.icon}<img src={e.icon} alt="" />{:else}<Icon name="puzzle" />{/if}
    </button>
  {/each}
  <button
    type="button"
    class="btn puzzle"
    class:on={shell.overlay === "extmenu"}
    aria-label="Rozszerzenia"
    title="Rozszerzenia"
    onclick={(ev) => shell.openExtMenu(rectOf(ev.currentTarget))}
  >
    <Icon name="puzzle" />
  </button>
</div>

<style>
  .strip { display: flex; align-items: center; gap: 2px; flex: none; min-width: 0; }
  .btn { width: 26px; height: 26px; border-radius: 6px; display: grid; place-items: center; color: var(--muted); flex: none; }
  .btn:hover { background: var(--hover); color: var(--text); }
  .btn.on { color: var(--accent); }
  .ext img { width: 16px; height: 16px; object-fit: contain; }
</style>
