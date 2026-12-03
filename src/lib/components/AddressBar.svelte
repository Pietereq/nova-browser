<script lang="ts">
  import { shell } from "../shell.svelte";
  import { displayUrl, isSecure } from "../messages";
  import Icon from "./Icon.svelte";

  let { compact = false }: { compact?: boolean } = $props();
  let value = $state("");
  let focused = $state(false);
  let input: HTMLInputElement | undefined = $state();

  // Follow the page while the user is not editing.
  $effect(() => {
    const url = shell.page?.url ?? "";
    if (!focused) value = url ? displayUrl(url) : "";
  });

  function submit(e: SubmitEvent) {
    e.preventDefault();
    void shell.go(value);
    input?.blur();
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      value = shell.page ? displayUrl(shell.page.url) : "";
      input?.blur();
    }
  }
</script>

<form class="address" class:compact onsubmit={submit} role="search">
  <span class="lead" title={shell.page && isSecure(shell.page.url) ? "Połączenie szyfrowane (HTTPS)" : undefined}>
    <Icon name={shell.page && isSecure(shell.page.url) ? "lock" : "globe"} />
  </span>
  <input
    bind:this={input}
    bind:value
    onfocus={() => {
      focused = true;
      input?.select();
    }}
    onblur={() => (focused = false)}
    onkeydown={keydown}
    placeholder="Wpisz adres lub szukaj"
    aria-label="Adres lub wyszukiwanie"
    spellcheck="false"
    autocomplete="off"
  />
</form>

<style>
  .address {
    display: flex; align-items: center; gap: 8px; height: 36px; padding: 0 10px; min-width: 0;
    background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field);
  }
  .address.compact { height: 30px; }
  .address:focus-within { border-color: var(--accent); }
  .lead { color: var(--muted); display: grid; }
  input { flex: 1; min-width: 0; background: none; border: 0; outline: none; color: var(--text); }
  input::placeholder { color: var(--muted); }
</style>
