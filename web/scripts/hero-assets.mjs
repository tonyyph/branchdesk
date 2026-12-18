#!/usr/bin/env node
// Builds the hero images in public/hero/ from assets/hero/meadow-source.jpg.
//   node scripts/hero-assets.mjs
// Desktop: the full 4:3 frame, positioned in CSS (object-position) per breakpoint.
// Mobile: a separate portrait crop (art direction through <picture>).
// sharp comes with Next.js; it is resolved from there, not added as a dependency.
import { createRequire } from "node:module";
import { mkdirSync, statSync } from "node:fs";

const require = createRequire(createRequire(import.meta.url).resolve("next/package.json"));
const sharp = require("sharp");

const src = new URL("../assets/hero/meadow-source.jpg", import.meta.url).pathname;
const out = new URL("../public/hero/", import.meta.url).pathname;
mkdirSync(out, { recursive: true });

const meta = await sharp(src).metadata();
const W = meta.width, H = meta.height;

// Portrait 3:5 crop: full height, horizontally around the valley (x ≈ 46%).
const pw = Math.round((H * 3) / 5);
const left = Math.max(0, Math.min(W - pw, Math.round(W * 0.46 - pw / 2)));

const jobs = [
  { name: "meadow-wide", region: null, widths: [1280, 1920, 2560, 3200] },
  { name: "meadow-tall", region: { left, top: 0, width: pw, height: H }, widths: [640, 960, 1290] },
];

for (const job of jobs) {
  for (const w of job.widths) {
    const base = () => {
      let s = sharp(src).rotate();
      if (job.region) s = s.extract(job.region);
      // fresh daylight grade: pull the dry yellow grass toward green, lift the
      // shadows on the hills, a little more colour (no hue turn: it pushes the sky to violet)
      return s
        .resize({ width: w })
        .recomb([
          [0.84, 0.1, 0.06],
          [-0.04, 1.12, -0.04],
          [-0.02, 0.04, 1.02],
        ])
        .linear(0.86, 30)
        .modulate({ brightness: 1.05, saturation: 1.22 });
    };
    await base().avif({ quality: 52, effort: 6 }).toFile(`${out}${job.name}-${w}.avif`);
    await base().webp({ quality: 74 }).toFile(`${out}${job.name}-${w}.webp`);
    await base().jpeg({ quality: 78, mozjpeg: true, progressive: true }).toFile(`${out}${job.name}-${w}.jpg`);
    const kb = (f) => Math.round(statSync(`${out}${job.name}-${w}.${f}`).size / 1024);
    console.log(`${job.name}-${w}: avif ${kb("avif")} KB, webp ${kb("webp")} KB, jpg ${kb("jpg")} KB`);
  }
}
