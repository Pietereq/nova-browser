// The YouTube ad remover (crates/nova-adblock/src/youtube.js, D-029) run against stub page globals.
import { describe, expect, it } from "vitest";
import script from "../../crates/nova-adblock/src/youtube.js?raw";

type Page = { window: Record<string, unknown>; JSON: { parse: (t: string) => any; stringify: typeof JSON.stringify }; styles: string[] };

// The script reads only these globals; each run gets fresh ones (its own JSON object, so the real one stays intact).
function run(hostname: string): Page {
  const styles: string[] = [];
  const el = { appendChild: (s: { textContent: string }) => styles.push(s.textContent) };
  const document = {
    documentElement: el,
    head: el,
    createElement: () => ({ dataset: {}, textContent: "" }),
    addEventListener: () => {},
    querySelector: () => null,
    querySelectorAll: () => [],
  };
  const window: Record<string, unknown> = {};
  const json = { parse: JSON.parse, stringify: JSON.stringify };
  const names = ["window", "location", "document", "JSON", "Response", "MutationObserver", "requestAnimationFrame"];
  const args = [window, { hostname }, document, json, undefined, class { observe() {} }, (f: () => void) => f()];
  new Function(...names, script)(...args);
  return { window, JSON: json, styles };
}

const response = () => ({
  videoDetails: { videoId: "x" },
  streamingData: { formats: [1] },
  adPlacements: [{ ad: 1 }],
  playerAds: [{ ad: 2 }],
  adSlots: [{ ad: 3 }],
});

describe("youtube ad remover", () => {
  it("strips ad fields from JSON the player parses, keeping the video", () => {
    const p = run("www.youtube.com");
    const r = p.JSON.parse(JSON.stringify(response()));
    expect(r.adPlacements).toBeUndefined();
    expect(r.playerAds).toBeUndefined();
    expect(r.adSlots).toBeUndefined();
    expect(r.streamingData.formats).toEqual([1]);
    const nested = p.JSON.parse(JSON.stringify([{ playerResponse: response() }]));
    expect(nested[0].playerResponse.adPlacements).toBeUndefined();
    expect(p.JSON.parse("[1,2]")).toEqual([1, 2]);
  });

  it("strips the inline ytInitialPlayerResponse", () => {
    const p = run("m.youtube.com");
    p.window.ytInitialPlayerResponse = response(); // what `var ytInitialPlayerResponse = {...}` does
    const r = p.window.ytInitialPlayerResponse as Record<string, any>;
    expect(r.playerAds).toBeUndefined();
    expect(r.videoDetails.videoId).toBe("x");
  });

  it("hides ad slots with CSS", () => {
    expect(run("www.youtube.com").styles.join("")).toContain("ytd-ad-slot-renderer");
  });

  it("does nothing on other sites", () => {
    const p = run("notyoutube.com");
    expect(p.JSON.parse(JSON.stringify(response())).adPlacements).toHaveLength(1);
    expect(p.styles).toHaveLength(0);
  });
});
