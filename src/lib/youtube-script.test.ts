// The YouTube ad remover (crates/nova-adblock/src/youtube.js, D-029) run in a bare JS context with a stub DOM.
import { describe, expect, it } from "vitest";
import vm from "node:vm";
import script from "../../crates/nova-adblock/src/youtube.js?raw";

type Ctx = Record<string, unknown> & { styles: string[] };

// JSON.parse as the page would call it (the context's own JSON), the result brought back as plain data.
const parse = (c: Ctx, text: string) => JSON.parse(vm.runInContext(`JSON.stringify(JSON.parse(${JSON.stringify(text)}))`, c));

function run(hostname: string): Ctx {
  const styles: string[] = [];
  const el = { appendChild: (s: { textContent: string }) => styles.push(s.textContent) };
  const ctx = {
    location: { hostname },
    styles,
    document: {
      documentElement: el,
      head: el,
      createElement: () => ({ dataset: {}, textContent: "" }),
      addEventListener: () => {},
      querySelector: () => null,
      querySelectorAll: () => [],
    },
    MutationObserver: class { observe() {} },
    requestAnimationFrame: (f: () => void) => f(),
  } as unknown as Ctx;
  (ctx as Record<string, unknown>).window = ctx;
  vm.createContext(ctx);
  vm.runInContext(script, ctx);
  return ctx;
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
    const c = run("www.youtube.com");
    const r = parse(c, JSON.stringify(response()));
    expect(r.adPlacements).toBeUndefined();
    expect(r.playerAds).toBeUndefined();
    expect(r.adSlots).toBeUndefined();
    expect(r.streamingData.formats).toEqual([1]);
    const nested = parse(c, JSON.stringify([{ playerResponse: response() }]));
    expect(nested[0].playerResponse.adPlacements).toBeUndefined();
    expect(parse(c, "[1,2]")).toEqual([1, 2]);
  });

  it("strips the inline ytInitialPlayerResponse", () => {
    const c = run("m.youtube.com");
    vm.runInContext(`var ytInitialPlayerResponse = ${JSON.stringify(response())};`, c);
    const r = JSON.parse(vm.runInContext("JSON.stringify(ytInitialPlayerResponse)", c));
    expect(r.playerAds).toBeUndefined();
    expect(r.videoDetails.videoId).toBe("x");
  });

  it("hides ad slots with CSS", () => {
    const c = run("www.youtube.com");
    expect(c.styles.join("")).toContain("ytd-ad-slot-renderer");
  });

  it("does nothing on other sites", () => {
    const c = run("notyoutube.com");
    expect(parse(c, JSON.stringify(response())).adPlacements).toHaveLength(1);
    expect(c.styles).toHaveLength(0);
  });
});
