# Branchdesk website

Static marketing site (Next.js, `output: "export"`). Independent pnpm project — run everything from `web/`.

| Purpose | Command |
|---|---|
| Install | `pnpm install` |
| Dev server (http://localhost:3100) | `pnpm dev` |
| Gates: typecheck, ESLint, vitest | `pnpm check` |
| Production build → `out/` | `pnpm build` |
| Serve `out/` (http://127.0.0.1:3200) | `pnpm start` |
| Browser QA of the build: 8 viewports, demo flow, keyboard, menu, Reduced Motion, no-JS; `--shots` writes screenshots to `qa/` | `pnpm build && node scripts/qa.mjs --shots` |
| Re-render the share image `public/og.png` | `pnpm build && node scripts/og.mjs` |

QA and OG scripts use Playwright's Chromium from `~/Library/Caches/ms-playwright` (or `CHROME_PATH`).

## Where things live

- **Release state and verified facts:** `content/release.ts`. `release.kind` is `demo-only` | `beta-request` | `public-download`. Only switch to `public-download` with a real notarized download URL, version and checksum; `beta-request` needs a real destination. Every CTA and the FAQ answer about downloading read from here.
- **Demo fixture (synthetic):** `demo/fixture.ts` (runs, five milestones, snapshots, conclusion). Logic: `demo/state.ts`; UI: `components/CompareDemo.tsx`. Tests: `demo/state.test.ts`, `components/CompareDemo.test.tsx`.
- **Hero photo:** master in `assets/hero/meadow-source.jpg` (CC0, source and license in `assets/hero/SOURCE.md`). `node scripts/hero-assets.mjs` builds `public/hero/meadow-wide-*` (desktop/tablet, 4:3) and `meadow-tall-*` (phone portrait crop; change the crop centre `x ≈ 46%` in the script) as AVIF/WebP/JPEG. `components/HeroPhoto.tsx` serves them through `<picture>`. To swap the photo: replace the master, rerun the script, update `SOURCE.md`, then check `object-position` / `--copy-center` / `--veil` in `app/globals.css` and rerun QA — it measures the text contrast over the real pixels (≥ 4.5:1). The sky gradient on `.hero` is only the loading/error fallback.
- **Motion:** `components/HeroMotion.tsx` — a light scroll parallax on the photo; off with Reduced Motion.
- **Styles/tokens:** `app/globals.css` (light site, graphite demo, motion; Reduced Motion respected).
- **Canonical URL / share image:** only emitted when `NEXT_PUBLIC_SITE_URL` is set at build time (e.g. `NEXT_PUBLIC_SITE_URL=https://example.com pnpm build`).
