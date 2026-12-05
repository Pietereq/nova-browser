<script lang="ts">
  // Small stroke icon set used by the browser chrome.
  type Name =
    | "back" | "forward" | "reload" | "stop" | "lock" | "globe" | "settings" | "sidebar" | "plus" | "close" | "warning" | "info"
    | "star" | "starFill" | "clock" | "pin" | "reopen" | "folder" | "chevron" | "import"
    | "key" | "copy" | "eye" | "eyeOff" | "dice" | "trash" | "unlock" | "shield" | "shieldOff" | "puzzle" | "download" | "book" | "edit" | "brush"
    | "undo" | "redo" | "up" | "down" | "save" | "volume" | "muted" | "more" | "search" | "gauge" | "keyboard" | "user" | "library";
  let { name }: { name: Name } = $props();
</script>

<svg class="i" viewBox="0 0 16 16" aria-hidden="true">
  {#if name === "more"}<path class="dots" d="M3.5 8h.01M8 8h.01M12.5 8h.01" />
  {:else if name === "search"}<circle cx="7" cy="7" r="4.5" /><path d="m10.4 10.4 3.1 3.1" />
  {:else if name === "gauge"}<path d="M2.5 11.5a5.5 5.5 0 1 1 11 0" /><path d="m8 11.5 2.8-3.6" />
  {:else if name === "keyboard"}<rect x="1.8" y="4" width="12.4" height="8" rx="1.5" /><path d="M4.5 6.5h.01M7 6.5h.01M9.5 6.5h.01M12 6.5h-.5M5 9.5h6" />
  {:else if name === "user"}<circle cx="8" cy="5.8" r="2.8" /><path d="M2.8 13.5c.6-2.4 2.7-3.8 5.2-3.8s4.6 1.4 5.2 3.8" />
  {:else if name === "library"}<path d="M3 2.5v11M6 2.5v11M9 3.2l3.6 10" />
  {:else if name === "undo"}<path d="M5.5 4 3 6.5 5.5 9" /><path d="M3 6.5h6.5a3.5 3.5 0 0 1 0 7H7" />
  {:else if name === "redo"}<path d="M10.5 4 13 6.5 10.5 9" /><path d="M13 6.5H6.5a3.5 3.5 0 0 0 0 7H9" />
  {:else if name === "up"}<path d="m4 10 4-4 4 4" />
  {:else if name === "down"}<path d="m4 6 4 4 4-4" />
  {:else if name === "save"}<path d="M3.5 3.5h7l2 2v7h-9z" /><path d="M5.5 3.5v3h4v-3M5.5 12.5v-3h5v3" />
  {:else if name === "back"}<path d="M10 3 5 8l5 5" />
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
  {:else if name === "import"}<path d="M8 2.5v7.5M5 7l3 3 3-3M3 12.5h10" />
  {:else if name === "key"}<circle cx="5.5" cy="10.5" r="3" /><path d="m7.6 8.4 5.4-5.4M11 5l1.6 1.6M9.6 6.4l1.2 1.2" />
  {:else if name === "copy"}<rect x="5.5" y="5.5" width="8" height="8" rx="1.5" /><path d="M10.5 5.5V4A1.5 1.5 0 0 0 9 2.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5" />
  {:else if name === "eye"}<path d="M1.8 8S4 3.8 8 3.8 14.2 8 14.2 8 12 12.2 8 12.2 1.8 8 1.8 8z" /><circle cx="8" cy="8" r="2" />
  {:else if name === "eyeOff"}<path d="M1.8 8S4 3.8 8 3.8 14.2 8 14.2 8 12 12.2 8 12.2 1.8 8 1.8 8z" /><path d="m3 13 10-10" />
  {:else if name === "dice"}<rect x="2.5" y="2.5" width="11" height="11" rx="2.5" /><path d="M5.6 5.6v.1M10.4 5.6v.1M8 8v.1M5.6 10.4v.1M10.4 10.4v.1" />
  {:else if name === "trash"}<path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5" />
  {:else if name === "unlock"}<rect x="3.5" y="7" width="9" height="6.5" rx="1.5" /><path d="M5.5 7V5a2.5 2.5 0 0 1 4.8-1" />
  {:else if name === "shield"}<path d="M8 1.8 13 3.6v4c0 3.1-2.1 5.4-5 6.6-2.9-1.2-5-3.5-5-6.6v-4z" />
  {:else if name === "shieldOff"}<path d="M8 1.8 13 3.6v4c0 3.1-2.1 5.4-5 6.6-2.9-1.2-5-3.5-5-6.6v-4z" /><path d="m2.5 13.5 11-11" />
  {:else if name === "download"}<path d="M8 2.5v8M4.8 7.5 8 10.7l3.2-3.2M3 13.5h10" />
  {:else if name === "book"}<path d="M2.5 3.5h3.5A2 2 0 0 1 8 5.5v8a1.5 1.5 0 0 0-1.5-1.5h-4zM13.5 3.5H10a2 2 0 0 0-2 2v8a1.5 1.5 0 0 1 1.5-1.5h4z" />
  {:else if name === "edit"}<path d="M10.5 3 13 5.5 6 12.5H3.5V10z" />
  {:else if name === "brush"}<path d="M13.5 2.5 7.2 8.8" /><path d="M6.2 8.6c-1.6 0-2.7 1.1-2.7 2.6 0 1.2-.6 1.9-1.5 2.3 1 .5 2.1.6 3.2.6 2 0 3.3-1.3 3.3-3.1 0-.6-.1-1-.3-1.3z" />
  {:else if name === "volume"}<path d="M2.5 6h2.5L8.5 3v10L5 10H2.5z" /><path d="M10.5 5.5a3.5 3.5 0 0 1 0 5M12.3 3.8a6 6 0 0 1 0 8.4" />
  {:else if name === "muted"}<path d="M2.5 6h2.5L8.5 3v10L5 10H2.5z" /><path d="m10.5 6 3.5 4M14 6l-3.5 4" />
  {:else if name === "puzzle"}<path d="M2.5 5.5h2.6a1.6 1.6 0 1 1 3.2 0h2.6v2.6a1.6 1.6 0 1 1 0 3.2v2.6h-8.4z" />{/if}
</svg>

<style>
  .fill { fill: currentColor; }
  .dots { stroke-width: 2.4; stroke-linecap: round; }
</style>
