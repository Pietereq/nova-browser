<script lang="ts">
  import { shell } from "../shell.svelte";
  import { displayUrl, isSecure } from "../messages";
  import { STORE_PAGE_BUTTON, storeExtensionId } from "../extensions";
  import Icon from "./Icon.svelte";
  import { keywordOf } from "../search";

  let { compact = false }: { compact?: boolean } = $props();
  let value = $state("");
  let typed = $state(""); // what the user typed (suggestion highlight replaces `value`, Escape restores it)
  let focused = $state(false);
  const shortcut = $derived(focused ? keywordOf(value, shell.settings?.search.keywords ?? []) : null);
  let input: HTMLInputElement | undefined = $state();
  let form: HTMLFormElement | undefined = $state();

  /** The settings page (D-031) has its own address while it is open. */
  const settingsPage = $derived(shell.overlay === "settings");
  const url = $derived(settingsPage ? "" : (shell.page?.url ?? ""));
  const blocked = $derived(shell.blocked.tab === shell.activeId ? shell.blocked.n : 0);
  const blockedLabel = $derived(
    shell.settings?.adblock.enabled === false
      ? "Blokowanie reklam wyłączone"
      : blocked > 0
        ? `Blokowanie reklam: zablokowano ${blocked} na tej stronie`
        : "Blokowanie reklam",
  );

  // Follow the active tab while the user is not editing.
  $effect(() => {
    if (!focused) value = settingsPage ? "nova://ustawienia" : url ? displayUrl(url) : "";
  });

  // Ctrl+L, F6, new tab: focus and select.
  let seen = shell.focusAddressTick;
  $effect(() => {
    if (shell.focusAddressTick !== seen) {
      seen = shell.focusAddressTick;
      input?.focus();
      input?.select();
    }
  });

  const storeId = $derived(STORE_PAGE_BUTTON ? storeExtensionId(url) : null);
  const installed = $derived(storeId !== null && shell.extensions.some((e) => e.id === storeId));

  async function installFromPage() {
    const err = await shell.prepareStoreLink(url);
    if (err) shell.notice = { kind: "error", text: err };
  }

  async function copyUrl() {
    try {
      await navigator.clipboard.writeText(url);
      shell.notice = { kind: "info", text: "Skopiowano adres." };
    } catch (e) {
      shell.showError(e);
    }
  }

  function anchor() {
    const r = form?.getBoundingClientRect();
    return r ? { x: r.left, y: r.bottom, width: r.width, height: r.height } : { x: 0, y: 0, width: 0, height: 0 };
  }

  function oninput() {
    typed = value;
    void shell.updateSuggestions(value, anchor());
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const pick = shell.suggestions[shell.suggestIndex];
    const target = pick ? pick.url : value;
    await shell.dismissSuggestions();
    input?.blur();
    void shell.go(target);
  }

  function keydown(e: KeyboardEvent) {
    const n = shell.suggestions.length;
    if (e.key === "ArrowDown" && n) {
      e.preventDefault();
      shell.suggestIndex = (shell.suggestIndex + 1) % n;
      value = shell.suggestions[shell.suggestIndex]?.url ?? value;
    } else if (e.key === "ArrowUp" && n) {
      e.preventDefault();
      shell.suggestIndex = shell.suggestIndex <= 0 ? -1 : shell.suggestIndex - 1;
      value = shell.suggestIndex < 0 ? typed : (shell.suggestions[shell.suggestIndex]?.url ?? typed);
    } else if (e.key === "Escape") {
      e.stopPropagation();
      if (shell.overlay === "suggest") {
        value = typed;
        void shell.dismissSuggestions();
      } else {
        value = url ? displayUrl(url) : "";
        input?.blur();
      }
    }
  }

  function blur() {
    focused = false;
    // Let a click on a suggestion land before the list closes.
    setTimeout(() => {
      if (!focused) void shell.dismissSuggestions();
    }, 150);
  }
</script>

<form class="address" class:compact bind:this={form} onsubmit={submit} role="search">
  {#if shortcut}
    <!-- Search shortcut typed (D-029): Enter searches this site. -->
    <span class="kw" data-nova="keyword-chip" title={`Enter: szukaj „${shortcut.query}” w ${shortcut.keyword.name}`}>{shortcut.keyword.name}</span>
  {:else}
  <span class="lead" title={isSecure(url) ? "Połączenie szyfrowane (HTTPS)" : undefined}>
    <Icon name={settingsPage ? "settings" : isSecure(url) ? "lock" : "globe"} />
  </span>
  {/if}
  <input
    bind:this={input}
    bind:value
    oninput={oninput}
    onfocus={() => {
      focused = true;
      typed = value;
      input?.select();
    }}
    onblur={blur}
    onkeydown={keydown}
    placeholder={`Wpisz adres lub szukaj w ${shell.settings?.search.engineName ?? "internecie"}`}
    aria-label="Adres lub wyszukiwanie"
    aria-autocomplete="list"
    aria-expanded={shell.overlay === "suggest"}
    aria-controls="suggestions"
    role="combobox"
    spellcheck="false"
    autocomplete="off"
  />
  {#if /^https?:/i.test(url)}
    {#if shell.show?.reader !== false}
    <button
      type="button"
      class="star"
      class:on={shell.overlay === "reader"}
      aria-pressed={shell.overlay === "reader"}
      aria-label="Tryb czytania (F9)"
      title="Tryb czytania (F9)"
      disabled={shell.readerBusy}
      onclick={() => shell.openReader()}
    >
      <Icon name="book" />
    </button>
    {/if}
    {#if shell.show?.shield !== false}
    <button
      type="button"
      class="star shield"
      class:on={shell.overlay === "shield"}
      aria-label={blockedLabel}
      title={blockedLabel}
      onclick={() => shell.openShield(anchor())}
    >
      <Icon name={shell.settings?.adblock.enabled === false ? "shieldOff" : "shield"} />
      {#if blocked > 0}<span class="count" aria-hidden="true">{blocked > 99 ? "99+" : blocked}</span>{/if}
    </button>
    {/if}
    {#if shell.show?.logins !== false}
    <button
      type="button"
      class="star"
      class:on={shell.overlay === "logins"}
      aria-label={`Zapisane loginy${shell.keyHint("passwords")}`}
      title={`Zapisane loginy${shell.keyHint("passwords")}`}
      onclick={() => shell.openLogins(anchor())}
    >
      <Icon name="key" />
    </button>
    {/if}
  {/if}
  {#if /^https?:/i.test(url)}
    <!-- Copy the address in one click (D-032): Ctrl+Shift+C belongs to the page's inspector, so it is a button. -->
    <button type="button" class="star" data-nova="copy-url" aria-label="Kopiuj adres" title="Kopiuj adres" onclick={copyUrl}><Icon name="copy" /></button>
  {/if}
  {#if url && shell.show?.bookmarkStar !== false}
    <button
      type="button"
      class="star"
      class:on={shell.activeBookmarked}
      aria-pressed={shell.activeBookmarked}
      aria-label={`${shell.activeBookmarked ? "Usuń z zakładek" : "Dodaj do zakładek"}${shell.keyHint("bookmark")}`}
      title={`${shell.activeBookmarked ? "Usuń z zakładek" : "Dodaj do zakładek"}${shell.keyHint("bookmark")}`}
      onclick={() => shell.toggleBookmark()}
    >
      <Icon name={shell.activeBookmarked ? "starFill" : "star"} />
    </button>
  {/if}
  {#if storeId && !installed}
    <button type="button" class="store" onclick={installFromPage}>Zainstaluj w NOVA</button>
  {/if}
</form>

<style>
  .address {
    display: flex; align-items: center; gap: 8px; height: 36px; padding: 0 4px 0 10px; min-width: 0;
    background: var(--field); border: 1px solid var(--line); border-radius: var(--radius-field);
  }
  .address.compact { height: 30px; }
  .address:focus-within { border-color: var(--accent); }
  .lead { color: var(--muted); display: grid; }
  input { flex: 1; min-width: 0; background: none; border: 0; outline: none; color: var(--text); }
  .kw {
    flex: none; max-width: 40%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding: 1px 8px;
    border-radius: 999px; font-size: 11.5px; font-weight: 600; background: var(--accent); color: var(--accent-ink);
    animation: kw-in calc(var(--dur) * 1.4) var(--ease-move);
  }
  @keyframes kw-in { from { opacity: 0; transform: scale(0.8); } }
  input::placeholder { color: var(--muted); }
  .star { width: 26px; height: 26px; border-radius: 6px; display: grid; place-items: center; color: var(--muted); flex: none; }
  .star:hover { background: var(--hover); color: var(--text); }
  .star.on { color: var(--accent); }
  .shield { position: relative; }
  .store {
    flex: none; height: 24px; padding: 0 10px; border-radius: 6px; font-size: 12px; font-weight: 600;
    background: var(--accent); color: var(--accent-ink);
  }
  .count {
    position: absolute; right: -2px; bottom: 0; min-width: 14px; height: 13px; padding: 0 3px; border-radius: 7px;
    background: var(--accent); color: var(--accent-ink); font-size: 9px; font-weight: 700; line-height: 13px;
    font-variant-numeric: tabular-nums; pointer-events: none;
  }
</style>
