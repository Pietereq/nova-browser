<script lang="ts">
  // Workspace switcher (D-017): one icon per workspace at the bottom of the sidebar. Click switches, right click
  // (or Menu key) edits, "+" creates. Ctrl+Alt+1..9 follow the same order.
  import type { Workspace } from "../bindings/Workspace";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  let { compact = false }: { compact?: boolean } = $props();

  const profileName = (w: Workspace) => shell.profiles.find((p) => p.id === w.profileId)?.name ?? "?";
  const hint = (w: Workspace, i: number) =>
    `${w.name} · profil ${profileName(w)}${i < 9 ? ` (Ctrl+Alt+${i + 1})` : ""}\nPrawy przycisk: edytuj`;

  function edit(e: Event, w: Workspace) {
    e.preventDefault();
    void shell.openWorkspaceEditor({ mode: "edit", id: w.id });
  }

  function key(e: KeyboardEvent, w: Workspace) {
    if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) edit(e, w);
  }
</script>

<div class="bar" class:compact role="tablist" aria-label="Obszary robocze" aria-orientation={compact ? "vertical" : "horizontal"}>
  {#each shell.workspaces as w, i (w.id)}
    <button
      class="ws"
      class:on={w.id === shell.currentWorkspace}
      style:--ws={w.color}
      role="tab"
      aria-selected={w.id === shell.currentWorkspace}
      aria-label={`Obszar ${w.name}`}
      title={hint(w, i)}
      onclick={() => shell.switchWorkspace(w.id)}
      oncontextmenu={(e) => edit(e, w)}
      onkeydown={(e) => key(e, w)}
    >{w.icon}</button>
  {/each}
  <button class="add" aria-label="Nowy obszar" title="Nowy obszar" onclick={() => shell.openWorkspaceEditor({ mode: "create" })}><Icon name="plus" /></button>
  {#if !compact && shell.workspace}<span class="name" title={shell.workspace.name}>{shell.workspace.name}</span>{/if}
</div>

<style>
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 7px 5px 3px; border-top: 1px solid var(--line); }
  .bar.compact { flex-direction: column; flex-wrap: nowrap; }
  .ws, .add {
    width: 28px; height: 28px; border-radius: 8px; flex: none; display: grid; place-items: center;
    font-size: 13px; font-weight: 600; line-height: 1;
  }
  .ws {
    color: var(--text); background: color-mix(in srgb, var(--ws) 22%, transparent);
    transition: background var(--dur) var(--ease), box-shadow var(--dur) var(--ease);
  }
  .ws:hover { background: color-mix(in srgb, var(--ws) 36%, transparent); }
  .ws.on { background: var(--ws); color: #fff; box-shadow: 0 0 0 2px var(--chrome), 0 0 0 3px var(--ws); }
  .add { color: var(--muted); }
  .add:hover { background: var(--hover); color: var(--text); }
  .add :global(svg) { width: 14px; height: 14px; }
  .name { flex: 1; min-width: 0; margin-left: 4px; color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; text-align: right; }
</style>
