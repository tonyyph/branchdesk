// Native smoke: only active when the Rust side was started with BRANCHDESK_SMOKE=1.
// Drives the real UI inside the real WebView through the real IPC, then reports
// to Rust, which prints the result and exits. See scripts/native-smoke.mjs.

import {
  appVersion,
  compareSampleRuns,
  investigationOpen,
  openSample,
  smokeCapture,
  smokeClose,
  smokeFinish,
  smokeLayout,
  smokeMode,
  smokePhase,
  workspaceOpen,
  workspaceSearch,
} from "./ipc/contract";
import type { SmokeCheck } from "./ipc/contract";
import { readTheme } from "./features/settings/theme";

// Multi-launch smoke against one temporary data dir (scripts/native-smoke.mjs):
//   phase 1  fresh store → gate path, note from Compare, layouts → close the window
//   phase 2  restart → same row + note restored → type, close immediately
//   phase 3  restart → the edit typed just before closing is in the database
const NOTE_TEXT = "Candidate keeps the optimistic row local_7f3a after merge (smoke)";
const EDIT_TEXT = `${NOTE_TEXT}, edited right before closing`;

/** Types into a React-controlled textarea the way a keyboard would. */
function typeInto(el: HTMLTextAreaElement, text: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")?.set;
  setter?.call(el, text);
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

function noteBox(): HTMLTextAreaElement | null {
  return document.querySelector<HTMLTextAreaElement>("aside.inspector textarea.note-text");
}

function saveStatus(): string {
  return document.querySelector("[data-testid=save-status]")?.textContent ?? "";
}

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

function buttonNamed(name: string): HTMLButtonElement | undefined {
  return [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === name);
}

function settle(): Promise<void> {
  return new Promise((r) => setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(() => r())), 400));
}

/** Unexpected horizontal scroll and clipped controls, in CSS px. */
function layoutProblems(): string[] {
  const out: string[] = [];
  const vw = window.innerWidth;
  if (document.documentElement.scrollWidth > vw + 1) out.push(`page scrolls horizontally (${document.documentElement.scrollWidth} > ${vw})`);
  for (const sel of [".timeline-scroll", ".inspector", ".json", ".finding", ".sidebar"]) {
    for (const el of document.querySelectorAll<HTMLElement>(sel)) {
      if (el.scrollWidth > el.clientWidth + 1) out.push(`${sel} overflows horizontally (${el.scrollWidth} > ${el.clientWidth})`);
    }
  }
  const bar = document.querySelector(".compare-toolbar")?.getBoundingClientRect();
  for (const el of document.querySelectorAll<HTMLElement>(".compare-toolbar button, .compare-toolbar select")) {
    const r = el.getBoundingClientRect();
    if (!bar || r.width < 8 || r.right > bar.right + 0.5 || r.left < bar.left - 0.5 || r.bottom > bar.bottom + 0.5) {
      out.push(`toolbar control clipped: ${el.getAttribute("aria-label") ?? el.textContent?.trim()}`);
    }
  }
  if (bar && bar.right > vw + 0.5) out.push("toolbar wider than viewport");
  for (const el of document.querySelectorAll<HTMLElement>(".row .status")) {
    if (el.scrollWidth > el.clientWidth + 1) out.push(`status label truncated: ${el.textContent}`);
    break;
  }
  const changed = document.querySelector<HTMLElement>(".row-changed .status");
  if (changed && changed.scrollWidth > changed.clientWidth + 1) out.push("Changed label truncated");
  const head = document.querySelector(".inspector-head button")?.getBoundingClientRect();
  if (head && head.right > vw + 0.5) out.push("inspector close button off screen");
  return out;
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

  const phase = await smokePhase();
  const checks: SmokeCheck[] = [];
  const report = () => ({ ok: checks.every((c) => c.ok), checks });
  if (phase === 2) {
    await phaseTwo(checks);
    await smokeClose(report());
    return;
  }
  if (phase === 3) {
    await phaseThree(checks);
    await smokeFinish(report());
    return;
  }
  checks.push(
    await check("store.fresh_data_dir", async () => {
      const ws = await workspaceOpen();
      expect(ws.investigations.length === 0, "smoke must start from an empty store (BRANCHDESK_DATA_DIR)");
      return `${ws.workspace.name}, no investigations`;
    }),
  );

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
    await check("ipc.compare_sample_runs", async () => {
      const r = await compareSampleRuns("good", "bad");
      const f = r.first_difference;
      const row = f?.row != null ? r.rows[f.row] : undefined;
      expect(r.verdict === "difference", `verdict ${r.verdict}`);
      if (!f || !row) throw new Error("no first difference row");
      expect(f.kind === "observed" && row.step === "cache.merge", `first difference ${row.step}`);
      const retry = await compareSampleRuns("good", "good-retry");
      expect(retry.verdict === "no_business_difference", `retry verdict ${retry.verdict}`);
      return `good→bad first difference ${row.operation}/${row.step} (${f.kind}, ${f.confidence}); ${r.rows.length} rows`;
    }),
  );
  checks.push(
    await check("gate.open_sample_jump_read_snapshots", async () => {
      let actions = 0;
      const open = await waitFor(() => buttonNamed("Open sample"));
      open.click();
      actions++;
      await waitFor(() => document.querySelector("[role=listbox] [role=option]"));
      const jump = await waitFor(() => {
        const b = buttonNamed("Jump to first difference");
        return b && !b.disabled ? b : null;
      });
      jump.click();
      actions++;
      const inspector = await waitFor(() => document.querySelector<HTMLElement>("aside.inspector"));
      const base = inspector.querySelector("[aria-label='Baseline payload']")?.textContent ?? "";
      const cand = inspector.querySelector("[aria-label='Candidate payload']")?.textContent ?? "";
      expect(inspector.textContent?.includes("cache.merge") ?? false, "inspector shows cache.merge");
      expect(base.includes('"after_count": 2') && cand.includes('"after_count": 3'), "both snapshots readable");
      // is the candidate snapshot on screen without scrolling the inspector?
      const candSection = inspector.querySelector<HTMLElement>("[aria-label='Candidate snapshot']");
      const box = inspector.getBoundingClientRect();
      const top = candSection?.getBoundingClientRect().top ?? Infinity;
      const needsScroll = top > box.bottom - 40;
      if (needsScroll) actions++; // one scroll inside the inspector
      expect(actions <= 3, `${actions} actions`);
      return `${actions} actions at ${window.innerWidth}×${window.innerHeight}: Open sample, Jump to first difference${needsScroll ? ", scroll inspector to Candidate" : ""}`;
    }),
  );

  checks.push(
    await check("gate.note_from_compare", async () => {
      const pin = await waitFor(() => buttonNamed("Pin and add note"));
      pin.click();
      const box = await waitFor(noteBox);
      expect(document.activeElement === box, "note box has focus after pinning");
      typeInto(box, NOTE_TEXT);
      expect(saveStatus() === "Edited", `status right after typing: ${saveStatus()}`);
      await waitFor(() => saveStatus() === "Saved", 5000);
      return `pinned cache.merge, note saved (status went Edited → Saved after commit)`;
    }),
  );

  // Layout matrix: real window sizes and WebView zoom, both themes.
  const themeBefore = readTheme();
  const layouts: { name: string; w: number; h: number; zoom: number; theme: "light" | "dark" }[] = [
    { name: "1280x800-light", w: 1280, h: 800, zoom: 1, theme: "light" },
    { name: "1280x800-dark", w: 1280, h: 800, zoom: 1, theme: "dark" },
    { name: "1024x700-light", w: 1024, h: 700, zoom: 1, theme: "light" },
    { name: "1024x700-dark", w: 1024, h: 700, zoom: 1, theme: "dark" },
    { name: "1440x900-light", w: 1440, h: 900, zoom: 1, theme: "light" },
    { name: "1440x900-dark", w: 1440, h: 900, zoom: 1, theme: "dark" },
    { name: "1280x800-zoom125-light", w: 1280, h: 800, zoom: 1.25, theme: "light" },
    { name: "1280x800-zoom125-dark", w: 1280, h: 800, zoom: 1.25, theme: "dark" },
  ];
  for (const l of layouts) {
    checks.push(
      await check(`layout.${l.name}`, async () => {
        await smokeLayout(l.w, l.h, l.zoom);
        document.querySelector<HTMLInputElement>(`input[name=theme][value=${l.theme}]`)?.click();
        await settle();
        const problems = layoutProblems();
        const drawer = getComputedStyle(await waitFor(() => document.querySelector("aside.inspector"))).position === "absolute";
        const expectDrawer = window.innerWidth < 1080;
        if (drawer !== expectDrawer) problems.push(`inspector ${drawer ? "drawer" : "docked"} at ${window.innerWidth}px`);
        if (document.documentElement.getAttribute("data-theme") !== l.theme) problems.push("theme not applied");
        expect(problems.length === 0, problems.join("; "));
        return `viewport ${window.innerWidth}×${window.innerHeight} css px, inspector ${drawer ? "drawer" : "docked"}`;
      }),
    );
    // screenshots are a separate check, only when BRANCHDESK_SHOTS_DIR is set
    try {
      const shot = await smokeCapture(l.name);
      if (shot) checks.push({ name: `shot.${l.name}`, ok: true, detail: shot });
    } catch (e) {
      checks.push({ name: `shot.${l.name}`, ok: false, detail: String(e) });
    }
  }

  await smokeLayout(1280, 800, 1);
  document.querySelector<HTMLInputElement>(`input[name=theme][value=${themeBefore}]`)?.click();
  await settle(); // let the session save settle before closing
  await smokeClose(report());
}

async function phaseTwo(checks: SmokeCheck[]) {
  checks.push(
    await check("restart.row_and_note_restored", async () => {
      const inspector = await waitFor(() => document.querySelector<HTMLElement>("aside.inspector"));
      const box = await waitFor(noteBox);
      const cmp = await compareSampleRuns("good", "bad");
      const list = document.querySelector("[role=listbox]");
      expect(inspector.textContent?.includes("cache.merge") ?? false, "inspector shows cache.merge");
      expect(box.value === NOTE_TEXT, `note text after restart: ${JSON.stringify(box.value)}`);
      expect(saveStatus() === "Saved", `status ${saveStatus()}`);
      expect(!document.body.textContent?.includes("Recovered text"), "came from the database, not a local draft");
      expect(
        list?.getAttribute("aria-activedescendant") === `row-${cmp.first_difference?.row}`,
        `selected ${list?.getAttribute("aria-activedescendant")}`,
      );
      return `no clicks: Compare reopened on row ${cmp.first_difference?.row} (cache.merge) with the note, status Saved`;
    }),
  );
  checks.push(
    await check("close.pending_edit_typed", async () => {
      const box = await waitFor(noteBox);
      typeInto(box, EDIT_TEXT);
      expect(saveStatus() === "Edited", `status ${saveStatus()}`);
      return "typed, autosave not yet run; closing the window now";
    }),
  );
}

async function phaseThree(checks: SmokeCheck[]) {
  checks.push(
    await check("close.edit_flushed_to_db", async () => {
      const ws = await workspaceOpen();
      const session = ws.session as { investigation_id?: string } | null;
      if (!session?.investigation_id) throw new Error("no session saved");
      const inv = await investigationOpen(session.investigation_id);
      const note = inv.notes[0];
      expect(inv.notes.length === 1 && note?.body === EDIT_TEXT, `db note: ${JSON.stringify(note?.body)}`);
      expect(inv.evidence.length === 1 && inv.evidence[0]?.title === "refresh_transactions cache.merge", "one pin");
      return `note revision ${note?.revision} holds the edit typed before closing`;
    }),
  );
  checks.push(
    await check("restart.ui_shows_flushed_edit", async () => {
      const box = await waitFor(noteBox);
      expect(box.value === EDIT_TEXT, `ui note: ${JSON.stringify(box.value)}`);
      expect(saveStatus() === "Saved", `status ${saveStatus()}`);
      return "Saved, no recovered draft needed";
    }),
  );
  checks.push(
    await check("store.search_workspace", async () => {
      const ws = await workspaceOpen();
      const hits = await workspaceSearch(ws.workspace.id, "LOCAL_7F3A");
      expect(hits.length === 1 && hits[0]?.title === "refresh_transactions cache.merge", JSON.stringify(hits));
      return `1 hit: note on ${hits[0]?.title}`;
    }),
  );
}
