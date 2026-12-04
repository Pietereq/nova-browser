// NOVA's YouTube ad remover (D-029). Runs at document start, before YouTube's own scripts, on youtube.com only.
// YouTube serves its ads from the same servers as the videos, so request blocking cannot remove them. Instead
// the ad schedule is taken out of the player data before the player reads it:
//  - `ytInitialPlayerResponse` / `ytInitialData` set by the page's inline script,
//  - JSON parsed from `/youtubei/v1/player` and other responses (JSON.parse and Response.json).
// An ad that still starts is skipped (jumped to its end, skip button pressed), and ad slots in the feed,
// search results and next to the video are hidden with CSS. Nothing is sent anywhere.
(() => {
  "use strict";
  if (!/(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname)) return;
  if (window.__novaYt) return;
  Object.defineProperty(window, "__novaYt", { value: true });

  const AD_KEYS = ["adPlacements", "adSlots", "playerAds", "adBreakHeartbeatParams", "adBreakParams"];
  const isObj = (o) => o !== null && typeof o === "object";

  // Removes ad fields from a player response (and the responses nested in page data). Returns the same object.
  const prune = (o, depth = 0) => {
    if (!isObj(o) || depth > 4) return o;
    for (const k of AD_KEYS) if (k in o) delete o[k];
    if (isObj(o.playerResponse)) prune(o.playerResponse, depth + 1);
    if (Array.isArray(o)) for (const x of o) if (isObj(x) && isObj(x.playerResponse)) prune(x.playerResponse, depth + 1);
    return o;
  };
  const hasAds = (o) => isObj(o) && (AD_KEYS.some((k) => k in o) || isObj(o.playerResponse) || Array.isArray(o));

  // Page data assigned by inline scripts (`var ytInitialPlayerResponse = {...}` calls this setter).
  for (const name of ["ytInitialPlayerResponse"]) {
    let value;
    try {
      Object.defineProperty(window, name, {
        configurable: true,
        get: () => value,
        set: (v) => { value = prune(v); },
      });
    } catch { /* already defined: nothing to do */ }
  }

  // JSON parsed by the player. A Proxy keeps the native function's name and toString.
  JSON.parse = new Proxy(JSON.parse, {
    apply(target, self, args) {
      const r = Reflect.apply(target, self, args);
      return hasAds(r) ? prune(r) : r;
    },
  });
  if (typeof Response !== "undefined" && Response.prototype.json) {
    Response.prototype.json = new Proxy(Response.prototype.json, {
      apply(target, self, args) {
        return Reflect.apply(target, self, args).then((r) => (hasAds(r) ? prune(r) : r));
      },
    });
  }

  // Ad slots outside the player, and the player's own ad overlays.
  const css = [
    "ytd-ad-slot-renderer", "ytd-in-feed-ad-layout-renderer", "ytd-banner-promo-renderer", "ytd-statement-banner-renderer",
    "ytd-promoted-sparkles-web-renderer", "ytd-promoted-video-renderer", "ytd-display-ad-renderer", "ytd-compact-promoted-video-renderer",
    "ytd-action-companion-ad-renderer", "ytd-player-legacy-desktop-watch-ads-renderer", "ytd-engagement-panel-section-list-renderer[target-id='engagement-panel-ads']",
    "ytd-rich-item-renderer:has(> #content > ytd-ad-slot-renderer)", "ytd-reel-video-renderer:has(.ytd-ad-slot-renderer)",
    "#masthead-ad", "#player-ads", "#panels > ytd-ads-engagement-panel-content-renderer", ".ytd-merch-shelf-renderer",
    ".ytp-ad-overlay-container", ".ytp-ad-image-overlay", ".ytp-featured-product", "ytm-promoted-sparkles-web-renderer", "ad-slot-renderer",
  ].join(",\n") + " { display: none !important; }";
  const addStyle = () => {
    const s = document.createElement("style");
    s.dataset.nova = "yt";
    s.textContent = css;
    (document.head || document.documentElement).appendChild(s);
  };
  if (document.documentElement) addStyle();
  else document.addEventListener("readystatechange", addStyle, { once: true });

  // An ad that still plays: jump to its end and press the skip button.
  const SKIP = ".ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button, .ytp-ad-skip-button-container button";
  const skipAd = () => {
    const player = document.querySelector("#movie_player.ad-showing, .html5-video-player.ad-showing");
    if (!player) return;
    const v = player.querySelector("video");
    if (v) {
      // The same <video> plays the real video next, so only its position is touched (not mute or speed).
      if (Number.isFinite(v.duration) && v.duration > 0 && v.currentTime < v.duration - 0.1) v.currentTime = v.duration;
    }
    for (const b of document.querySelectorAll(SKIP)) b.click();
  };
  let queued = false;
  const onChange = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => { queued = false; skipAd(); });
  };
  const watch = () => {
    new MutationObserver(onChange).observe(document.documentElement, {
      subtree: true, childList: true, attributes: true, attributeFilter: ["class"],
    });
  };
  if (document.documentElement) watch();
  else document.addEventListener("readystatechange", watch, { once: true });
})();
