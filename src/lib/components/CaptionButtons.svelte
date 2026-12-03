<script lang="ts" module>
  // Layout switches unmount one instance and mount another; only the last one alive may clear the rects.
  let live = 0;
</script>

<script lang="ts">
  // Window caption buttons. Mouse input never reaches them: Windows hit-tests these rectangles natively
  // (Snap Layouts on maximize) and Rust pushes hover/pressed/maximized state here. Keyboard activation
  // (Tab + Enter/Space) still arrives in the webview and is handled with the window API.
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onDestroy, onMount } from "svelte";
  import * as api from "../api";
  import type { CaptionButton } from "../bindings/CaptionButton";
  import type { CaptionState } from "../bindings/CaptionState";

  let { vertical = false }: { vertical?: boolean } = $props();
  let cap = $state<CaptionState>({ hover: null, pressed: null, maximized: false });
  let box: HTMLDivElement | undefined = $state();
  const btn: Partial<Record<CaptionButton, HTMLButtonElement>> = {};

  function rectOf(el: HTMLElement | undefined) {
    const r = el?.getBoundingClientRect();
    return r ? { x: r.left, y: r.top, width: r.width, height: r.height } : null;
  }

  let frame = 0;
  function report() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      const [minimize, maximize, close] = [rectOf(btn.minimize), rectOf(btn.maximize), rectOf(btn.close)];
      const visible = box && box.offsetParent !== null && minimize && maximize && close;
      void api.windowSetCaptionButtons(visible ? { minimize, maximize, close } : null).catch(() => undefined);
    });
  }

  function keyActivate(b: CaptionButton, e: MouseEvent) {
    if (e.detail !== 0) return; // real mouse clicks are handled natively
    const w = getCurrentWindow();
    if (b === "minimize") void w.minimize();
    else if (b === "maximize") void w.toggleMaximize();
    else void w.close();
  }

  let unlisten: (() => void) | undefined;
  let ro: ResizeObserver | undefined;
  onMount(async () => {
    live++;
    unlisten = await api.onCaption((s) => (cap = s));
    ro = new ResizeObserver(report);
    if (box) ro.observe(box);
    ro.observe(document.documentElement);
    report();
  });
  onDestroy(() => {
    unlisten?.();
    ro?.disconnect();
    if (--live === 0) void api.windowSetCaptionButtons(null).catch(() => undefined);
  });
  $effect(() => {
    void vertical;
    report();
  });

  const labels: Record<CaptionButton, string> = { minimize: "Minimalizuj", maximize: "Maksymalizuj", close: "Zamknij" };
</script>

<div class="caps" class:vertical bind:this={box}>
  {#each ["minimize", "maximize", "close"] as const as b (b)}
    <button
      bind:this={btn[b]}
      class="cap {b}"
      class:hover={cap.hover === b}
      class:pressed={cap.pressed === b}
      aria-label={b === "maximize" && cap.maximized ? "Przywróć" : labels[b]}
      onclick={(e) => keyActivate(b, e)}
    >
      <svg viewBox="0 0 10 10" aria-hidden="true">
        {#if b === "minimize"}<path d="M1 5h8" />
        {:else if b === "maximize" && cap.maximized}<path d="M3 1h6v6M1 3h6v6H1z" />
        {:else if b === "maximize"}<rect x="1" y="1" width="8" height="8" rx="1" />
        {:else}<path d="m1 1 8 8M9 1 1 9" />{/if}
      </svg>
    </button>
  {/each}
</div>

<style>
  .caps { display: flex; align-self: stretch; flex: none; }
  .caps.vertical { flex-direction: column; }
  .cap {
    width: 46px; height: 32px; display: grid; place-items: center; border: 0; border-radius: 0;
    background: transparent; color: var(--text, currentColor); padding: 0;
  }
  .vertical .cap { width: 32px; height: 28px; border-radius: 6px; }
  .cap.hover { background: var(--hover, rgb(127 127 127 / 0.15)); }
  .cap.pressed { background: var(--surface, rgb(127 127 127 / 0.25)); }
  .cap.close.hover { background: #c42b1c; color: #fff; }
  .cap.close.pressed { background: #b22a1d; color: #fff; }
  .cap:focus-visible { outline: 2px solid var(--accent, #ff6b81); outline-offset: -2px; }
  svg { width: 10px; height: 10px; fill: none; stroke: currentColor; stroke-width: 1.1; }
</style>
