<script lang="ts">
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";
</script>

{#if shell.notice}
  <div class="notice" class:error={shell.notice.kind === "error"} role={shell.notice.kind === "error" ? "alert" : "status"}>
    <Icon name="warning" />
    <span>{shell.notice.text}</span>
    <button class="icon-btn" aria-label="Zamknij komunikat" onclick={() => (shell.notice = null)}><Icon name="close" /></button>
  </div>
{/if}

<style>
  .notice {
    display: flex; align-items: center; gap: 8px; padding: 0 2px 0 10px; min-height: 34px; margin-bottom: 6px;
    background: var(--surface); border: 1px solid var(--line); border-radius: var(--radius-field); color: var(--text);
  }
  .notice span { flex: 1; min-width: 0; }
  .error { border-color: color-mix(in srgb, var(--danger) 55%, var(--line)); }
  .error :global(svg.i) { color: var(--danger); }
</style>
