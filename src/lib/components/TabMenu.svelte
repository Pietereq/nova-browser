<script lang="ts">
  // Context menu of a tab or a tab group (right click, Menu key, Shift+F10).
  import { hostOf } from "../messages";
  import { GROUP_COLORS, shell } from "../shell.svelte";
  import Favicon from "./Favicon.svelte";

  const m = $derived(shell.menu);
  const tab = $derived(m?.kind === "tab" ? shell.tabs.find((t) => t.id === m.tab) : undefined);
  const group = $derived(m?.kind === "group" ? shell.groups.find((g) => g.id === m.group) : undefined);
  const otherGroups = $derived(shell.currentGroups.filter((g) => g.id !== tab?.groupId));
  const otherWorkspaces = $derived(shell.workspaces.filter((w) => w.id !== shell.currentWorkspace));
  const profileOf = (id: string) => shell.profiles.find((p) => p.id === id);
  const split = $derived(tab ? shell.splitOf(tab.id) : undefined);
  /** Tabs this one can be split with: unpinned, not in a split, same workspace (at most 8). */
  const partners = $derived(
    tab && !tab.pinned && !split
      ? shell.unpinned.filter((t) => t.id !== tab.id && !shell.splitOf(t.id)).slice(0, 8)
      : [],
  );
  const titleOf = (t: { title: string; url: string }) => t.title || hostOf(t.url) || t.url || "Nowa karta";

  let box: HTMLDivElement | undefined = $state();
  let pos = $state({ x: 0, y: 0 });
  let name = $state("");

  // Keep the menu inside the window; focus the first field or item.
  $effect(() => {
    if (!m || !box) return;
    const r = box.getBoundingClientRect();
    pos = { x: Math.max(8, Math.min(m.x, innerWidth - r.width - 8)), y: Math.max(8, Math.min(m.y, innerHeight - r.height - 8)) };
    box.querySelector<HTMLElement>("input, button")?.focus();
  });

  $effect(() => {
    if (group) name = group.name;
  });

  async function run(f: () => unknown) {
    await shell.closeOverlay();
    await f();
  }

  function saveName(e: SubmitEvent) {
    e.preventDefault();
    if (group) void run(() => shell.updateGroup(group.id, { name: name.trim() }));
  }

  function keys(e: KeyboardEvent) {
    if ((e.target as HTMLElement).tagName === "INPUT") return;
    const items = [...(box?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = items.length;
      items[(i + (e.key === "ArrowDown" ? 1 : n - 1)) % n]?.focus();
    }
  }
</script>

{#if m && (tab || group)}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="catch" onclick={() => shell.closeOverlay()} oncontextmenu={(e) => { e.preventDefault(); void shell.closeOverlay(); }}></div>
  <div class="menu" role="menu" tabindex="-1" aria-label={tab ? "Menu karty" : "Menu grupy"} bind:this={box} style:left="{pos.x}px" style:top="{pos.y}px" onkeydown={keys}>
    {#if tab}
      <button role="menuitem" onclick={() => run(() => shell.setPinned(tab.id, !tab.pinned))}>{tab.pinned ? "Odepnij kartę" : "Przypnij kartę"}</button>
      <button role="menuitem" onclick={() => run(() => shell.history("reload"))} disabled={tab.id !== shell.activeId || !tab.url}>Odśwież</button>
      {#if tab.live}<button role="menuitem" onclick={() => run(() => shell.toggleMute(tab))}>{tab.muted ? "Włącz dźwięk karty" : "Wycisz kartę"}</button>{/if}
      {#if tab.url}
        <button role="menuitem" onclick={() => run(() => shell.copyUrl(tab.url))}>Kopiuj adres</button>
        <button role="menuitem" onclick={() => run(() => shell.openInNewTab(tab.url, false))}>Duplikuj kartę</button>
      {/if}
      {#if split}
        <hr />
        <button role="menuitem" onclick={() => run(() => shell.endSplit(tab.id))}>Zakończ podział</button>
      {:else if !tab.pinned}
        <hr />
        <p class="sub">Podziel z</p>
        <button role="menuitem" onclick={() => run(() => shell.splitWith(tab.id, null))}>Nową kartą</button>
        {#each partners as t (t.id)}
          <button role="menuitem" onclick={() => run(() => shell.splitWith(tab.id, t.id))}>
            <span class="lead"><Favicon tab={t} /><span class="tt">{titleOf(t)}</span></span>
          </button>
        {/each}
      {/if}
      {#if !tab.pinned}
        <hr />
        <button role="menuitem" onclick={() => run(() => shell.groupTab(tab.id))}>Dodaj do nowej grupy</button>
        {#each otherGroups as g (g.id)}
          <button role="menuitem" onclick={() => run(() => shell.setTabGroup(tab.id, g.id))}>
            <span class="lead"><span class="sw" style:background={g.color}></span>Dodaj do grupy „{g.name || "bez nazwy"}”</span>
          </button>
        {/each}
        {#if tab.groupId}<button role="menuitem" onclick={() => run(() => shell.setTabGroup(tab.id, null))}>Usuń z grupy</button>{/if}
      {/if}
      {#if otherWorkspaces.length}
        <hr />
        <p class="sub">Przenieś do obszaru</p>
        {#each otherWorkspaces as w (w.id)}
          {@const other = w.profileId !== tab.profileId}
          <button
            role="menuitem"
            title={other ? `Inny profil (${profileOf(w.profileId)?.name ?? "?"}): strona zostanie otwarta ponownie, bez logowań z obecnego profilu.` : undefined}
            onclick={() => run(() => shell.moveTabToWorkspace(tab.id, w.id))}
          >
            <span class="lead"><span class="ws" style:background={w.color}>{w.icon}</span>{w.name}</span>
            {#if other}<small>inny profil</small>{/if}
          </button>
        {/each}
      {/if}
      <hr />
      <button role="menuitem" onclick={() => run(() => shell.close(tab.id))}>Zamknij kartę <kbd>{shell.keyLabel("closeTab")}</kbd></button>
      <button role="menuitem" onclick={() => run(() => shell.reopenClosed())} disabled={!shell.canReopen}>Otwórz ponownie zamkniętą kartę <kbd>{shell.keyLabel("reopenClosedTab")}</kbd></button>
    {:else if group}
      <form class="name" onsubmit={saveName}>
        <input bind:value={name} maxlength="40" placeholder="Nazwa grupy" aria-label="Nazwa grupy" />
        <button type="submit" class="ok" disabled={name.trim() === group.name}>Zapisz</button>
      </form>
      <div class="colors" role="radiogroup" aria-label="Kolor grupy">
        {#each GROUP_COLORS as c (c)}
          <button
            role="radio"
            class="color"
            aria-checked={group.color === c}
            aria-label={`Kolor ${c}`}
            style:background={c}
            onclick={() => shell.updateGroup(group.id, { color: c })}
          ></button>
        {/each}
      </div>
      <hr />
      <button role="menuitem" onclick={() => run(() => shell.updateGroup(group.id, { collapsed: !group.collapsed }))}>{group.collapsed ? "Rozwiń grupę" : "Zwiń grupę"}</button>
      <button role="menuitem" onclick={() => run(() => shell.ungroup(group.id))}>Rozgrupuj</button>
      <hr />
      <button role="menuitem" class="danger" onclick={() => run(() => shell.closeGroup(group.id))}>Zamknij grupę</button>
    {/if}
  </div>
{/if}

<style>
  .catch { position: fixed; inset: 0; z-index: 41; }
  .menu {
    position: fixed; z-index: 43; min-width: 260px; max-width: 340px; max-height: calc(100vh - 16px); overflow: auto;
    padding: 4px; display: flex; flex-direction: column;
    background: var(--surface); border: 1px solid var(--line); border-radius: 10px; box-shadow: var(--shadow);
  }
  button { display: flex; justify-content: space-between; align-items: center; gap: 16px; padding: 7px 10px; border-radius: 6px; text-align: left; }
  button:hover:not(:disabled), button:focus-visible { background: var(--hover); outline: none; }
  button:disabled { opacity: 0.4; cursor: default; }
  .lead { display: flex; align-items: center; gap: 8px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tt { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .sw { width: 10px; height: 10px; border-radius: 50%; flex: none; }
  .ws { width: 18px; height: 18px; border-radius: 5px; flex: none; display: grid; place-items: center; font-size: 11px; font-weight: 600; color: #fff; }
  small { color: var(--muted); font-size: 11px; white-space: nowrap; }
  .sub { margin: 4px 10px 2px; color: var(--muted); font-size: 12px; }
  kbd { font: inherit; color: var(--muted); font-size: 12px; }
  hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }
  .danger { color: var(--danger); }
  .name { display: flex; gap: 4px; padding: 4px; }
  .name input {
    flex: 1; min-width: 0; height: 30px; padding: 0 8px; border-radius: 6px; border: 1px solid var(--line);
    background: var(--field); color: var(--text);
  }
  .name .ok { padding: 0 10px; height: 30px; }
  .colors { display: flex; gap: 6px; padding: 6px 8px; }
  .color { width: 20px; height: 20px; padding: 0; border-radius: 50%; flex: none; }
  .color[aria-checked="true"] { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--text); }
</style>
