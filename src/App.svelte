<script lang="ts">
  // Stage 2 foundation shell: a deliberately plain screen that exercises every IPC command and the
  // native content view. The real browser UI (sidebar, tabs, address bar) is Stage 3.
  import { onDestroy, onMount } from "svelte";
  import * as api from "./lib/api";
  import CaptionButtons from "./lib/components/CaptionButtons.svelte";
  import type { AppInfo } from "./lib/bindings/AppInfo";
  import type { CssRect } from "./lib/bindings/CssRect";
  import type { Profile } from "./lib/bindings/Profile";
  import type { Settings } from "./lib/bindings/Settings";
  import type { Theme } from "./lib/bindings/Theme";
  import type { ViewEvent } from "./lib/bindings/ViewEvent";

  let info = $state<AppInfo | null>(null);
  let settings = $state<Settings | null>(null);
  let profiles = $state<Profile[]>([]);
  let profileId = $state<string | null>(null);
  let newProfile = $state("");
  let address = $state("example.com");
  let view = $state<number | null>(null);
  let title = $state("");
  let status = $state("");
  let error = $state("");
  let events = $state<string[]>([]);
  let slot: HTMLDivElement | undefined = $state();

  const theme = $derived<Theme>(settings?.appearance.theme ?? "dark");

  function report(e: unknown) {
    const err = api.toApiError(e);
    error = `${err.code}: ${err.message}`;
  }

  function rect(): CssRect {
    const r = slot?.getBoundingClientRect();
    return r ? { x: r.left, y: r.top, width: r.width, height: r.height } : { x: 0, y: 0, width: 0, height: 0 };
  }

  function onEvent(e: ViewEvent) {
    if (e.view !== view) return;
    if (e.kind === "titleChanged") title = e.title;
    if (e.kind === "urlChanged") address = e.url;
    if (e.kind === "loading") status = "Loading…";
    if (e.kind === "loaded") status = e.success ? `Loaded (${e.httpStatus})` : `Failed (${e.httpStatus})`;
    if (e.kind === "crashed") status = "The page process crashed.";
    events = [`${e.kind}${"url" in e ? ` ${e.url}` : ""}${"reason" in e ? ` [${e.reason}]` : ""}`, ...events].slice(0, 8);
  }

  async function go(ev: SubmitEvent) {
    ev.preventDefault();
    error = "";
    try {
      if (view === null) view = await api.viewCreate(address, profileId, rect());
      else await api.viewNavigate(view, address);
    } catch (e) {
      report(e);
    }
  }

  async function closeView() {
    if (view === null) return;
    try {
      await api.viewClose(view);
      view = null;
      title = status = "";
    } catch (e) {
      report(e);
    }
  }

  async function setTheme(t: Theme) {
    try {
      settings = await api.settingsUpdate({ appearance: { theme: t } });
    } catch (e) {
      report(e);
    }
  }

  async function addProfile(ev: SubmitEvent) {
    ev.preventDefault();
    error = "";
    try {
      const p = await api.profileCreate(newProfile);
      profiles = [...profiles, p];
      newProfile = "";
    } catch (e) {
      report(e);
    }
  }

  async function removeProfile(p: Profile) {
    error = "";
    try {
      await api.profileDelete(p.id);
      profiles = profiles.filter((x) => x.id !== p.id);
      if (profileId === p.id) profileId = null;
    } catch (e) {
      report(e);
    }
  }

  let unlisten: (() => void) | undefined;
  let observer: ResizeObserver | undefined;

  onMount(async () => {
    unlisten = await api.onViewEvent(onEvent);
    try {
      [info, settings, profiles] = await Promise.all([api.appInfo(), api.settingsGet(), api.profilesList()]);
      profileId = profiles.find((p) => p.isDefault)?.id ?? null;
    } catch (e) {
      report(e);
    }
    observer = new ResizeObserver(() => {
      if (view !== null) api.viewSetBounds(view, rect()).catch(report);
    });
    if (slot) observer.observe(slot);
    await api.uiReady();
  });

  onDestroy(() => {
    unlisten?.();
    observer?.disconnect();
  });

  $effect(() => {
    document.documentElement.dataset.theme = theme;
  });
</script>

<main>
  <div class="titlebar">
    <span class="drag" data-tauri-drag-region>NOVA (powłoka testowa Etapu 2–3)</span>
    <CaptionButtons />
  </div>
  <header>
    <form class="bar" onsubmit={go}>
      <select bind:value={profileId} disabled={view !== null} aria-label="Profile">
        {#each profiles as p (p.id)}
          <option value={p.id}>{p.name}</option>
        {/each}
      </select>
      <input bind:value={address} aria-label="Address" spellcheck="false" autocomplete="off" />
      <button type="submit">{view === null ? "Open" : "Go"}</button>
      <button type="button" onclick={closeView} disabled={view === null}>Close view</button>
    </form>
    <div class="meta">
      <span>{title || "No page"}</span>
      <span>{status}</span>
      {#if error}<span class="error" role="alert">{error}</span>{/if}
    </div>
  </header>

  <div class="content" bind:this={slot}>
    <p>Content view area (native WebView2 controller is placed here)</p>
  </div>

  <footer>
    <section>
      <strong>NOVA {info?.version ?? "…"}</strong> · WebView2 {info?.webview2Version ?? "…"}
      {#if info?.settingsRecovered}<span class="error">Settings were unreadable; defaults in use.</span>{/if}
    </section>
    <section>
      Theme:
      {#each ["dark", "light", "system"] as const as t (t)}
        <button class:active={theme === t} onclick={() => setTheme(t)}>{t}</button>
      {/each}
    </section>
    <section>
      Profiles:
      {#each profiles as p (p.id)}
        <span class="chip" style:border-color={p.color}>
          {p.name}{#if !p.isDefault}<button aria-label={`Delete ${p.name}`} onclick={() => removeProfile(p)}>×</button>{/if}
        </span>
      {/each}
      <form onsubmit={addProfile}>
        <input bind:value={newProfile} placeholder="New profile" maxlength="40" aria-label="New profile name" />
        <button type="submit" disabled={!newProfile.trim()}>Add</button>
      </form>
    </section>
    <section class="events">{#each events as e, i (i)}<code>{e}</code>{/each}</section>
  </footer>
</main>

<style>
  :global(:root) {
    --bg: #15161a;
    --fg: #e8e8ec;
    --muted: #8a8b93;
    --line: #2a2b31;
    --accent: #7c6cff;
    font: 13px/1.4 "Segoe UI Variable", "Segoe UI", system-ui, sans-serif;
    color-scheme: dark;
  }
  :global(:root[data-theme="light"]) {
    --bg: #f6f6f8;
    --fg: #1b1c20;
    --muted: #63646b;
    --line: #dcdce2;
    color-scheme: light;
  }
  :global(body) {
    margin: 0;
    background: var(--bg);
    color: var(--fg);
  }
  main {
    display: grid;
    grid-template-rows: 32px auto 1fr auto;
    height: 100vh;
  }
  .titlebar {
    display: flex;
    align-items: stretch;
    border-bottom: 1px solid var(--line);
  }
  .drag {
    flex: 1;
    display: flex;
    align-items: center;
    padding-left: 12px;
    color: var(--muted);
    font-size: 12px;
    user-select: none;
  }
  header,
  footer {
    padding: 8px 12px;
    display: grid;
    gap: 6px;
  }
  header {
    border-bottom: 1px solid var(--line);
  }
  footer {
    border-top: 1px solid var(--line);
    grid-template-columns: 1fr 1fr;
  }
  .bar {
    display: flex;
    gap: 6px;
  }
  .bar input {
    flex: 1;
  }
  .meta {
    display: flex;
    gap: 12px;
    color: var(--muted);
    min-height: 18px;
  }
  .content {
    display: grid;
    place-items: center;
    color: var(--muted);
    min-height: 0;
  }
  input,
  select,
  button {
    font: inherit;
    color: inherit;
    background: transparent;
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 4px 8px;
  }
  button.active {
    border-color: var(--accent);
  }
  button:disabled {
    opacity: 0.5;
  }
  form {
    display: inline-flex;
    gap: 4px;
  }
  .chip {
    border: 1px solid;
    border-radius: 999px;
    padding: 1px 4px 1px 8px;
    margin-right: 4px;
  }
  .chip button {
    border: 0;
    padding: 0 4px;
  }
  .error {
    color: #ff6b6b;
  }
  .events {
    display: grid;
    color: var(--muted);
    font-size: 11px;
  }
</style>
