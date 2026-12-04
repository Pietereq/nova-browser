<script lang="ts">
  // The puzzle menu (D-022): extensions of this profile, open a popup, pin to the address bar.
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  let root: HTMLElement | undefined = $state();
  $effect(() => {
    requestAnimationFrame(() => root?.querySelector<HTMLElement>("li button, footer button")?.focus());
  });

  const list = $derived(shell.extensions.filter((e) => e.enabled && !e.broken));
  const off = $derived(shell.extensions.length - list.length);
  const left = $derived(Math.max(8, Math.min(shell.loginsAnchor.x + shell.loginsAnchor.width - 300, window.innerWidth - 308)));
  const top = $derived(shell.loginsAnchor.y + shell.loginsAnchor.height + 6);

  // The popup opens under the puzzle button, like a pinned one.
  const open = (id: string) => shell.openExtPopup(id, shell.loginsAnchor);

  async function manage() {
    await shell.switchOverlay("extensions");
  }
</script>

<div class="pop" bind:this={root} role="dialog" aria-label="Rozszerzenia" style:left="{left}px" style:top="{top}px">
  <p class="title">Rozszerzenia</p>
  {#if list.length === 0}
    <p class="hint">{off ? "Wszystkie rozszerzenia są wyłączone." : "Nie masz jeszcze rozszerzeń w tym profilu."}</p>
  {:else}
    <ul>
      {#each list as e (e.id)}
        <li>
          {#if e.hasPopup}
            <button class="item" onclick={() => open(e.id)}>
              {#if e.icon}<img src={e.icon} alt="" />{:else}<Icon name="puzzle" />{/if}<span>{e.name}</span>
            </button>
          {:else}
            <span class="item static" title="To rozszerzenie nie ma okienka">
              {#if e.icon}<img src={e.icon} alt="" />{:else}<Icon name="puzzle" />{/if}<span>{e.name}</span>
            </span>
          {/if}
          <button
            class="pin"
            class:on={e.pinned}
            aria-pressed={e.pinned}
            aria-label={e.pinned ? `Odepnij ${e.name} od paska adresu` : `Przypnij ${e.name} do paska adresu`}
            title={e.pinned ? "Odepnij od paska adresu" : "Przypnij do paska adresu"}
            onclick={() => shell.setExtPinned(e.id, !e.pinned)}
          >
            <Icon name="pin" />
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if off && list.length}<p class="hint">Wyłączone: {off}</p>{/if}
  <footer>
    <button class="link" onclick={manage}>{shell.extensions.length ? "Zarządzaj rozszerzeniami" : "Dodaj rozszerzenie"}</button>
  </footer>
</div>

<style>
  .pop {
    position: fixed; z-index: 42; width: 300px; max-height: calc(100vh - 80px); overflow: auto; background: var(--chrome);
    border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow); padding: 10px 8px;
    animation: drop var(--dur) var(--ease);
  }
  .title { margin: 0 6px 6px; font-weight: 600; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; align-items: center; gap: 2px; }
  .item { flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; padding: 6px; border-radius: 6px; text-align: left; }
  .item span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  button.item:hover, button.item:focus-visible { background: var(--hover); }
  .item.static { color: var(--muted); }
  .item img { width: 18px; height: 18px; object-fit: contain; flex: none; }
  .pin { width: 28px; height: 28px; border-radius: 6px; display: grid; place-items: center; color: var(--muted); flex: none; }
  .pin:hover { background: var(--hover); color: var(--text); }
  .pin.on { color: var(--accent); }
  .hint { color: var(--muted); font-size: 12px; margin: 4px 6px; }
  footer { border-top: 1px solid var(--line); margin-top: 8px; padding: 8px 6px 0; display: flex; justify-content: flex-end; }
  .link { color: var(--muted); font-size: 12px; }
  .link:hover { color: var(--text); }
  @keyframes drop { from { opacity: 0; transform: translateY(-4px); } }
</style>
