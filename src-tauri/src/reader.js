// NOVA reading mode extractor (Stage 11, D-024). Runs in the page; returns plain text blocks only, never HTML,
// so nothing from the page can run in NOVA's UI. Heuristic: the element whose paragraphs hold the most text,
// with link-heavy and boilerplate parts (navigation, comments, share bars) left out.
(() => {
  const SKIP_TAGS = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "NAV", "ASIDE", "FOOTER", "FORM", "BUTTON", "SVG", "CANVAS",
    "IFRAME", "SELECT", "TEXTAREA", "INPUT", "TEMPLATE", "DIALOG", "MENU"]);
  const JUNK = /(^|[\s_-])(comment|comments|share|sharing|social|related|recommend|promo|advert|ads?|sponsor|cookie|consent|newsletter|subscribe|signup|popup|modal|banner|breadcrumb|sidebar|footer|menu|nav|pagination|tags?|meta|author-bio|toolbar)([\s_-]|$)/i;
  const MAX_BLOCKS = 1500;

  const text = (el) => (el.innerText || el.textContent || "").replace(/\s+/g, " ").trim();
  const hidden = (el) => {
    if (el.hidden || el.getAttribute("aria-hidden") === "true") return true;
    const s = getComputedStyle(el);
    return s.display === "none" || s.visibility === "hidden";
  };
  const junk = (el) => JUNK.test(`${el.id} ${typeof el.className === "string" ? el.className : ""} ${el.getAttribute("role") || ""}`);
  const linkDensity = (el) => {
    const all = text(el).length || 1;
    let links = 0;
    for (const a of el.querySelectorAll("a")) links += text(a).length;
    return links / all;
  };

  // Score candidates: parents of paragraphs collect their text, grandparents half of it.
  const scores = new Map();
  for (const p of document.querySelectorAll("p, pre, blockquote")) {
    const len = text(p).length;
    if (len < 40) continue;
    const add = (el, f) => el && el !== document.documentElement && scores.set(el, (scores.get(el) || 0) + len * f + 1);
    add(p.parentElement, 1);
    add(p.parentElement && p.parentElement.parentElement, 0.5);
  }
  for (const el of document.querySelectorAll("article, main, [role=main], [itemprop=articleBody]")) {
    scores.set(el, (scores.get(el) || 0) * 1.25 + 50);
  }
  let best = null;
  let bestScore = 0;
  for (const [el, s] of scores) {
    if (junk(el) && el.tagName !== "ARTICLE" && el.tagName !== "MAIN") continue;
    const score = s * (1 - Math.min(0.9, linkDensity(el)));
    if (score > bestScore) {
      best = el;
      bestScore = score;
    }
  }
  // A root that is only a small part of its parent's article text: climb to include sibling sections.
  if (best && best.parentElement && best.parentElement.tagName === "ARTICLE") best = best.parentElement;

  const meta = (sel) => document.querySelector(sel)?.getAttribute("content")?.trim() || "";
  const h1 = document.querySelector("h1");
  const title = meta('meta[property="og:title"]') || (h1 && text(h1)) || document.title || "";
  const byline = meta('meta[name="author"]') || meta('meta[property="article:author"]') ||
    (document.querySelector('[rel="author"], [itemprop="author"], .byline, .author') && text(document.querySelector('[rel="author"], [itemprop="author"], .byline, .author'))) || "";
  const published = meta('meta[property="article:published_time"]') ||
    document.querySelector("time[datetime]")?.getAttribute("datetime") || "";
  const out = { title, byline: byline.slice(0, 200), published, site: location.hostname, lang: document.documentElement.lang || "", blocks: [] };
  if (!best) return JSON.stringify(out);

  const push = (kind, t) => {
    if (out.blocks.length >= MAX_BLOCKS) return;
    t = kind === "pre" ? t : t.replace(/\s+/g, " ").trim();
    if (!t) return;
    // The article's own title repeated as the first heading is shown once.
    if (!out.blocks.length && kind.startsWith("h") && t === title.trim()) return;
    out.blocks.push({ kind, text: t });
  };
  const walk = (el) => {
    for (const c of el.children) {
      if (SKIP_TAGS.has(c.tagName) || hidden(c)) continue;
      if (c !== best && junk(c) && !/^(P|H[1-6]|LI|BLOCKQUOTE|PRE)$/.test(c.tagName)) continue;
      const tag = c.tagName;
      if (/^H[1-6]$/.test(tag)) push(tag === "H1" || tag === "H2" ? "h2" : "h3", text(c));
      else if (tag === "P") {
        if (linkDensity(c) < 0.8) push("p", text(c));
      } else if (tag === "LI") {
        if (linkDensity(c) < 0.6) push("li", text(c));
      } else if (tag === "BLOCKQUOTE") push("quote", text(c));
      else if (tag === "PRE") push("pre", (c.innerText || c.textContent || "").replace(/\s+$/, ""));
      else if (tag === "FIGCAPTION") push("caption", text(c));
      else if (tag === "IMG" || tag === "PICTURE" || tag === "VIDEO") continue;
      else if (tag === "TABLE") push("p", text(c));
      else if (c.children.length) walk(c);
      else if (/^(DIV|SPAN|SECTION)$/.test(tag) && text(c).length > 80) push("p", text(c));
    }
  };
  walk(best);
  return JSON.stringify(out);
})()
