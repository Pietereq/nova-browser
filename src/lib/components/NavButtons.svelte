<script lang="ts">
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";
  let { showForward = true }: { showForward?: boolean } = $props();
</script>

<button class="icon-btn" aria-label="Wstecz" disabled={!shell.page?.canGoBack} onclick={() => shell.history("back")}>
  <Icon name="back" />
</button>
{#if showForward && shell.show?.forward !== false}
  <button class="icon-btn" aria-label="Dalej" disabled={!shell.page?.canGoForward} onclick={() => shell.history("forward")}>
    <Icon name="forward" />
  </button>
{/if}
{#if shell.show?.reload !== false}
{#if shell.page?.loading}
  <button class="icon-btn" aria-label="Zatrzymaj" onclick={() => shell.history("stop")}><Icon name="stop" /></button>
{:else}
  <button class="icon-btn" aria-label="Odśwież" disabled={!shell.page?.url} onclick={() => shell.history("reload")}>
    <Icon name="reload" />
  </button>
{/if}
{/if}
