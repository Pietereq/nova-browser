<script lang="ts">
  // The newest downloads at the bottom of the sidebar, as in Zen (D-032): file, size and site at a glance; a click
  // opens a finished file, anything else opens the downloads panel. Only today's downloads, at most two.
  import * as api from "../api";
  import { fileName, formatBytes } from "../downloads";
  import { hostOf } from "../messages";
  import { shell } from "../shell.svelte";
  import Icon from "./Icon.svelte";

  const DAY = 24 * 60 * 60;
  const recent = $derived(
    shell.downloads
      .filter((d) => d.status === "in_progress" || d.status === "paused" || (d.status === "completed" && Date.now() / 1000 - (d.finishedAt ?? d.startedAt) < DAY))
      .slice(0, 2),
  );
  const ext = (path: string) => (fileName(path).split(".").pop() ?? "").slice(0, 4).toUpperCase();

  async function open(d: (typeof recent)[number]) {
    const p = shell.activeProfile;
    if (d.status === "completed" && p) {
      try {
        await api.downloadOpen(p.id, d.id);
        return;
      } catch (e) {
        shell.showError(e);
      }
    }
    await shell.switchOverlay("downloads");
  }
</script>

{#if recent.length && shell.show?.downloads !== false}
  <div class="recent" data-nova="recent-downloads" aria-label="Ostatnio pobrane">
    {#each recent as d (d.id)}
      {@const pct = d.total ? Math.min(100, (d.received / d.total) * 100) : null}
      <button class="dl" title={`${fileName(d.path)}\n${d.status === "completed" ? "Kliknij, aby otworzyć" : "Pokaż pobrane"}`} onclick={() => open(d)}>
        <span class="file" aria-hidden="true">{ext(d.path) || "?"}</span>
        <span class="txt">
          <span class="name">{fileName(d.path)}</span>
          <span class="meta">{d.status === "completed" ? formatBytes(d.total ?? d.received) : d.status === "paused" ? "Wstrzymane" : `${formatBytes(d.received)}${pct !== null ? ` · ${Math.round(pct)}%` : ""}`} — {hostOf(d.url)}</span>
          {#if d.status !== "completed"}<span class="bar"><span style:width="{pct ?? 30}%" class:indet={pct === null}></span></span>{/if}
        </span>
        {#if d.status === "completed"}<Icon name="chevron" />{/if}
      </button>
    {/each}
  </div>
{/if}

<style>
  .recent { display: flex; flex-direction: column; gap: 2px; padding-top: 4px; }
  .dl { display: flex; align-items: center; gap: 10px; padding: 6px 8px; border-radius: 8px; text-align: left; min-width: 0; }
  .dl:hover { background: var(--hover); }
  .dl > :global(svg) { color: var(--muted); opacity: 0; transition: opacity var(--dur) var(--ease); }
  .dl:hover > :global(svg) { opacity: 1; }
  .file {
    width: 26px; height: 30px; border-radius: 4px; flex: none; display: grid; place-items: end center; padding-bottom: 3px;
    background: var(--surface); border: 1px solid var(--line); font-size: 8px; font-weight: 700; color: var(--accent);
  }
  .txt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .name, .meta { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .name { font-size: 12.5px; }
  .meta { font-size: 11px; color: var(--muted); }
  .bar { height: 3px; border-radius: 2px; background: var(--line); overflow: hidden; margin-top: 2px; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 0.3s; }
  .bar .indet { animation: slide 1.2s linear infinite; }
  @keyframes slide { from { transform: translateX(-100%); } to { transform: translateX(330%); } }
</style>
