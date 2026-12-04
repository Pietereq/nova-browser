<script lang="ts">
  // Downloads of the active profile (D-024): progress, pause/resume/cancel, open, show in folder, remove.
  import * as api from "../api";
  import type { Download } from "../bindings/Download";
  import { fileName, formatBytes, formatEta, reasonText } from "../downloads";
  import { displayUrl } from "../messages";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  const profile = $derived(shell.activeProfile);
  let error = $state("");
  let first: HTMLButtonElement | undefined = $state();
  $effect(() => first?.focus());
  $effect(() => {
    void profile?.id;
    void shell.loadDownloads();
  });

  // Speed per download from the last two progress updates (not reactive state: only read while rendering).
  const samples = new Map<number, { at: number; got: number; speed: number }>();
  function speedOf(d: Download): number {
    const now = performance.now();
    const s = samples.get(d.id);
    if (!s) {
      samples.set(d.id, { at: now, got: d.received, speed: 0 });
      return 0;
    }
    if (d.received !== s.got && now - s.at > 200) {
      const fresh = ((d.received - s.got) * 1000) / (now - s.at);
      s.speed = s.speed ? s.speed * 0.6 + fresh * 0.4 : fresh;
      s.at = now;
      s.got = d.received;
    }
    return s.speed;
  }

  function detail(d: Download): string {
    switch (d.status) {
      case "in_progress": {
        const speed = speedOf(d);
        const size = d.total ? `${formatBytes(d.received)} z ${formatBytes(d.total)}` : formatBytes(d.received);
        const eta = d.total ? formatEta(d.total - d.received, speed) : null;
        return [size, speed ? `${formatBytes(speed)}/s` : "", eta ? `zostało ${eta}` : ""].filter(Boolean).join(", ");
      }
      case "paused":
        return `Wstrzymane, ${d.total ? `${formatBytes(d.received)} z ${formatBytes(d.total)}` : formatBytes(d.received)}`;
      case "completed":
        return formatBytes(d.total ?? d.received);
      case "canceled":
        return "Anulowane";
      default:
        return reasonText(d.reason);
    }
  }

  async function run(p: Promise<unknown>) {
    try {
      await p;
      error = "";
    } catch (e) {
      error = api.toApiError(e).message;
    }
  }

  const open = (d: Download) => profile && run(api.downloadOpen(profile.id, d.id));
  const show = (d: Download) => profile && run(api.downloadShow(profile.id, d.id));
  async function remove(d: Download) {
    if (!profile) return;
    await run(api.downloadRemove(profile.id, d.id));
    shell.downloads = shell.downloads.filter((x) => x.id !== d.id);
  }
  async function clear() {
    if (!profile) return;
    await run(api.downloadsClear(profile.id));
    await shell.loadDownloads();
  }
  const control = (d: Download, c: "pause" | "resume" | "cancel") => profile && run(api.downloadControl(profile.id, d.id, c));

  const finished = $derived(shell.downloads.some((d) => d.status !== "in_progress" && d.status !== "paused"));
  const time = (ms: number) =>
    new Date(ms).toLocaleString("pl-PL", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
</script>

<div class="panel" role="dialog" aria-modal="true" aria-labelledby="downloads-title">
  <header>
    <h2 id="downloads-title">Pobrane</h2>
    {#if profile}<span class="who"><span class="dot" style:background={profile.color}></span>{profile.name}</span>{/if}
    <button bind:this={first} class="icon-btn" aria-label="Zamknij pobrane" onclick={() => shell.closeOverlay()}><Icon name="close" /></button>
  </header>
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  <ul class="list">
    {#each shell.downloads as d (d.id)}
      {@const ratio = d.total ? Math.min(1, d.received / d.total) : null}
      <li class="item" class:done={d.status === "completed"} class:bad={d.status === "failed" || d.status === "canceled"} data-status={d.status}>
        <div class="main">
          {#if d.status === "completed"}
            <button class="name link" title={d.path} onclick={() => open(d)}>{fileName(d.path)}</button>
          {:else}
            <span class="name" title={d.path}>{fileName(d.path)}</span>
          {/if}
          <span class="meta">{detail(d)}</span>
          <span class="src" title={d.url}>{displayUrl(d.url)} · {time(d.startedAt)}</span>
          {#if d.status === "in_progress" || d.status === "paused"}
            <div class="bar" class:indeterminate={ratio === null} class:paused={d.status === "paused"} role="progressbar"
              aria-label={`Postęp: ${fileName(d.path)}`} aria-valuemin="0" aria-valuemax="100" aria-valuenow={ratio === null ? undefined : Math.round(ratio * 100)}>
              <span style:width={ratio === null ? undefined : `${ratio * 100}%`}></span>
            </div>
          {/if}
        </div>
        <div class="actions">
          {#if d.status === "in_progress"}
            <button onclick={() => control(d, "pause")}>Wstrzymaj</button>
            <button onclick={() => control(d, "cancel")}>Anuluj</button>
          {:else if d.status === "paused"}
            <button onclick={() => control(d, "resume")}>Wznów</button>
            <button onclick={() => control(d, "cancel")}>Anuluj</button>
          {:else}
            <button class="icon-btn" aria-label={`Pokaż w folderze: ${fileName(d.path)}`} title="Pokaż w folderze" onclick={() => show(d)}><Icon name="folder" /></button>
            <button class="icon-btn" aria-label={`Usuń z listy: ${fileName(d.path)}`} title="Usuń z listy (plik zostaje)" onclick={() => remove(d)}><Icon name="close" /></button>
          {/if}
        </div>
      </li>
    {:else}
      <li class="empty">Nic jeszcze nie pobrano w tym profilu.</li>
    {/each}
  </ul>
  <footer>
    <span>Pliki trafiają do folderu Pobrane. Usunięcie z listy nie usuwa pliku.</span>
    <button onclick={clear} disabled={!finished}>Wyczyść zakończone</button>
  </footer>
</div>

<style>
  .panel {
    position: fixed; z-index: 42; left: 50%; top: 50%; translate: -50% -50%; width: min(640px, calc(100vw - 32px));
    height: min(600px, calc(100vh - 48px)); display: flex; flex-direction: column; gap: 8px;
    background: var(--chrome); border: 1px solid var(--line); border-radius: var(--radius-panel); box-shadow: var(--shadow);
    padding: 8px 16px 12px; user-select: text;
  }
  header { display: flex; align-items: center; gap: 10px; }
  h2 { font-size: 18px; font-weight: 600; margin: 8px 0; flex: 1; }
  .who { display: flex; align-items: center; gap: 6px; color: var(--muted); }
  .dot { width: 10px; height: 10px; border-radius: 50%; }
  .list { flex: 1; overflow: auto; min-height: 0; list-style: none; margin: 0; padding: 0; }
  .item { display: flex; align-items: center; gap: 10px; padding: 8px 6px; border-radius: 8px; }
  .item + .item { border-top: 1px solid var(--line); }
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .name { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; text-align: left; }
  .link:hover { color: var(--accent); text-decoration: underline; }
  .bad .name { color: var(--muted); text-decoration: line-through; font-weight: 500; }
  .meta { font-size: 12px; font-variant-numeric: tabular-nums; }
  .bad .meta { color: var(--danger); }
  .src { color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .bar { height: 4px; border-radius: 2px; background: var(--hover); overflow: hidden; margin-top: 4px; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 0.3s; }
  .bar.paused span { background: var(--muted); }
  .bar.indeterminate span { width: 30%; animation: slide 1.2s ease-in-out infinite; }
  @keyframes slide { from { translate: -100% 0; } to { translate: 340% 0; } }
  @media (prefers-reduced-motion: reduce) { .bar.indeterminate span { animation: none; width: 100%; opacity: 0.5; } }
  .actions { display: flex; gap: 4px; flex: none; }
  .actions button:not(.icon-btn) { padding: 4px 10px; border-radius: 8px; border: 1px solid var(--line); font-size: 12px; }
  .actions button:not(.icon-btn):hover { background: var(--hover); }
  .empty { color: var(--muted); text-align: center; margin-top: 40px; }
  .err { color: var(--danger); margin: 0; }
  footer { display: flex; align-items: center; gap: 10px; border-top: 1px solid var(--line); padding-top: 10px; }
  footer span { flex: 1; color: var(--muted); font-size: 12px; }
  footer button { padding: 6px 12px; border-radius: 8px; border: 1px solid var(--line); }
  footer button:disabled { opacity: 0.4; cursor: default; }
</style>
