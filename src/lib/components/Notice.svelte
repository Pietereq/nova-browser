<script lang="ts">
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  // Informational notices (bookmark added, popup blocked) clear themselves; errors and notices with an action
  // (the crash-recovery notice) stay until the user acts or dismisses them.
  const INFO_MS = 4000;
  $effect(() => {
    const n = shell.notice;
    if (!n || n.kind !== "info" || n.action) return;
    const t = setTimeout(() => {
      if (shell.notice === n) shell.notice = null;
    }, INFO_MS);
    return () => clearTimeout(t);
  });

  function act() {
    const n = shell.notice;
    shell.notice = null;
    void n?.action?.run();
  }
</script>

{#if shell.notice}
  <div class="notice" class:error={shell.notice.kind === "error"} role={shell.notice.kind === "error" ? "alert" : "status"}>
    <Icon name={shell.notice.kind === "error" ? "warning" : "info"} />
    <span>{shell.notice.text}</span>
    {#if shell.notice.action}<button class="act" onclick={act}>{shell.notice.action.label}</button>{/if}
    <button class="icon-btn" aria-label="Zamknij komunikat" onclick={() => (shell.notice = null)}><Icon name="close" /></button>
  </div>
{/if}

<style>
  .notice {
    display: flex; align-items: center; gap: 8px; padding: 0 2px 0 10px; min-height: 34px; margin-bottom: 6px;
    background: var(--surface); border: 1px solid var(--line); border-radius: var(--radius-field); color: var(--text);
  }
  .notice span { flex: 1; min-width: 0; }
  .act {
    padding: 4px 10px; border-radius: 6px; white-space: nowrap; color: var(--text);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .act:hover { background: var(--hover); }
  .error { border-color: color-mix(in srgb, var(--danger) 55%, var(--line)); }
  .error :global(svg.i) { color: var(--danger); }
</style>
