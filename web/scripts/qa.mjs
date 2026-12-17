#!/usr/bin/env node
// Browser QA of the production build (out/), served locally.
//   pnpm build && node scripts/qa.mjs [--shots]
// Checks per viewport: no console errors, no horizontal overflow, one h1,
// headline and CTA inside the first screen, every in-page link has a target,
// touch targets. Then the demo flow, keyboard path, mobile menu and Reduced
// Motion. Screenshots go to qa/ (git-ignored) with --shots.
import { spawn } from "node:child_process";
import { mkdirSync, readdirSync, existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { createRequire } from "node:module";

const sharp = createRequire(createRequire(import.meta.url).resolve("next/package.json"))("sharp");
const lum = (r, g, b) => {
  const c = (v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  return 0.2126 * c(r) + 0.7152 * c(g) + 0.0722 * c(b);
};
const ratio = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
/** Contrast of each hero text against the photo under it: text hidden, every pixel of its box sampled; reports the 2nd percentile (the worst spots, minus stray pixels). */
async function heroContrast(page) {
  const boxes = await page.evaluate(() =>
    [".hero-kicker", ".hero-line:not(.accent)", ".hero-line.accent", ".hero-lede"].map((sel) => {
      const el = document.querySelector(sel);
      if (!el) return null;
      const range = document.createRange();
      range.selectNodeContents(el);
      const r = range.getBoundingClientRect();
      const m = getComputedStyle(el).color.match(/\d+(\.\d+)?/g).map(Number);
      return { sel, x: r.left, y: r.top + window.scrollY, w: r.width, h: r.height, rgb: m.slice(0, 3) };
    }).filter(Boolean),
  );
  await page.addStyleTag({ content: ".hero-inner *{color:transparent!important;text-shadow:none!important}.hero-actions{visibility:hidden}" });
  const out = [];
  for (const b of boxes) {
    const png = await page.screenshot({ clip: { x: Math.max(0, b.x), y: b.y, width: b.w, height: b.h } });
    const { data, info } = await sharp(png).raw().toBuffer({ resolveWithObject: true });
    const t = lum(...b.rgb);
    const rs = [];
    for (let i = 0; i < data.length; i += info.channels) rs.push(ratio(t, lum(data[i], data[i + 1], data[i + 2])));
    rs.sort((a, c) => a - c);
    out.push({ sel: b.sel, worst: rs[Math.floor(rs.length * 0.02)], median: rs[Math.floor(rs.length / 2)] });
  }
  await page.evaluate(() => document.querySelectorAll("style").forEach((st) => st.textContent?.includes("color:transparent!important") && st.remove()));
  return out;
}

const shots = process.argv.includes("--shots");
const PORT = 3217;
const SITE = `http://127.0.0.1:${PORT}/`;
const out = new URL("../qa/", import.meta.url).pathname;
mkdirSync(out, { recursive: true });

function chromePath() {
  if (process.env.CHROME_PATH) return process.env.CHROME_PATH;
  const base = join(homedir(), "Library/Caches/ms-playwright");
  const dirs = existsSync(base) ? readdirSync(base).filter((d) => /^chromium-\d+$/.test(d)).sort() : [];
  const last = dirs.at(-1);
  if (!last) throw new Error("no Chromium: set CHROME_PATH");
  return join(base, last, "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing");
}

const results = [];
const check = (name, ok, detail = "") => {
  results.push({ name, ok, detail });
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${detail ? ` — ${detail}` : ""}`);
};

const server = spawn(process.execPath, [new URL("./serve.mjs", import.meta.url).pathname, String(PORT)], { stdio: "ignore" });
await new Promise((r) => setTimeout(r, 600));
const browser = await chromium.launch({ executablePath: chromePath() });

const VIEWPORTS = [
  [375, 812, true],
  [390, 844, true],
  [430, 932, true],
  [768, 1024, true],
  [1024, 768, false],
  [1280, 800, false],
  [1440, 900, false],
  [1920, 1080, false],
];

try {
  for (const [w, h, mobile] of VIEWPORTS) {
    const ctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2, isMobile: mobile, hasTouch: mobile });
    const page = await ctx.newPage();
    const errors = [];
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    page.on("pageerror", (e) => errors.push(String(e)));
    await page.goto(SITE, { waitUntil: "networkidle" });
    const tag = `${w}x${h}`;
    const m = await page.evaluate(() => {
      const r = (el) => el?.getBoundingClientRect();
      const h1 = document.querySelectorAll("h1");
      const cta = r(document.querySelector(".hero .hero-actions .button"));
      const title = r(document.querySelector(".hero-title"));
      const header = r(document.querySelector(".topnav"));
      const internal = [...document.querySelectorAll('a[href^="#"]')].map((a) => a.getAttribute("href"));
      const missing = internal.filter((href) => href !== "#" && !document.getElementById(href.slice(1)));
      const empty = internal.filter((href) => href === "#");
      const titleOverflow = [...document.querySelectorAll(".hero-title, h2")].filter((el) => el.scrollWidth > el.clientWidth + 1).length;
      const small = [...document.querySelectorAll("main a:not(.text-link-inline), main button, header a, header summary, footer a")]
        .filter((el) => el.offsetParent !== null && !el.closest("details:not([open]) > :not(summary)"))
        .map((el) => ({ el, b: el.getBoundingClientRect() }))
        .filter(({ b }) => b.width > 0 && (b.height < 36 || b.width < 36))
        .map(({ el, b }) => `${el.tagName.toLowerCase()}:${(el.textContent || el.getAttribute("aria-label") || "").trim().slice(0, 24)} ${Math.round(b.width)}x${Math.round(b.height)}`);
      // text spilling out of its grid cell into the neighbour (overlap)
      const spill = [...document.querySelectorAll(".vt-row span, .row-side, .row-label, .snapshot-meta, .run-chip")]
        .filter((el) => el.offsetParent !== null && el.scrollWidth > el.clientWidth + 1)
        .map((el) => (el.textContent || "").trim().slice(0, 30));
      return {
        spill,
        h1: h1.length,
        overflowX: document.documentElement.scrollWidth - window.innerWidth,
        ctaBottom: cta?.bottom ?? 0,
        titleTop: title?.top ?? 0,
        headerBottom: header?.bottom ?? 0,
        missing,
        empty,
        titleOverflow,
        small,
        vh: window.innerHeight,
      };
    });
    const hero = await page.evaluate(() => {
      const img = document.querySelector(".hero-photo img");
      const h = document.querySelector(".hero").getBoundingClientRect();
      const t = document.querySelector(".hero-title").getBoundingClientRect();
      const a = document.querySelector(".hero-actions").getBoundingClientRect();
      const lines = [...document.querySelectorAll(".hero-line")].map((l) => Math.round(l.getBoundingClientRect().height / parseFloat(getComputedStyle(l).lineHeight)));
      const top = document.querySelector(".hero-kicker").getBoundingClientRect().top;
      return { loaded: !!img && img.complete && img.naturalWidth > 0, src: img?.currentSrc ?? "", center: ((top + a.bottom) / 2 - h.top) / h.height, lines, titleH: t.height, heroH: h.height };
    });
    check(`${tag} hero photo loaded from /hero/`, hero.loaded && hero.src.includes("/hero/meadow-"), hero.src.replace(/^.*\//, ""));
    check(`${tag} copy block centred at 38–50% of the hero`, hero.center >= 0.38 && hero.center <= 0.5, `${(hero.center * 100).toFixed(1)}%`);
    if (w >= 1024) check(`${tag} headline on two lines`, hero.lines.every((n) => n === 1), hero.lines.join("+"));
    else check(`${tag} headline lines without a lone word`, hero.lines.every((n) => n <= 2), hero.lines.join("+"));
    const contrast = await heroContrast(page);
    check(`${tag} hero text contrast ≥ 4.5:1 over the photo`, contrast.every((c) => c.worst >= 4.5), contrast.map((c) => `${c.sel} ${c.worst.toFixed(2)}`).join(", "));
    check(`${tag} no console errors`, errors.length === 0, errors.slice(0, 2).join(" | "));
    check(`${tag} no horizontal scroll`, m.overflowX <= 0, `overflow ${m.overflowX}px`);
    check(`${tag} one h1`, m.h1 === 1);
    check(`${tag} headline below header, CTA in first screen`, m.titleTop > m.headerBottom && m.ctaBottom <= m.vh, `title top ${Math.round(m.titleTop)}, header bottom ${Math.round(m.headerBottom)}, CTA bottom ${Math.round(m.ctaBottom)} of ${m.vh}`);
    check(`${tag} in-page links resolve`, m.missing.length === 0 && m.empty.length === 0, [...m.missing, ...m.empty].join(", "));
    check(`${tag} headings fit`, m.titleOverflow === 0);
    check(`${tag} no text spills out of demo/visual cells`, m.spill.length === 0, m.spill.slice(0, 4).join("; "));
    if (mobile) check(`${tag} touch targets >= 36px`, m.small.length === 0, m.small.slice(0, 6).join("; "));
    if (shots) {
      await page.screenshot({ path: join(out, `hero-${tag}.png`) });
      await page.locator("#demo").scrollIntoViewIfNeeded();
      await page.evaluate(() => document.getElementById("demo")?.scrollIntoView({ behavior: "instant", block: "start" }));
      await page.waitForTimeout(350);
      await page.screenshot({ path: join(out, `demo-${tag}.png`) });
      if (w === 1440 || w === 390) await page.screenshot({ path: join(out, `full-${tag}.png`), fullPage: true });
    }
    await ctx.close();
  }

  // ---- demo flow from the hero CTA, keyboard only -----------------------------
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const page = await ctx.newPage();
    await page.goto(SITE, { waitUntil: "networkidle" });
    await page.keyboard.press("Tab");
    check("skip link is the first stop", (await page.evaluate(() => document.activeElement?.textContent)) === "Skip to content");
    await page.locator(".hero .hero-actions .button").first().click();
    await page.waitForTimeout(900);
    const demoTop = await page.evaluate(() => document.getElementById("demo-title")?.getBoundingClientRect().top ?? -1);
    const headerBottom = await page.evaluate(() => document.querySelector(".topnav")?.getBoundingClientRect().bottom ?? 0);
    check("hero CTA lands on the demo, heading not under the header", demoTop >= headerBottom, `heading top ${Math.round(demoTop)}, header bottom ${Math.round(headerBottom)}`);
    const side = page.locator(".side-inspector");
    check("demo opens on cache.merge", (await side.locator(".inspector-status").textContent())?.includes("first observed difference") === true);
    await page.locator("button.row", { hasText: "history.response" }).click();
    const resp = await side.textContent();
    check("history.response: both snapshots, no highlight", resp.includes("Same in both runs") && (await side.locator(".json-added").count()) === 0);
    await page.getByRole("button", { name: /Jump to difference/ }).click();
    await page.waitForTimeout(100);
    check("Jump focuses cache.merge", (await page.evaluate(() => document.activeElement?.querySelector("code")?.textContent)) === "cache.merge");
    await page.keyboard.press("ArrowDown");
    check("ArrowDown moves to history.render", (await side.locator(".inspector-title").textContent()) === "history.render");
    await page.keyboard.press("ArrowUp");
    await side.getByRole("button", { name: "Pin evidence" }).click();
    check("pin adds one tray item", (await page.locator(".tray-item").count()) === 1);
    await side.getByRole("button", { name: "Pinned" }).click({ force: true }); // aria-disabled: the click must do nothing
    check("pinning again does not duplicate", (await page.locator(".tray-item").count()) === 1);
    { const said = await page.getByRole("status").textContent(); check("pin is announced", said?.includes("Pinned cache.merge") === true, `said "${said}"`); }
    await page.getByRole("switch", { name: /Differences only/ }).click();
    check("Differences only leaves 2 rows", (await page.locator("button.row").count()) === 2);
    await page.getByRole("button", { name: /Reset demo/ }).click();
    check("Reset restores rows and empties the tray", (await page.locator("button.row").count()) === 5 && (await page.locator(".tray-item").count()) === 0);
    await page.evaluate(() => window.scrollTo(0, 0));
    await page.waitForTimeout(100);
    await page.mouse.wheel(0, 300);
    await page.waitForTimeout(400);
    const tf = await page.evaluate(() => getComputedStyle(document.querySelector(".hero-photo")).transform);
    check("parallax moves the photo slightly when scrolling", tf !== "none" && !tf.endsWith(", 0)"), tf);
    if (shots) {
      await side.getByRole("button", { name: "Pin evidence" }).click();
      await page.locator("#demo").evaluate((el) => el.scrollIntoView({ block: "start" }));
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(out, "demo-pinned-1440.png") });
    }
    await ctx.close();
  }

  // ---- mobile menu: opens, Escape closes and returns focus, link closes it --------
  {
    const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
    const page = await ctx.newPage();
    await page.goto(SITE, { waitUntil: "networkidle" });
    const summary = page.locator(".topnav-menu summary");
    await summary.focus();
    await page.keyboard.press("Enter");
    check("mobile menu opens from the keyboard", (await page.locator(".topnav-menu").getAttribute("open")) !== null);
    await page.keyboard.press("Escape");
    check("Escape closes it and focus returns to the button", (await page.locator(".topnav-menu").getAttribute("open")) === null && (await page.evaluate(() => document.activeElement?.tagName)) === "SUMMARY");
    await summary.tap();
    await page.locator(".topnav-panel a", { hasText: "Workflow" }).tap();
    await page.waitForTimeout(900);
    check("choosing a link closes the menu and scrolls", (await page.locator(".topnav-menu").getAttribute("open")) === null && (await page.evaluate(() => window.scrollY)) > 400);
    if (shots) {
      await page.evaluate(() => window.scrollTo(0, 0));
      await summary.tap();
      await page.waitForTimeout(200);
      await page.screenshot({ path: join(out, "menu-390.png") });
    }
    await ctx.close();
  }

  // ---- Reduced Motion and no JavaScript -----------------------------------------
  {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, reducedMotion: "reduce" });
    const page = await ctx.newPage();
    await page.goto(SITE, { waitUntil: "networkidle" });
    await page.mouse.wheel(0, 400);
    await page.waitForTimeout(300);
    const tf = await page.evaluate(() => getComputedStyle(document.querySelector(".hero-photo")).transform);
    const smooth = await page.evaluate(() => getComputedStyle(document.documentElement).scrollBehavior);
    check("Reduced Motion: no parallax, no smooth scroll", tf === "none" && smooth === "auto", `transform ${tf}, scroll ${smooth}`);
    await ctx.close();

    const nojs = await browser.newContext({ viewport: { width: 390, height: 844 }, javaScriptEnabled: false });
    const p2 = await nojs.newPage();
    await p2.goto(SITE, { waitUntil: "load" });
    const txt = await p2.textContent("body");
    check("without JavaScript: headline, CTA, first difference and conclusion are readable", ["Find where they diverge.", "Try interactive demo", "First observed difference", "after the cache merge"].every((s) => txt.includes(s)));
    await p2.locator(".topnav-menu summary").click();
    check("without JavaScript: the mobile menu still opens", (await p2.locator(".topnav-menu").getAttribute("open")) !== null);
    await nojs.close();
  }

  // ---- broken hero art must not break the page -------------------------------
  {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await ctx.newPage();
    await page.route(/\.(png|woff2)$/, (r) => r.abort());
    await page.goto(SITE, { waitUntil: "load" });
    const visible = await page.locator(".hero .hero-actions .button").first().isVisible();
    check("images and fonts blocked: CTA and copy still shown", visible);
    await ctx.close();
  }
} finally {
  await browser.close();
  server.kill();
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
