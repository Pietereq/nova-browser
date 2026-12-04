<script lang="ts">
  // Centered dialog for creating or unlocking the vault, opened when an action needs it (e.g. saving a login).
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";
  import VaultGate from "./VaultGate.svelte";
</script>

<div class="panel" role="dialog" aria-modal="true" aria-label="Sejf na hasła">
  <button class="icon-btn close" aria-label="Zamknij" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
  <VaultGate ondone={() => shell.vaultOpened()} />
</div>

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(400px, calc(100vw - 32px));
    max-height: calc(100vh - 48px); overflow: auto; background: var(--chrome); border: 1px solid var(--line);
    border-radius: var(--radius-panel); box-shadow: var(--shadow); padding: 16px 20px 20px;
  }
  .close { position: absolute; top: 8px; right: 8px; }
</style>
