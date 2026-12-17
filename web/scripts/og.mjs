#!/usr/bin/env node
// Renders public/og.png (1200x630) from the built hero: `pnpm build && node scripts/og.mjs`.
import { spawn } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";

const base = join(homedir(), "Library/Caches/ms-playwright");
const dir = readdirSync(base).filter((d) => /^chromium-\d+$/.test(d)).sort().at(-1);
const exe = process.env.CHROME_PATH ?? join(base, dir ?? "", "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing");
if (!existsSync(exe)) throw new Error("no Chromium: set CHROME_PATH");

const server = spawn(process.execPath, [new URL("./serve.mjs", import.meta.url).pathname, "3218"], { stdio: "ignore" });
await new Promise((r) => setTimeout(r, 500));
const browser = await chromium.launch({ executablePath: exe });
try {
  const page = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1, reducedMotion: "reduce" });
  await page.goto("http://127.0.0.1:3218/", { waitUntil: "networkidle" });
  await page.addStyleTag({
    content: `.topnav-links,.topnav-action,.hero-actions,.hero-meta,.hero-lede{display:none!important}
      .hero{min-height:630px!important;height:630px}
      .hero-inner{padding:150px 48px 0!important}
      .hero-title{font-size:76px!important}`,
  });
  await page.evaluate(() => {
    const k = document.querySelector(".hero-kicker");
    if (k) k.textContent = "A debugging workspace for macOS";
  });
  await page.waitForTimeout(300);
  await page.screenshot({ path: new URL("../public/og.png", import.meta.url).pathname, clip: { x: 0, y: 0, width: 1200, height: 630 } });
  console.log("wrote public/og.png");
} finally {
  await browser.close();
  server.kill();
}
