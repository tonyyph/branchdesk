// Native smoke: only active when the Rust side was started with BRANCHDESK_SMOKE=1.
// Drives the real UI inside the real WebView through the real IPC, then reports
// to Rust, which prints the result and exits. See scripts/native-smoke.mjs.

import { appVersion, openSample, smokeFinish, smokeMode } from "./ipc/contract";
import type { SmokeCheck } from "./ipc/contract";

function waitFor<T>(probe: () => T | null | undefined, timeoutMs = 10_000): Promise<T> {
  const start = performance.now();
  return new Promise((resolve, reject) => {
    const tick = () => {
      const v = probe();
      if (v) return resolve(v);
      if (performance.now() - start > timeoutMs) return reject(new Error("timed out waiting for UI"));
      setTimeout(tick, 50);
    };
    tick();
  });
}

async function check(name: string, fn: () => Promise<string>): Promise<SmokeCheck> {
  try {
    return { name, ok: true, detail: await fn() };
  } catch (e) {
    return { name, ok: false, detail: e instanceof Error ? e.message : JSON.stringify(e) };
  }
}

function expect(cond: boolean, msg: string): void {
  if (!cond) throw new Error(msg);
}

export async function runSmokeIfRequested(): Promise<void> {
  let enabled: boolean;
  try {
    enabled = await smokeMode();
  } catch {
    return; // not running inside Tauri (plain browser)
  }
  if (!enabled) return;

  const checks: SmokeCheck[] = [];
  checks.push(
    await check("ipc.app_version", async () => {
      const v = await appVersion();
      expect(/^\d+\.\d+\.\d+/.test(v.version), `bad version ${v.version}`);
      return `${v.name} ${v.version}, tauri ${v.tauri_version}`;
    }),
  );
  checks.push(
    await check("ui.statusbar_shows_version", async () => {
      const el = await waitFor(() => document.querySelector("[data-testid=app-version]"));
      return el.textContent ?? "";
    }),
  );
  checks.push(
    await check("ipc.open_sample", async () => {
      const s = await openSample();
      const good = s.runs.find((r) => r.run_id === "good");
      const bad = s.runs.find((r) => r.run_id === "bad");
      const broken = s.runs.find((r) => r.run_id === "bad-malformed-line");
      if (!good || !bad) throw new Error("good/bad runs missing");
      expect(good.event_count === 16 && good.errors.length === 0, "good run metadata");
      expect(bad.event_count === 16 && bad.errors.length === 0, "bad run metadata");
      expect(broken?.errors[0]?.line === 7, "malformed line reported at line 7");
      return `${s.runs.length} runs; good ${good.event_count} events, bad ${bad.event_count} events`;
    }),
  );
  checks.push(
    await check("ui.open_sample_click", async () => {
      const btn = await waitFor(() =>
        [...document.querySelectorAll<HTMLButtonElement>("button.btn-primary")].find(
          (b) => b.textContent === "Open sample",
        ),
      );
      btn.click();
      await waitFor(() => (document.body.textContent?.includes("Runs to compare") ? true : null));
      const cards = document.querySelectorAll(".run-card").length;
      expect(cards === 2, `expected 2 run cards, got ${cards}`);
      return `rendered ${cards} run cards; window ${window.innerWidth}×${window.innerHeight}`;
    }),
  );

  await smokeFinish({ ok: checks.every((c) => c.ok), checks });
}
