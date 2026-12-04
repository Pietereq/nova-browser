<script lang="ts">
  // Small stroke icon set used by the browser chrome.
  type Name =
    | "back" | "forward" | "reload" | "stop" | "lock" | "globe" | "settings" | "sidebar" | "plus" | "close" | "warning" | "info"
    | "star" | "starFill" | "clock" | "pin" | "reopen" | "folder" | "chevron" | "import";
  let { name }: { name: Name } = $props();
</script>

<svg class="i" viewBox="0 0 16 16" aria-hidden="true">
  {#if name === "back"}<path d="M10 3 5 8l5 5" />
  {:else if name === "forward"}<path d="m6 3 5 5-5 5" />
  {:else if name === "reload"}<path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5V5h-2.5" />
  {:else if name === "stop"}<path d="m4 4 8 8M12 4l-8 8" />
  {:else if name === "lock"}<rect x="3.5" y="7" width="9" height="6.5" rx="1.5" /><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" />
  {:else if name === "globe"}<circle cx="8" cy="8" r="5.5" /><path d="M2.5 8h11M8 2.5c2 2 2 9 0 11M8 2.5c-2 2-2 9 0 11" />
  {:else if name === "settings"}<circle cx="8" cy="8" r="2.2" /><path d="M8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M3.6 12.4l1.1-1.1M11.3 4.7l1.1-1.1" />
  {:else if name === "sidebar"}<rect x="2" y="2.5" width="12" height="11" rx="2" /><path d="M6 2.5v11" />
  {:else if name === "plus"}<path d="M8 3v10M3 8h10" />
  {:else if name === "close"}<path d="m4 4 8 8M12 4l-8 8" />
  {:else if name === "warning"}<path d="M8 2.5 14 13H2zM8 6.5v3M8 11.2v.1" />
  {:else if name === "info"}<circle cx="8" cy="8" r="5.5" /><path d="M8 7.2v3.6M8 5.2v.1" />
  {:else if name === "star"}<path d="m8 2 1.8 3.8 4.2.5-3.1 2.9.8 4.1L8 11.3l-3.7 2 .8-4.1L2 6.3l4.2-.5z" />
  {:else if name === "starFill"}<path class="fill" d="m8 2 1.8 3.8 4.2.5-3.1 2.9.8 4.1L8 11.3l-3.7 2 .8-4.1L2 6.3l4.2-.5z" />
  {:else if name === "clock"}<circle cx="8" cy="8" r="5.5" /><path d="M8 5v3.2l2.2 1.4" />
  {:else if name === "pin"}<path d="M6 2.5h4M7 2.5v4L4.5 9h7L9 6.5v-4M8 9v4.5" />
  {:else if name === "reopen"}<path d="M3 8a5 5 0 1 0 1.5-3.6M3 2.5V5h2.5" />
  {:else if name === "folder"}<path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h2.8l1.4 1.5h4.8A1.5 1.5 0 0 1 14 6v5.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5z" />
  {:else if name === "chevron"}<path d="m6 4 4 4-4 4" />
  {:else if name === "import"}<path d="M8 2.5v7.5M5 7l3 3 3-3M3 12.5h10" />{/if}
</svg>

<style>
  .fill { fill: currentColor; }
</style>
