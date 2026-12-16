// Native smoke: only active when the Rust side was started with BRANCHDESK_SMOKE=1.
// Drives the real UI inside the real WebView through the real IPC, then reports
// to Rust, which prints the result and exits. See scripts/native-smoke.mjs.

import {
  appVersion,
  captureList,
  capturePoll,
  httpSaveEnv,
  httpWorkspace,
  smokeBackendSource,
  smokeBackendUrl,
  smokeFakeAdb,
  smokeFakeSimctl,
  dbWorkspace,
  smokeDbCleanup,
  smokeDbPostgres,
  smokeDbSqlite,
  smokeKeychainCleanup,
  smokeLog,
  captureSimulateWake,
  captureStart,
  captureStop,
  compareSampleRuns,
  investigationOpen,
  openSample,
  smokeCapture,
  smokeClose,
  smokeFinish,
  smokeLayout,
  exportCatalog,
  smokeAxResult,
  smokeParam,
  compareRecordedRuns,
  pinCompareRow,
  sampleInvestigationOpen,
  exportGet,
  noteCreate,
  noteSave,
  smokeMode,
  smokePhase,
  smokeRepo,
  workspaceOpen,
  workspaceSetRepo,
  workspaceSearch
} from "./ipc/contract";
import type { SmokeCheck } from "./ipc/contract";
import { readTheme } from "./features/settings/theme";
import { liveMetrics, percentile } from "./features/capture/metrics";

// Multi-launch smoke against one temporary data dir (scripts/native-smoke.mjs):
//   phase 1  fresh store → gate path, note from Compare, layouts → close the window
//   phase 2  restart → same row + note restored → type, close immediately
//   phase 3  restart → the edit typed just before closing is in the database
const NOTE_TEXT =
  "Candidate keeps the optimistic row local_7f3a after merge (smoke)";
const EDIT_TEXT = `${NOTE_TEXT}, edited right before closing`;
const GIT_NOTE =
  "dedupe was still uncommitted on main when the good run was recorded (smoke)";

/** Types into a React-controlled textarea the way a keyboard would. */
function typeInto(el: HTMLTextAreaElement, text: string) {
  const setter = Object.getOwnPropertyDescriptor(
    HTMLTextAreaElement.prototype,
    "value"
  )?.set;
  setter?.call(el, text);
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

function noteBox(): HTMLTextAreaElement | null {
  return document.querySelector<HTMLTextAreaElement>(
    "aside.inspector textarea.note-text"
  );
}

function saveStatus(): string {
  return document.querySelector("[data-testid=save-status]")?.textContent ?? "";
}

function waitFor<T>(
  probe: () => T | null | undefined,
  timeoutMs = 10_000,
  what = ""
): Promise<T> {
  const start = performance.now();
  return new Promise((resolve, reject) => {
    const tick = () => {
      const v = probe();
      if (v) return resolve(v);
      if (performance.now() - start > timeoutMs) {
        const page =
          document.querySelector(".toolbar-title")?.textContent ?? "?";
        return reject(
          new Error(
            `timed out waiting for UI${what ? ` (${what})` : ""} on page ${page}`
          )
        );
      }
      setTimeout(tick, 50);
    };
    tick();
  });
}

function buttonNamed(name: string): HTMLButtonElement | undefined {
  // the accessible name: aria-labelledby when set (a row with a hint), else the text
  const nameOf = (b: HTMLButtonElement) => {
    const ids = b.getAttribute("aria-labelledby");
    return ids
      ? ids
          .split(" ")
          .map((id) => document.getElementById(id)?.textContent ?? "")
          .join(" ")
          .trim()
      : b.textContent?.trim();
  };
  return [...document.querySelectorAll<HTMLButtonElement>("button")].find(
    (b) => nameOf(b) === name
  );
}

function textOf(sel: string): string {
  return document.querySelector(sel)?.textContent ?? "";
}

/** Clicks a sidebar view button (Compare, Runs, Notes, Git). */
function goTo(view: string) {
  // the label only: count badges sit in the same button
  const b = [
    ...document.querySelectorAll<HTMLButtonElement>(".view-nav button")
  ].find(
    (x) => (x.querySelector(".nav-label") ?? x).textContent?.trim() === view
  );
  if (!b) throw new Error(`no ${view} view button`);
  b.click();
}

/** "Record current Git state" (or "Record again") for one run in the Git view. */
async function recordGit(runLabel: string) {
  const li = await waitFor(() =>
    [...document.querySelectorAll<HTMLElement>("li.git-run")].find(
      (x) => x.querySelector(".git-run-label")?.textContent === runLabel
    )
  );
  const b = [...li.querySelectorAll<HTMLButtonElement>("button")].find((x) =>
    /^Record/.test(x.textContent ?? "")
  );
  if (!b) throw new Error(`no record button for ${runLabel}`);
  b.click();
}

async function reopenInspector() {
  if (noteBox()) return;
  const jump = await waitFor(() => {
    const b = buttonNamed("Jump to first difference");
    return b && !b.disabled ? b : null;
  });
  jump.click();
  await waitFor(noteBox);
}

function settle(): Promise<void> {
  return new Promise((r) =>
    setTimeout(
      () => requestAnimationFrame(() => requestAnimationFrame(() => r())),
      400
    )
  );
}

/** Unexpected horizontal scroll and clipped controls, in CSS px. */
function layoutProblems(): string[] {
  const out: string[] = [];
  const vw = window.innerWidth;
  if (document.documentElement.scrollWidth > vw + 1)
    out.push(
      `page scrolls horizontally (${document.documentElement.scrollWidth} > ${vw})`
    );
  for (const sel of [
    ".timeline-scroll",
    ".inspector",
    ".json",
    ".finding",
    ".sidebar",
    ".git-strip",
    ".git-layout"
  ]) {
    for (const el of document.querySelectorAll<HTMLElement>(sel)) {
      if (el.scrollWidth > el.clientWidth + 1)
        out.push(
          `${sel} overflows horizontally (${el.scrollWidth} > ${el.clientWidth})`
        );
    }
  }
  const bar = document
    .querySelector(".compare-toolbar")
    ?.getBoundingClientRect();
  for (const el of document.querySelectorAll<HTMLElement>(
    ".compare-toolbar button, .compare-toolbar select"
  )) {
    const r = el.getBoundingClientRect();
    if (
      !bar ||
      r.width < 8 ||
      r.right > bar.right + 0.5 ||
      r.left < bar.left - 0.5 ||
      r.bottom > bar.bottom + 0.5
    ) {
      out.push(
        `toolbar control clipped: ${el.getAttribute("aria-label") ?? el.textContent?.trim()}`
      );
    }
  }
  if (bar && bar.right > vw + 0.5) out.push("toolbar wider than viewport");
  const main = document.querySelector<HTMLElement>("main.main");
  if (main && main.scrollWidth > main.clientWidth + 1)
    out.push(
      `main content wider than its pane (${main.scrollWidth} > ${main.clientWidth})`
    );
  for (const b of document.querySelectorAll<HTMLElement>("main button")) {
    const r = b.getBoundingClientRect();
    if (r.width > 0 && (r.right > vw + 0.5 || r.left < -0.5))
      out.push(`button off screen: ${b.textContent?.trim()}`);
  }
  for (const el of document.querySelectorAll<HTMLElement>(".row .status")) {
    if (el.scrollWidth > el.clientWidth + 1)
      out.push(`status label truncated: ${el.textContent}`);
    break;
  }
  const changed = document.querySelector<HTMLElement>(".row-changed .status");
  if (changed && changed.scrollWidth > changed.clientWidth + 1)
    out.push("Changed label truncated");
  // stage 14: a path shown with PathText keeps its last parts inside the window
  for (const tail of document.querySelectorAll<HTMLElement>(".path-tail")) {
    const r = tail.getBoundingClientRect();
    if (r.width > 0 && r.right > vw + 0.5)
      out.push(`path end cut: ${tail.textContent}`);
  }
  // stage 14: at 150 % the Git strip was squeezed and "Open Git context" covered its text
  const strip = document.querySelector<HTMLElement>(".git-strip .strip-diff");
  const link = document.querySelector<HTMLElement>(
    ".git-strip > button, .git-strip > a"
  );
  if (strip && link) {
    const a = strip.getBoundingClientRect();
    const b = link.getBoundingClientRect();
    if (
      a.right > b.left + 0.5 &&
      a.left < b.right &&
      a.bottom > b.top + 0.5 &&
      a.top < b.bottom
    )
      out.push("Git strip text under its link");
  }
  // stage 14: the comparison verdict ("Runs differ") was cut to "Ru…" at 1024 px and at 125 %
  const verdict = document.querySelector<HTMLElement>(
    ".compare-toolbar .verdict"
  );
  if (
    verdict &&
    verdict.textContent &&
    verdict.scrollWidth > verdict.clientWidth + 1
  )
    out.push(`verdict truncated: ${verdict.textContent}`);
  const head = document
    .querySelector(".inspector-head button")
    ?.getBoundingClientRect();
  if (head && head.right > vw + 0.5)
    out.push("inspector close button off screen");
  return out;
}

async function check(
  name: string,
  fn: () => Promise<string>
): Promise<SmokeCheck> {
  void smokeLog(`start ${name}`);
  let r: SmokeCheck;
  try {
    r = { name, ok: true, detail: await fn() };
  } catch (e) {
    r = {
      name,
      ok: false,
      detail: e instanceof Error ? e.message : JSON.stringify(e)
    };
  }
  void smokeLog(
    `${r.ok ? "PASS" : "FAIL"} ${name}${r.ok ? "" : ` — ${r.detail}`}`
  );
  return r;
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
  if (phase === 10) {
    await loadScenario(checks);
    await smokeFinish(report());
    return;
  }
  if (phase === 12) {
    await compareRenderScenario(checks);
    await smokeFinish(report());
    return;
  }
  if (phase === 11) {
    await killLoopRound(checks);
    return; // the load script kills this launch
  }
  checks.push(
    await check("store.fresh_data_dir", async () => {
      const ws = await workspaceOpen();
      expect(
        ws.investigations.length === 0,
        "smoke must start from an empty store (BRANCHDESK_DATA_DIR)"
      );
      return `${ws.workspace.name}, no investigations`;
    })
  );

  checks.push(
    await check("ipc.app_version", async () => {
      const v = await appVersion();
      expect(/^\d+\.\d+\.\d+/.test(v.version), `bad version ${v.version}`);
      return `${v.name} ${v.version}, tauri ${v.tauri_version}`;
    })
  );
  checks.push(
    await check("ui.welcome_window", async () => {
      await waitFor(
        () => document.querySelector(".launcher"),
        10_000,
        "welcome window"
      );
      await waitFor(
        () =>
          (Math.abs(window.innerWidth - 900) < 4 &&
            Math.abs(window.innerHeight - 590) < 4) ||
          null,
        5000,
        `welcome size (now ${window.innerWidth}×${window.innerHeight})`
      );
      for (const n of ["New investigation", "Open repository…", "Open sample"])
        expect(!!buttonNamed(n), `${n} button`);
      await waitFor(
        () =>
          /Version \d/.test(
            document.querySelector(".launcher-version")?.textContent ?? ""
          ) || null,
        5000,
        "version shown"
      );
      await settle();
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      const shot = await smokeCapture("welcome").catch(() => null);
      return `welcome window ${window.innerWidth}×${window.innerHeight}: New investigation, Open repository…, Open sample, version${shot ? "; shot" : ""}`;
    })
  );
  checks.push(
    await check("ipc.open_sample", async () => {
      const s = await openSample();
      const good = s.runs.find((r) => r.run_id === "good");
      const bad = s.runs.find((r) => r.run_id === "bad");
      const broken = s.runs.find((r) => r.run_id === "bad-malformed-line");
      if (!good || !bad) throw new Error("good/bad runs missing");
      expect(
        good.event_count === 16 && good.errors.length === 0,
        "good run metadata"
      );
      expect(
        bad.event_count === 16 && bad.errors.length === 0,
        "bad run metadata"
      );
      expect(
        broken?.errors[0]?.line === 7,
        "malformed line reported at line 7"
      );
      return `${s.runs.length} runs; good ${good.event_count} events, bad ${bad.event_count} events`;
    })
  );
  checks.push(
    await check("ipc.compare_sample_runs", async () => {
      const r = await compareSampleRuns("good", "bad");
      const f = r.first_difference;
      const row = f?.row != null ? r.rows[f.row] : undefined;
      expect(r.verdict === "difference", `verdict ${r.verdict}`);
      if (!f || !row) throw new Error("no first difference row");
      expect(
        f.kind === "observed" && row.step === "cache.merge",
        `first difference ${row.step}`
      );
      const retry = await compareSampleRuns("good", "good-retry");
      expect(
        retry.verdict === "no_business_difference",
        `retry verdict ${retry.verdict}`
      );
      return `good→bad first difference ${row.operation}/${row.step} (${f.kind}, ${f.confidence}); ${r.rows.length} rows`;
    })
  );
  checks.push(
    await check("gate.open_sample_jump_read_snapshots", async () => {
      let actions = 0;
      const open = await waitFor(() => buttonNamed("Open sample"));
      open.click();
      actions++;
      await waitFor(() =>
        document.querySelector("[role=listbox] [role=option]")
      );
      const jump = await waitFor(() => {
        const b = buttonNamed("Jump to first difference");
        return b && !b.disabled ? b : null;
      });
      jump.click();
      actions++;
      const inspector = await waitFor(() =>
        document.querySelector<HTMLElement>("aside.inspector")
      );
      const base =
        inspector.querySelector("[aria-label='Baseline payload']")
          ?.textContent ?? "";
      const cand =
        inspector.querySelector("[aria-label='Candidate payload']")
          ?.textContent ?? "";
      expect(
        inspector.textContent?.includes("cache.merge") ?? false,
        "inspector shows cache.merge"
      );
      expect(
        base.includes('"after_count": 2') && cand.includes('"after_count": 3'),
        "both snapshots readable"
      );
      // is the candidate snapshot on screen without scrolling the inspector?
      const candSection = inspector.querySelector<HTMLElement>(
        "[aria-label='Candidate snapshot']"
      );
      const box = inspector.getBoundingClientRect();
      const top = candSection?.getBoundingClientRect().top ?? Infinity;
      const needsScroll = top > box.bottom - 40;
      if (needsScroll) actions++; // one scroll inside the inspector
      expect(actions <= 3, `${actions} actions`);
      return `${actions} actions at ${window.innerWidth}×${window.innerHeight}: Open sample, Jump to first difference${needsScroll ? ", scroll inspector to Candidate" : ""}`;
    })
  );

  checks.push(
    await check("ui.workspace_after_welcome_statusbar_version", async () => {
      const el = await waitFor(() =>
        document.querySelector("[data-testid=app-version]")
      );
      // Rust sized the window for the workspace (the smoke's fixed 1280 × 800)
      await waitFor(
        () => (window.innerWidth >= 1270 && window.innerHeight >= 780) || null,
        5000,
        `workspace size (now ${window.innerWidth}×${window.innerHeight})`
      );
      expect(!document.querySelector(".launcher"), "welcome window gone");
      return `${window.innerWidth}×${window.innerHeight}; ${el.textContent ?? ""}`;
    })
  );
  checks.push(
    await check("gate.note_from_compare", async () => {
      const pin = await waitFor(() => buttonNamed("Pin and add note"));
      pin.click();
      const box = await waitFor(noteBox);
      expect(
        document.activeElement === box,
        "note box has focus after pinning"
      );
      typeInto(box, NOTE_TEXT);
      expect(
        saveStatus() === "Edited",
        `status right after typing: ${saveStatus()}`
      );
      await waitFor(() => saveStatus() === "Saved", 5000);
      return `pinned cache.merge, note saved (status went Edited → Saved after commit)`;
    })
  );

  await gitPhaseOne(checks);
  await reviewPhaseOne(checks);

  // Layout matrix: real window sizes and WebView zoom, both themes.
  const themeBefore = readTheme();
  const layouts: {
    name: string;
    w: number;
    h: number;
    zoom: number;
    theme: "light" | "dark";
  }[] = [
    { name: "1280x800-light", w: 1280, h: 800, zoom: 1, theme: "light" },
    { name: "1280x800-dark", w: 1280, h: 800, zoom: 1, theme: "dark" },
    { name: "1024x700-light", w: 1024, h: 700, zoom: 1, theme: "light" },
    { name: "1024x700-dark", w: 1024, h: 700, zoom: 1, theme: "dark" },
    { name: "1440x900-light", w: 1440, h: 900, zoom: 1, theme: "light" },
    { name: "1440x900-dark", w: 1440, h: 900, zoom: 1, theme: "dark" },
    {
      name: "1280x800-zoom125-light",
      w: 1280,
      h: 800,
      zoom: 1.25,
      theme: "light"
    },
    {
      name: "1280x800-zoom125-dark",
      w: 1280,
      h: 800,
      zoom: 1.25,
      theme: "dark"
    }
  ];
  for (const l of layouts) {
    checks.push(
      await check(`layout.${l.name}`, async () => {
        void smokeLog(`layout ${l.name}: resizing`);
        await smokeLayout(l.w, l.h, l.zoom);
        void smokeLog(`layout ${l.name}: resized`);
        document
          .querySelector<HTMLInputElement>(
            `input[name=theme][value=${l.theme}]`
          )
          ?.click();
        await settle();
        void smokeLog(`layout ${l.name}: settled`);
        const problems = layoutProblems();
        const drawer =
          getComputedStyle(
            await waitFor(() => document.querySelector("aside.inspector"))
          ).position === "absolute";
        const expectDrawer = window.innerWidth < 1080;
        if (drawer !== expectDrawer)
          problems.push(
            `inspector ${drawer ? "drawer" : "docked"} at ${window.innerWidth}px`
          );
        if (document.documentElement.getAttribute("data-theme") !== l.theme)
          problems.push("theme not applied");
        expect(problems.length === 0, problems.join("; "));
        return `viewport ${window.innerWidth}×${window.innerHeight} css px, inspector ${drawer ? "drawer" : "docked"}`;
      })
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
  document
    .querySelector<HTMLInputElement>(`input[name=theme][value=${themeBefore}]`)
    ?.click();
  await livePhaseOne(checks);
  await androidPhaseOne(checks);
  await backendPhaseOne(checks);
  await iosPhaseOne(checks);
  await dbPhaseOne(checks);
  await demoPhaseOne(checks);
  await handoffPhaseOne(checks);
  await shellPhaseOne(checks);
  goTo("Compare");
  await reopenInspector();
  await settle(); // let the session save settle before closing
  await smokeClose(report());
}

/** After a restart the welcome window shows first: reopen the investigation open at the last close (one click). */
async function continueFromWelcome(): Promise<string> {
  const b = await waitFor(
    () =>
      document.querySelector<HTMLButtonElement>(".launcher-item[data-last]"),
    10_000,
    "last investigation in the welcome window"
  );
  const title = b.querySelector(".launcher-item-title")?.textContent ?? "";
  b.click();
  await waitFor(
    () => (document.querySelector(".launcher") ? null : true),
    10_000,
    "workspace after the welcome window"
  );
  return title;
}

async function phaseTwo(checks: SmokeCheck[]) {
  checks.push(
    await check(
      "restart.welcome_window_offers_last_investigation",
      async () =>
        `reopened “${await continueFromWelcome()}” from the welcome window`
    )
  );
  checks.push(
    await check("restart.pane_widths_restored", async () => {
      const edge = await waitFor(
        () =>
          document.querySelector<HTMLElement>(
            "[role=separator][aria-label='Resize sidebar']"
          ),
        10_000,
        "sidebar edge"
      );
      expect(
        edge.getAttribute("aria-valuenow") === "280",
        `sidebar ${edge.getAttribute("aria-valuenow")} after restart`
      );
      return "sidebar 280 px after restart";
    })
  );
  checks.push(
    await check("restart.row_and_note_restored", async () => {
      const inspector = await waitFor(() =>
        document.querySelector<HTMLElement>("aside.inspector")
      );
      const box = await waitFor(noteBox);
      const cmp = await compareSampleRuns("good", "bad");
      const list = document.querySelector("[role=listbox]");
      expect(
        inspector.textContent?.includes("cache.merge") ?? false,
        "inspector shows cache.merge"
      );
      expect(
        box.value === NOTE_TEXT,
        `note text after restart: ${JSON.stringify(box.value)}`
      );
      expect(saveStatus() === "Saved", `status ${saveStatus()}`);
      expect(
        !document.body.textContent?.includes("Recovered text"),
        "came from the database, not a local draft"
      );
      expect(
        list?.getAttribute("aria-activedescendant") ===
          `row-${cmp.first_difference?.row}`,
        `selected ${list?.getAttribute("aria-activedescendant")}`
      );
      return `one click in the welcome window: Compare reopened on row ${cmp.first_difference?.row} (cache.merge) with the note, status Saved`;
    })
  );
  await gitPhaseTwo(checks);
  await reviewPhaseTwo(checks);
  checks.push(
    await check("live.recorded_run_survives_restart", async () => {
      const ws = await workspaceOpen();
      const session = ws.session as { investigation_id?: string } | null;
      const inv = await investigationOpen(session?.investigation_id ?? "");
      const live = inv.runs.filter((r) => r.label.startsWith("Live:"));
      const kept = live.filter((r) => r.persistence === "recorded");
      const labels = kept.map((r) => r.label).sort();
      expect(
        JSON.stringify(labels) ===
          JSON.stringify([
            "Live: Pixel_B (emulator-5556) · com.example.ledger",
            "Live: Synthetic, 500 lines/s",
            "Live: iPhone 17 Pro · iOS 26.4 (EB89737D) · Ledger"
          ]),
        `recorded live runs ${JSON.stringify(live.map((r) => [r.label, r.persistence]))}`
      );
      expect(
        live.every((r) => r.persistence === "recorded"),
        "live-only runs were discarded at startup"
      );
      const synthetic = kept.find(
        (r) => r.label === "Live: Synthetic, 500 lines/s"
      );
      expect(
        (synthetic?.event_count ?? 0) > 4000,
        `event_count ${synthetic?.event_count}`
      );
      return `3 recorded live runs (synthetic ${synthetic?.event_count} lines, iOS, Android); live-only runs were dropped at startup`;
    })
  );
  checks.push(
    await check("http.variables_and_history_after_restart", async () => {
      const ws = (await workspaceOpen()).workspace.id;
      const h = await httpWorkspace(ws);
      const local = h.envs.find((e) => e.name === "local");
      expect(
        local?.secrets.token === true,
        `token in Keychain after restart: ${JSON.stringify(local?.secrets)}`
      );
      expect(
        !JSON.stringify(h).includes(SMOKE_TOKEN),
        "the secret value never reaches the WebView"
      );
      expect(
        h.requests.length === 1 && h.requests[0]?.method === "POST",
        `${h.requests.length} saved requests`
      );
      return `saved request and variables restored; token still in the Keychain (value not sent to the WebView)`;
    })
  );
  checks.push(
    await check("db.profiles_and_queries_after_restart", async () => {
      const ws = (await workspaceOpen()).workspace.id;
      const w = await dbWorkspace(ws);
      const pgp = w.profiles.find((p) => p.config.kind === "postgres");
      expect(
        pgp?.has_password === true,
        "the password is still in the Keychain"
      );
      expect(
        !JSON.stringify(w).includes("reader-not-a-real-password"),
        "the password never reaches the WebView"
      );
      expect(
        w.queries.some((q) => q.name === "Transaction of a request"),
        "saved query restored"
      );
      return `${w.profiles.length} connections (password in the Keychain, not sent to the WebView), ${w.queries.length} saved query`;
    })
  );
  checks.push(
    await check("close.pending_edit_typed", async () => {
      const box = await waitFor(noteBox);
      typeInto(box, EDIT_TEXT);
      expect(saveStatus() === "Edited", `status ${saveStatus()}`);
      return "typed, autosave not yet run; closing the window now";
    })
  );
}

const SAVED_LAYOUT = "branchdesk.smoke.saved-layout";

async function phaseThree(checks: SmokeCheck[]) {
  checks.push(
    await check(
      "restart.welcome_window_again",
      async () => `reopened “${await continueFromWelcome()}”`
    )
  );
  checks.push(
    await check("restart.person_layout_put_back", async () => {
      const saved = localStorage.getItem(SAVED_LAYOUT);
      if (saved === null) return "nothing to put back";
      if (saved === "") localStorage.removeItem("branchdesk.layout");
      else localStorage.setItem("branchdesk.layout", saved);
      localStorage.removeItem(SAVED_LAYOUT);
      return saved
        ? `layout ${saved} put back`
        : "no layout before the smoke: removed";
    })
  );
  checks.push(
    await check("keychain.smoke_items_removed", async () => {
      const ws = (await workspaceOpen()).workspace.id;
      const n = (await smokeKeychainCleanup(ws)) + (await smokeDbCleanup(ws));
      const local = (await httpWorkspace(ws)).envs.find(
        (e) => e.name === "local"
      );
      const pgp = (await dbWorkspace(ws)).profiles.find(
        (p) => p.config.kind === "postgres"
      );
      expect(
        n >= 2 && local?.secrets.token === false && pgp?.has_password === false,
        `removed ${n}; token set: ${String(local?.secrets.token)}; db password: ${String(pgp?.has_password)}`
      );
      return `${n} Keychain item(s) of the smoke's own service removed (the script checks with \`security\`)`;
    })
  );
  checks.push(
    await check("close.edit_flushed_to_db", async () => {
      const ws = await workspaceOpen();
      const session = ws.session as { investigation_id?: string } | null;
      if (!session?.investigation_id) throw new Error("no session saved");
      const inv = await investigationOpen(session.investigation_id);
      const rows = inv.evidence.filter((e) => e.kind === "compare_row");
      const note = inv.notes.find((n) => n.evidence_id === rows[0]?.id);
      expect(
        rows.length === 1 &&
          rows[0]?.title === "refresh_transactions cache.merge",
        "one row pin"
      );
      expect(
        note?.body === EDIT_TEXT,
        `db note: ${JSON.stringify(note?.body)}`
      );
      return `note revision ${note?.revision} holds the edit typed before closing`;
    })
  );
  checks.push(
    await check("restart.ui_shows_flushed_edit", async () => {
      const box = await waitFor(noteBox);
      expect(box.value === EDIT_TEXT, `ui note: ${JSON.stringify(box.value)}`);
      expect(saveStatus() === "Saved", `status ${saveStatus()}`);
      return "Saved, no recovered draft needed";
    })
  );
  checks.push(
    await check("git.evidence_in_db_after_restarts", async () => {
      const ws = await workspaceOpen();
      const session = ws.session as { investigation_id?: string } | null;
      const inv = await investigationOpen(session?.investigation_id ?? "");
      const ev = inv.evidence.find((e) => e.kind === "git_hunk");
      if (!ev) throw new Error("no git_hunk evidence");
      const snap = ev.snapshot as {
        branch?: string;
        file?: { hunks?: { text: string }[] };
      };
      const text = snap.file?.hunks?.[0]?.text ?? "";
      expect(snap.branch === "main", `pinned branch ${snap.branch}`);
      expect(
        text.includes("dedupe([...a, ...b])") && !text.includes("new Set"),
        "pinned hunk is the old diff"
      );
      const note = inv.notes.find((n) => n.evidence_id === ev.id);
      expect(note?.body === GIT_NOTE, `git note ${JSON.stringify(note?.body)}`);
      expect(
        ws.workspace.root_path?.endsWith("kho thử nghiệm") ?? false,
        `repo ${ws.workspace.root_path}`
      );
      return `${ev.title} on main, with its note, after 2 restarts and a branch switch`;
    })
  );
  checks.push(
    await check("store.search_workspace", async () => {
      const ws = await workspaceOpen();
      const hits = await workspaceSearch(ws.workspace.id, "LOCAL_7F3A");
      const titles = hits.map((h) => h.title).sort();
      expect(
        JSON.stringify(titles) ===
          JSON.stringify([
            "1 row × 7 columns from Transaction of a request (local)",
            "refresh_transactions cache.merge"
          ]),
        JSON.stringify(titles)
      );
      return `2 hits: the note on the compare row and the note on the pinned DB row`;
    })
  );
}

// ---- Change review --------------------------------------------------------------

const REVIEW_NOTE = "Review smoke: cache merge looks right";

function reviewFile(path: string): HTMLElement | undefined {
  return [...document.querySelectorAll<HTMLElement>("li.review-file")].find(
    (li) => li.querySelector(".review-path")?.getAttribute("title") === path
  );
}

async function reviewRefresh() {
  const b = await waitFor(() =>
    document.querySelector<HTMLButtonElement>(
      "main [data-action=review-refresh]:not(:disabled)"
    )
  );
  b.click();
}

async function reviewPhaseOne(checks: SmokeCheck[]) {
  checks.push(
    await check("review.records_uncommitted_changes", async () => {
      goTo("Review");
      await reviewRefresh();
      await waitFor(() => reviewFile("src/cache.ts"), 10000, "src/cache.ts in the review");
      const title = textOf("h2.review-title");
      expect(/^#1 Changes on main/.test(title), `title ${title}`);
      expect(
        !!reviewFile("tài liệu/ghi chú có dấu cách.md"),
        "unicode path with spaces listed"
      );
      // the sensitive file is listed but its lines are never shown or stored
      const env = [...document.querySelectorAll<HTMLButtonElement>(".review-item-pick")].find(
        (b) => b.querySelector(".review-item-path")?.textContent === ".env"
      );
      if (!env) throw new Error("no timeline entry for .env");
      env.click();
      await waitFor(() => textOf(".review-diff").includes("Content not shown: sensitive file name"));
      const body = document.body.textContent ?? "";
      expect(
        !body.includes("smoke-hunter2") && !body.includes("smoke-not-a-secret"),
        "no secret on screen"
      );
      return `${title}: ${document.querySelectorAll("li.review-file").length} files, .env withheld, no secret on screen`;
    })
  );
  checks.push(
    await check("review.verdict_and_note", async () => {
      const li = await waitFor(() => reviewFile("src/cache.ts"));
      const good = li.querySelector<HTMLButtonElement>(".review-verdict-btn.is-good");
      if (!good) throw new Error("no Good button");
      good.click();
      await waitFor(
        () => reviewFile("src/cache.ts")?.querySelector(".is-good")?.getAttribute("aria-pressed") === "true",
        5000,
        "Good pressed"
      );
      try {
        await waitFor(() => textOf(".review-summary .muted").startsWith("1 good,"), 5000);
      } catch {
        throw new Error(
          `progress not updated: summary "${textOf(".review-summary")}", row "${reviewFile("src/cache.ts")?.textContent ?? "gone"}"`
        );
      }
      const box = await waitFor(() => document.querySelector<HTMLTextAreaElement>("#review-note"));
      typeInto(box, REVIEW_NOTE);
      const add = await waitFor(() => {
        const b = buttonNamed("Add note");
        return b && !b.disabled ? b : null;
      });
      add.click();
      await waitFor(() => textOf(".review-timeline").includes(REVIEW_NOTE), 5000, "note in the timeline");
      return `src/cache.ts marked Good (${textOf(".review-summary .muted")}), note added to the timeline`;
    })
  );
  // the next checks (layouts) work on Compare with the inspector open, whatever happened above
  goTo("Compare");
  await reopenInspector();
}

async function reviewPhaseTwo(checks: SmokeCheck[]) {
  checks.push(
    await check("review.history_after_restart_and_branch_switch", async () => {
      goTo("Review");
      await reviewRefresh();
      const first = await waitFor(
        () =>
          [...document.querySelectorAll<HTMLButtonElement>(".review-session-pick")].find((b) =>
            b.querySelector(".review-session-title")?.textContent?.startsWith("#1 ")
          ),
        10000,
        "review #1 listed"
      );
      first.click();
      await waitFor(() => textOf(".review-timeline").includes(REVIEW_NOTE), 5000, "note kept");
      const sessions = document.querySelectorAll(".review-session-pick").length;
      goTo("Compare");
      return `${sessions} review(s) listed; #1 ${textOf(".review-head .muted").split(",")[0]} with its note`;
    })
  );
}

// ---- Git context (stage 06) ------------------------------------------------------

async function gitPhaseOne(checks: SmokeCheck[]) {
  checks.push(
    await check("git.set_repo_path_with_spaces_unicode", async () => {
      const repo = await smokeRepo();
      if (!repo) throw new Error("BRANCHDESK_SMOKE_REPO not set");
      const ws = await workspaceOpen();
      const w = await workspaceSetRepo(ws.workspace.id, repo);
      expect(
        w.root_path?.endsWith("kho thử nghiệm") ?? false,
        `root ${w.root_path}`
      );
      goTo("Git");
      await waitFor(() => textOf(".repo-name") === "kho thử nghiệm");
      return `workspace repo set by path (native picker not driven); Git view shows ${textOf(".repo-name")}`;
    })
  );
  checks.push(
    await check("git.record_baseline_on_main", async () => {
      await recordGit("Good");
      await waitFor(() => textOf("h2.git-branch").startsWith("main @"));
      const unstaged = textOf("section[aria-label='Unstaged changes']");
      const staged = textOf("section[aria-label='Staged changes']");
      const body = document.body.textContent ?? "";
      expect(staged.includes("src/sync.ts"), "staged src/sync.ts");
      expect(
        unstaged.includes("tài liệu/ghi chú có dấu cách.md") &&
          unstaged.includes("+hai"),
        "unicode path with spaces + hunk"
      );
      expect(
        unstaged.includes("assets/logo.bin") && unstaged.includes("binary"),
        "binary file listed as binary"
      );
      expect(
        unstaged.includes("Content not stored: sensitive file name"),
        ".env withheld"
      );
      expect(unstaged.includes("[REDACTED]"), "password value redacted");
      expect(
        !body.includes("smoke-hunter2") && !body.includes("smoke-not-a-secret"),
        "no secret on screen"
      );
      return `${textOf("h2.git-branch")}: 1 staged, 5 unstaged incl. unicode path, binary, .env withheld, 1 value redacted`;
    })
  );
  checks.push(
    await check("git.pin_hunk_with_note", async () => {
      const file = await waitFor(() =>
        [
          ...document.querySelectorAll<HTMLElement>(
            "section[aria-label='Unstaged changes'] .git-file"
          )
        ].find((f) =>
          f
            .querySelector(".git-file-toggle")
            ?.textContent?.includes("src/cache.ts")
        )
      );
      const pin = [...file.querySelectorAll<HTMLButtonElement>("button")].find(
        (b) => b.textContent === "Pin hunk"
      );
      if (!pin) throw new Error("no Pin hunk");
      pin.click();
      const box = await waitFor(() =>
        file.querySelector<HTMLTextAreaElement>("textarea.note-text")
      );
      expect(document.activeElement === box, "note box focused after pin");
      typeInto(box, GIT_NOTE);
      await waitFor(
        () =>
          file.querySelector("[data-testid=save-status]")?.textContent ===
          "Saved",
        5000
      );
      return "pinned src/cache.ts hunk 1 on main, note saved";
    })
  );
  checks.push(
    await check("git.compare_strip_one_side", async () => {
      goTo("Compare");
      await waitFor(() =>
        textOf(".git-strip").includes("Only one run has Git context.")
      );
      expect(textOf(".git-strip").includes("main @"), "baseline side shown");
      await reopenInspector();
      return textOf(".git-strip").replace(/\s+/g, " ").slice(0, 160);
    })
  );
}

async function gitPhaseTwo(checks: SmokeCheck[]) {
  checks.push(
    await check("git.pin_survives_branch_switch_and_restart", async () => {
      goTo("Notes");
      const card = await waitFor(() =>
        [...document.querySelectorAll<HTMLElement>("li.note-card")].find((c) =>
          c.textContent?.includes("src/cache.ts @@")
        )
      );
      const text = card.textContent ?? "";
      expect(
        text.includes("main @") && text.includes("dedupe([...a, ...b])"),
        "old diff on main"
      );
      expect(!text.includes("new Set"), "not the repository's current content");
      expect(
        card.querySelector<HTMLTextAreaElement>("textarea")?.value === GIT_NOTE,
        "note restored"
      );
      return "repo is on fix/dedupe-merge now; the pin still shows main's uncommitted hunk and its note";
    })
  );
  checks.push(
    await check("git.record_candidate_on_new_branch", async () => {
      goTo("Git");
      await recordGit("Bad");
      await waitFor(() =>
        textOf("h2.git-branch").startsWith("fix/dedupe-merge @")
      );
      await settle();
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      return `${textOf("h2.git-branch")}, ${textOf(".git-subject")}`;
    })
  );
  try {
    const shot = await smokeCapture("git-view");
    if (shot) checks.push({ name: "shot.git-view", ok: true, detail: shot });
  } catch (e) {
    checks.push({ name: "shot.git-view", ok: false, detail: String(e) });
  }
  checks.push(
    await check("git.compare_committed_and_uncommitted", async () => {
      goTo("Compare");
      await waitFor(() =>
        textOf(".git-strip").includes("1 commit only in candidate")
      );
      const t = textOf(".git-strip");
      expect(t.includes("Dedupe merged rows by id"), "commit subject");
      expect(
        t.includes("main @") && t.includes("fix/dedupe-merge @"),
        "both heads"
      );
      expect(
        /(1 uncommitted path differs|\d+ uncommitted paths differ): /.test(t),
        "uncommitted paths differ"
      );
      await reopenInspector();
      await settle();
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      return t.replace(/\s+/g, " ").slice(0, 200);
    })
  );
  try {
    const shot = await smokeCapture("compare-git-strip");
    if (shot)
      checks.push({ name: "shot.compare-git-strip", ok: true, detail: shot });
  } catch (e) {
    checks.push({
      name: "shot.compare-git-strip",
      ok: false,
      detail: String(e)
    });
  }
}

// ---- live capture (stage 07) -------------------------------------------------------

function setSelect(sel: HTMLSelectElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(
    HTMLSelectElement.prototype,
    "value"
  )?.set;
  setter?.call(sel, value);
  sel.dispatchEvent(new Event("change", { bubbles: true }));
}

function counters(): string {
  const spans = document.querySelectorAll("[data-testid=live-counters] > span");
  return Array.from(spans, (e) => e.textContent ?? "").join("; ");
}

function sleep(ms: number) {
  return new Promise((r) => setTimeout(r, ms));
}

async function currentInvestigation(): Promise<string> {
  const ws = await workspaceOpen();
  const id = (ws.session as { investigation_id?: string } | null)
    ?.investigation_id;
  if (!id) throw new Error("no investigation in session");
  return id;
}

async function livePhaseOne(checks: SmokeCheck[]) {
  checks.push(
    await check("live.500_lines_per_s_for_10_s", async () => {
      goTo("Live");
      const select = await waitFor(() =>
        document.querySelector<HTMLSelectElement>(".live-page select")
      );
      setSelect(select, "steady");
      const rec = document.querySelector<HTMLInputElement>(
        ".live-page input[name=record]"
      );
      if (rec && !rec.checked) rec.click();
      liveMetrics.reset();
      (await waitFor(() => buttonNamed("Start capture"))).click();
      await waitFor(() => textOf(".live-state").includes("Capturing"));
      const t0 = performance.now();
      await sleep(10_000);
      const secs = (performance.now() - t0) / 1000;
      const problems = layoutProblems();
      const c = counters();
      (await waitFor(() => buttonNamed("Stop capture"))).click();
      await waitFor(() => textOf(".live-state").startsWith("Stopped"), 10_000);
      await waitFor(() => /Recorded [\d,]+ lines/.test(textOf(".live-status")));
      const received = Number(
        /Received ([\d,]+)/.exec(c)?.[1]?.replace(/,/g, "") ?? 0
      );
      const dropped = Number(
        /Dropped ([\d,]+)/.exec(c)?.[1]?.replace(/,/g, "") ?? -1
      );
      const lat = liveMetrics.latencies;
      const p50 = percentile(lat, 50);
      const p95 = percentile(lat, 95);
      const max = Math.max(...lat);
      expect(
        received >= 4500 * (secs / 10),
        `received ${received} in ${secs.toFixed(1)} s`
      );
      expect(dropped === 0, `dropped ${dropped}`);
      expect(
        liveMetrics.commits * 20 < liveMetrics.lines,
        `${liveMetrics.commits} commits for ${liveMetrics.lines} lines`
      );
      expect(lat.length > 4000, `${lat.length} latency samples`);
      expect(p95 <= 250, `p95 read→frame ${p95} ms`);
      expect(problems.length === 0, problems.join("; "));
      return (
        `${received} lines in ${secs.toFixed(1)} s, 0 dropped; ${liveMetrics.commits} list commits for ${liveMetrics.lines} items; ` +
        `read→frame p50 ${p50} ms, p95 ${p95} ms, max ${max} ms (debug build, x86_64 under Rosetta); recorded`
      );
    })
  );
  try {
    const shot = await smokeCapture("live-steady");
    if (shot) checks.push({ name: "shot.live-steady", ok: true, detail: shot });
  } catch (e) {
    checks.push({ name: "shot.live-steady", ok: false, detail: String(e) });
  }
  checks.push(
    await check("live.faults_burst_malformed_exit_reconnect", async () => {
      const select = await waitFor(() =>
        document.querySelector<HTMLSelectElement>(".live-page select")
      );
      setSelect(select, "faults");
      const rec = document.querySelector<HTMLInputElement>(
        ".live-page input[name=record]"
      );
      if (rec?.checked) rec.click();
      (await waitFor(() => buttonNamed("Start capture"))).click();
      await waitFor(
        () =>
          textOf(".live-state").includes("generation 2") &&
          textOf(".live-state").includes("Capturing"),
        20_000
      );
      const c = counters();
      expect(
        c.includes("Malformed 1 invalid UTF-8, 1 cut, 1 without line end"),
        c
      );
      const log = textOf("[role=log]");
      expect(
        !log.includes("abc123secret") && !log.includes("not-a-real-secret"),
        "secrets redacted"
      );
      (await waitFor(() => buttonNamed("Stop capture"))).click();
      await waitFor(() => textOf(".live-state").startsWith("Stopped"), 10_000);
      await settle();
      const shot = await smokeCapture("live-faults").catch(() => null);
      return `burst of 5000 + faults, source exited, reconnected as generation 2; ${c}${shot ? "; shot" : ""}`;
    })
  );
  checks.push(
    await check("live.simulated_wake_new_generation", async () => {
      const inv = await currentInvestigation();
      const info = await captureStart(
        inv,
        { kind: "synthetic", profile: "steady", rate_per_sec: 200 },
        false
      );
      await sleep(300);
      await captureSimulateWake();
      let after = 0;
      let sawGap = false;
      const deadline = performance.now() + 5000;
      let gen = 1;
      while (performance.now() < deadline && !(sawGap && gen >= 2)) {
        const p = await capturePoll(info.id, after, 5000);
        after = p.items.at(-1)?.seq ?? after;
        sawGap ||= p.items.some(
          (i) => i.kind === "gap" && i.text.includes("asleep")
        );
        gen = p.info.generation;
        await sleep(100);
      }
      const stopped = await captureStop(info.id);
      expect(sawGap && gen >= 2, `gap ${sawGap}, generation ${gen}`);
      return `gap marked, generation ${gen}, stopped: ${stopped.capture.state.status}`;
    })
  );
  checks.push(
    await check("live.child_process_and_grandchild_stopped", async () => {
      const inv = await currentInvestigation();
      const info = await captureStart(inv, { kind: "smoke_process" }, false);
      let pids = "";
      const deadline = performance.now() + 5000;
      while (!pids && performance.now() < deadline) {
        const p = await capturePoll(info.id, 0, 50);
        pids = p.items.find((i) => i.text.startsWith("pids "))?.text ?? "";
        await sleep(50);
      }
      const t = performance.now();
      const stopped = await captureStop(info.id);
      const ms = Math.round(performance.now() - t);
      expect(pids !== "", "child printed its pids");
      expect(
        stopped.capture.state.status === "stopped",
        JSON.stringify(stopped.capture.state)
      );
      expect(ms < 3000, `stop took ${ms} ms`);
      return `${pids}; stopped in ${ms} ms (the script checks both pids are gone after this launch)`;
    })
  );
  checks.push(
    await check("live.child_left_running_at_close", async () => {
      const inv = await currentInvestigation();
      const info = await captureStart(inv, { kind: "smoke_process" }, false);
      await sleep(300);
      const running = (await captureList(inv)).filter(
        (c) => c.state.status === "running"
      );
      expect(
        running.some((c) => c.id === info.id),
        "capture running"
      );
      return "child capture left running; closing the window must end it (checked by the script)";
    })
  );
}

// ---- Android through the fake adb (stage 08) -----------------------------------------

/** What the Live view shows, for failure messages. */
function liveDiag(): string {
  const rows = liveRows();
  return JSON.stringify({
    state: textOf(".live-state"),
    counters: textOf("[data-testid=live-counters]"),
    rows: rows.length,
    first: rows.slice(0, 4),
    stderr: textOf(".live-status details pre").slice(0, 300)
  });
}

function liveRows(): string[] {
  return [...document.querySelectorAll(".live-list .live-row")].map(
    (r) => r.textContent ?? ""
  );
}

async function androidPhaseOne(checks: SmokeCheck[]) {
  let captureId = "";
  checks.push(
    await check("android.devices_listed_one_of_two_chosen", async () => {
      goTo("Live");
      const select = await waitFor(() =>
        document.querySelector<HTMLSelectElement>(".live-page select")
      );
      setSelect(select, "android");
      const radios = await waitFor(() => {
        const r = [
          ...document.querySelectorAll<HTMLInputElement>(
            ".android-devices input[type=radio]"
          )
        ];
        return r.length === 3 ? r : null;
      }).catch(() => {
        throw new Error(
          `device list: ${JSON.stringify(textOf(".android-picker") || textOf(".live-page").slice(0, 300))}`
        );
      });
      const picker = textOf(".android-picker");
      expect(
        /adb 1\.0\.41 \(99\.0\.0-fake\)/.test(picker) &&
          picker.includes("found via BRANCHDESK_ADB"),
        picker.slice(0, 200)
      );
      expect(
        radios[2]?.disabled === true &&
          picker.includes("accept the USB debugging prompt"),
        "unauthorized device refused with the fix"
      );
      expect(
        picker.includes("Pixel_A (emulator-5554)") &&
          picker.includes("Pixel_B (emulator-5556)"),
        "two emulators of one model told apart"
      );
      expect(
        buttonNamed("Start capture")?.disabled === true,
        "Start waits for a choice"
      );
      radios[1]?.click();
      const app = await waitFor(
        () => {
          const s = document.querySelectorAll<HTMLSelectElement>(
            ".android-filter select"
          )[0];
          return s &&
            [...s.options].some((o) => o.value === "com.example.ledger")
            ? s
            : null;
        },
        10_000,
        `app list: ${textOf(".android-filter")}`
      );
      setSelect(app, "com.example.ledger");
      const rec = document.querySelector<HTMLInputElement>(
        ".live-page input[name=record]"
      );
      if (rec?.checked) rec.click();
      (await waitFor(() => buttonNamed("Start capture")))?.click();
      await waitFor(
        () => textOf(".live-state").includes("Capturing") || null,
        10_000,
        "capturing"
      ).catch(() => {
        throw new Error(
          `not capturing: state ${JSON.stringify(textOf(".live-state"))}, alert ${JSON.stringify(textOf(".live-page [role=alert]"))}, start disabled ${String(buttonNamed("Start capture")?.disabled)}`
        );
      });
      const inv0 = await currentInvestigation();
      const deadline = performance.now() + 15_000;
      let n = 0;
      while (n < 20 && performance.now() < deadline) {
        const cap = (await captureList(inv0)).find(
          (c) =>
            c.state.status === "running" && c.label.includes("emulator-5556")
        );
        n = cap
          ? (await capturePoll(cap.id, 0, 5000)).items.filter(
              (i) => i.log?.tag === "ReactNativeJS"
            ).length
          : 0;
        await new Promise((r) => setTimeout(r, 200));
      }
      if (n < 20) throw new Error(`few app lines (${n}): ${liveDiag()}`);
      const inv = await currentInvestigation();
      const cap = (await captureList(inv)).find(
        (c) => c.state.status === "running" && c.label.includes("emulator-5556")
      );
      expect(
        cap?.label === "Pixel_B (emulator-5556) · com.example.ledger",
        `label ${cap?.label ?? "none"}`
      );
      if (!cap) throw new Error("no running Android capture");
      captureId = cap.id;
      const p = await capturePoll(cap.id, 0, 5000);
      const lines = p.items.filter((i) => i.kind === "line");
      expect(
        lines.every((i) => i.log?.pid === 5100),
        "only the app's pid"
      );
      expect(
        lines.every((i) => i.request_id?.startsWith("req_emulator-5556_")),
        "only the chosen device"
      );
      expect(
        lines.every(
          (i) =>
            !i.text.includes("not-a-real-secret") &&
            !i.text.includes("abc123secret")
        ),
        "redacted"
      );
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      return `3 devices (1 unauthorized, refused); Pixel_B (emulator-5556) chosen; ${lines.length} lines, all pid 5100 of com.example.ledger, all from emulator-5556`;
    })
  );
  checks.push(
    await check("android.app_restart_followed", async () => {
      await smokeFakeAdb("restart", "emulator-5556");
      await waitFor(
        () =>
          liveRows().some((r) =>
            r.includes("com.example.ledger restarted: pid 5100 → 5200")
          ),
        10_000
      );
      const marker = (await capturePoll(captureId, 0, 5000)).items.find((i) =>
        i.text.includes("restarted: pid 5100 → 5200")
      );
      if (!marker) throw new Error("no restart marker item");
      let newPid = 0;
      const deadline = performance.now() + 5000;
      while (!newPid && performance.now() < deadline) {
        const later = (await capturePoll(captureId, marker.seq, 5000)).items;
        newPid = later.find((i) => i.log?.pid === 5200)?.log?.pid ?? 0;
        await new Promise((r) => setTimeout(r, 100));
      }
      expect(newPid === 5200, "lines from the new pid follow");
      return 'marker "com.example.ledger restarted: pid 5100 → 5200" shown; lines from pid 5200 follow';
    })
  );
  checks.push(
    await check("android.unplug_gap_workspace_usable_replug", async () => {
      // pin a line first, with a note
      const row = await waitFor(() =>
        [
          ...document.querySelectorAll<HTMLElement>(".live-list .live-row")
        ].find((r) => r.textContent?.includes("ReactNativeJS"))
      );
      buttonNamed("Pause view")?.click();
      row.click();
      (
        await waitFor(() =>
          [
            ...document.querySelectorAll<HTMLButtonElement>(
              ".live-detail button"
            )
          ].find((b) => b.textContent === "Pin line")
        )
      )?.click();
      await waitFor(() =>
        textOf(".live-detail").includes(
          "Pinned: 1 line from Pixel_B (emulator-5556)"
        )
      );
      const before = (await capturePoll(captureId, 0, 1)).info;
      await smokeFakeAdb("unplug", "emulator-5556");
      await waitFor(
        () =>
          textOf(".live-state").includes(
            "Waiting: emulator-5556 is not connected."
          ),
        10_000
      );
      await waitFor(() =>
        liveRows().some((r) => r.includes("Gap") && r.includes("exit code 255"))
      );
      // the workspace keeps working while the device is away
      goTo("Notes");
      await waitFor(
        () =>
          textOf(".page").includes("1 line from Pixel_B (emulator-5556)") &&
          textOf(".page").includes("ReactNativeJS (pid 5100)")
      );
      await shot("android-notes-while-unplugged", checks);
      goTo("Live");
      await waitFor(() => textOf(".live-state").includes("Waiting:"));
      await shot("android-unplugged", checks);
      await smokeFakeAdb("replug", "emulator-5556");
      await waitFor(
        () =>
          textOf(".live-state").includes("Capturing") &&
          textOf(".live-state").includes("generation 2"),
        15_000
      );
      await new Promise((r) => setTimeout(r, 800));
      let all: { request_id?: string; kind: string }[] = [];
      let after = 0;
      for (;;) {
        const p = await capturePoll(captureId, after, 5000);
        if (p.items.length === 0) break;
        after = p.items.at(-1)?.seq ?? after;
        all = all.concat(p.items);
      }
      const ids = all
        .filter((i) => i.kind === "line" && i.request_id)
        .map((i) => i.request_id);
      expect(
        new Set(ids).size === ids.length,
        `${ids.length - new Set(ids).size} lines repeated after reconnect`
      );
      const t = performance.now();
      buttonNamed("Stop capture")?.click();
      await waitFor(() => textOf(".live-state").startsWith("Stopped"), 10_000);
      const ms = Math.round(performance.now() - t);
      return `pinned before unplug; waiting shown + gap; Notes usable while unplugged; generation 2 after replug; ${ids.length} request lines, none repeated; stopped in ${ms} ms (gen 1 ended at seq ${before.last_seq})`;
    })
  );
}

async function shot(name: string, checks: SmokeCheck[]) {
  try {
    const path = await smokeCapture(name);
    if (path) checks.push({ name: `shot.${name}`, ok: true, detail: path });
  } catch (e) {
    checks.push({ name: `shot.${name}`, ok: false, detail: String(e) });
  }
}

// ---- backend log, correlation, HTTP (stage 09) ------------------------------------------

const SMOKE_TOKEN = "smoke-not-a-real-token";

function setInput(el: HTMLInputElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(
    HTMLInputElement.prototype,
    "value"
  )?.set;
  setter?.call(el, value);
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

function byLabel<T extends HTMLElement>(label: string): T | null {
  return document.querySelector<T>(`[aria-label="${label}"]`);
}

async function startFromPicker(
  kind: string,
  pick: () => Promise<void>,
  expectLabel: string
) {
  buttonNamed("New capture")?.click();
  const select = await waitFor(
    () => document.querySelector<HTMLSelectElement>(".live-page select"),
    10_000,
    "source select"
  );
  setSelect(select, kind);
  await pick();
  const rec = document.querySelector<HTMLInputElement>(
    ".live-page input[name=record]"
  );
  if (rec?.checked) rec.click();
  const start = await waitFor(
    () => {
      const b = buttonNamed("Start capture");
      return b && !b.disabled ? b : null;
    },
    10_000,
    "Start enabled"
  );
  start.click();
  await waitFor(
    () =>
      (textOf(".live-state").includes("Capturing") &&
        textOf(".live-state").includes(expectLabel)) ||
      null,
    15_000,
    `capturing ${expectLabel}`
  ).catch(() => {
    throw new Error(
      `not capturing ${expectLabel}: alert ${JSON.stringify(textOf(".live-page [role=alert]"))}, start button ${JSON.stringify(buttonNamed("Start capture")?.outerHTML ?? "none")}, ${liveDiag()}`
    );
  });
}

async function backendPhaseOne(checks: SmokeCheck[]) {
  const ws = (await workspaceOpen()).workspace.id;
  let backendId = "";
  checks.push(
    await check(
      "backend.gate_mobile_request_to_its_backend_event",
      async () => {
        const src = await smokeBackendSource(ws);
        if (!src) throw new Error("no smoke backend source");
        goTo("Live");
        await startFromPicker(
          "backend",
          async () => {
            const r = await waitFor(
              () =>
                [
                  ...document.querySelectorAll<HTMLInputElement>(
                    ".backend-picker input[type=radio]"
                  )
                ].find((x) => x.value === src.id),
              10_000,
              "backend source listed"
            );
            r.click();
          },
          "api.jsonl (smoke)"
        );
        const inv = await currentInvestigation();
        backendId =
          (await captureList(inv)).find(
            (c) => c.source_kind === "file" && c.state.status === "running"
          )?.id ?? "";
        await startFromPicker(
          "android",
          async () => {
            const radios = await waitFor(
              () => {
                const r = [
                  ...document.querySelectorAll<HTMLInputElement>(
                    ".android-devices input[type=radio]"
                  )
                ];
                return r.length === 3 ? r : null;
              },
              10_000,
              "devices"
            );
            radios[1]?.click();
            const app = await waitFor(
              () => {
                const sel = document.querySelectorAll<HTMLSelectElement>(
                  ".android-filter select"
                )[0];
                return sel &&
                  [...sel.options].some((o) => o.value === "com.example.ledger")
                  ? sel
                  : null;
              },
              10_000,
              "apps"
            );
            setSelect(app, "com.example.ledger");
          },
          "Pixel_B (emulator-5556)"
        );
        expect(
          textOf(".live-switch").includes("api.jsonl (smoke) (capturing)"),
          `switcher: ${textOf(".live-switch")}`
        );
        // wait until the backend has logged some of the phone's requests
        const backendIds = async () =>
          new Set(
            (await capturePoll(backendId, 0, 5000)).items
              .map((i) => i.request_id)
              .filter((x): x is string => !!x)
          );
        let handled = new Set<string>();
        const deadline = performance.now() + 15_000;
        while (handled.size < 3 && performance.now() < deadline) {
          handled = await backendIds();
          await new Promise((r) => setTimeout(r, 200));
        }
        expect(
          handled.size >= 3,
          `backend handled ${handled.size} mobile requests`
        );
        buttonNamed("Pause view")?.click();
        const rows = [
          ...document.querySelectorAll<HTMLElement>(".live-list .live-row")
        ];
        const idOf = (r: HTMLElement) =>
          /"request_id":"(req_emulator-5556_\d+)"/.exec(
            r.textContent ?? ""
          )?.[1];
        const even = rows.find((r) => {
          const id = idOf(r);
          return id !== undefined && handled.has(id);
        });
        const odd = rows.find((r) => {
          const id = idOf(r);
          return id !== undefined && Number(id.split("_").at(-1)) % 2 === 1;
        });
        if (!even || !odd)
          throw new Error(`rows: even ${String(!!even)}, odd ${String(!!odd)}`);
        const rid = idOf(even) ?? "";
        even.click();
        (
          await waitFor(
            () => buttonNamed("Find in all sources"),
            5000,
            "find button"
          )
        ).click();
        const panel = await waitFor(
          () => byLabel(`Request ${rid} in all sources`),
          5000,
          "correlation panel"
        );
        const back = await waitFor(
          () =>
            panel.querySelector(`[aria-label="Backend: api.jsonl (smoke)"]`),
          5000,
          "backend group"
        );
        const mob = panel.querySelector(
          `[aria-label^="Mobile: Pixel_B (emulator-5556)"]`
        );
        const backLines = back.querySelectorAll("li");
        expect(
          backLines.length === 1 &&
            (backLines[0]?.textContent ?? "").includes(rid),
          `backend lines: ${back.textContent}`
        );
        expect(mob?.querySelectorAll("li").length === 1, "one mobile line");
        expect(
          !panel.textContent?.includes("That is a guess"),
          "no time guess when the id matches"
        );
        await shot("correlation", checks);

        // a request the backend never logged: near in time only, linked by hand
        const lone = idOf(odd) ?? "";
        buttonNamed("Close")?.click();
        odd.click();
        (
          await waitFor(
            () => buttonNamed("Find in all sources"),
            5000,
            "find button 2"
          )
        ).click();
        const p2 = await waitFor(
          () => byLabel(`Request ${lone} in all sources`),
          5000,
          "panel 2"
        );
        await waitFor(
          () =>
            p2.textContent?.includes("That is a guess, not a match") || null,
          5000,
          "guess text"
        );
        const link = [...p2.querySelectorAll<HTMLButtonElement>("button")].find(
          (b) => b.textContent === "Link by hand"
        );
        if (!link) throw new Error("no Link by hand button");
        link.click();
        await waitFor(
          () => p2.textContent?.includes("Pinned: Linked by hand") || null,
          5000,
          "linked"
        );
        return `${rid}: 1 mobile line, its 1 backend line (not a neighbour's); ${lone}: no backend id, near-in-time lines offered and linked by hand`;
      }
    )
  );
  checks.push(
    await check("http.send_once_confirm_resend_secret_hidden", async () => {
      const url = await smokeBackendUrl();
      if (!url) throw new Error("no smoke backend url");
      await httpSaveEnv(ws, "local", { base_url: url }, [
        { name: "token", value: SMOKE_TOKEN }
      ]);
      goTo("HTTP");
      await waitFor(
        () =>
          (textOf(".toolbar-title") === "HTTP requests" && byLabel("URL")) ||
          null,
        10_000,
        "HTTP view"
      );
      const secret = await waitFor(
        () => byLabel<HTMLInputElement>("Variable 2 secret value"),
        5000,
        "secret row"
      );
      expect(
        secret.placeholder === "stored in Keychain" && secret.value === "",
        "secret shown as stored, never its value"
      );
      const method = byLabel<HTMLSelectElement>("Method");
      if (method) setSelect(method, "POST");
      const urlBox = byLabel<HTMLInputElement>("URL");
      if (urlBox) setInput(urlBox, "{{base_url}}/tx/refresh");
      buttonNamed("Add header")?.click();
      const hn = await waitFor(
        () => byLabel<HTMLInputElement>("Header 1 name"),
        5000,
        "header row"
      );
      setInput(hn, "Authorization");
      const hv = byLabel<HTMLInputElement>("Header 1 value");
      if (hv) setInput(hv, "Bearer {{token}}");
      buttonNamed("Send")?.click();
      const res = await waitFor(() => byLabel("Response"), 10_000, "response");
      await waitFor(
        () => res.textContent?.includes("200 in") || null,
        10_000,
        "200"
      );
      expect(
        !res.textContent?.includes("smoke-issued-token") &&
          res.textContent?.includes("[REDACTED]") === true,
        "response secrets hidden"
      );
      buttonNamed("Send")?.click();
      await waitFor(
        () =>
          document.body.textContent?.includes("This POST was sent before") ||
          null,
        5000,
        "confirm prompt"
      );
      buttonNamed("Send again anyway")?.click();
      const hist = await waitFor(
        () => {
          const h = byLabel("Sent before");
          return h && h.querySelectorAll("li").length === 2 ? h : null;
        },
        10_000,
        "two sends in history"
      );
      const cids = [...hist.querySelectorAll("li .mono")].map(
        (e) => e.textContent ?? ""
      );
      expect(new Set(cids).size === 2, `two ids: ${cids.join(", ")}`);
      const cid = cids[0] ?? "";
      // the panel shows what the captures hold when it opens: wait until the
      // backend tail has read the line for this send (the log is polled, so
      // it can lag the response by a poll interval)
      await waitForAsync(
        async () =>
          (await capturePoll(backendId, 0, 5000)).items.some((i) =>
            i.text.includes(cid)
          ),
        10_000,
        "backend line read by the capture"
      );
      buttonNamed("Find in captures")?.click();
      const panel = await waitFor(
        () => byLabel(`Request ${cid} in all sources`),
        10_000,
        "http correlation"
      );
      await waitFor(
        () =>
          panel
            .querySelector(`[aria-label="Backend: api.jsonl (smoke)"]`)
            ?.querySelectorAll("li").length === 1 || null,
        10_000,
        "backend line of the send"
      );
      expect(
        panel.querySelector(`[aria-label="HTTP sends"]`)?.querySelectorAll("li")
          .length === 1,
        "its HTTP send"
      );
      const backendText = (await capturePoll(backendId, 0, 5000)).items
        .map((i) => i.text)
        .join("\n");
      expect(
        !backendText.includes(SMOKE_TOKEN) &&
          !document.body.textContent?.includes(SMOKE_TOKEN),
        "the token is hidden in the backend log and the UI"
      );
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      await shot("http", checks);
      // stop both captures
      const inv = await currentInvestigation();
      for (const c of await captureList(inv)) {
        if (c.state.status !== "stopped" && c.state.status !== "failed")
          await captureStop(c.id);
      }
      return `POST sent, resend refused until confirmed, then sent again: 2 ids, each with its backend line; token kept in the Keychain and hidden everywhere`;
    })
  );
}

// ---- iOS Simulator and a recorded comparison with Android (stage 10) --------------------

const IPHONE = "EB89737D-0000-4000-8000-000000000004";

async function iosPhaseOne(checks: SmokeCheck[]) {
  checks.push(
    await check("ios.simulators_listed_capture_restart_reboot", async () => {
      goTo("Live");
      const inv = await currentInvestigation();
      for (const c of await captureList(inv)) {
        if (c.state.status !== "stopped" && c.state.status !== "failed")
          await captureStop(c.id);
      }
      await startRecorded(
        "ios",
        async () => {
          const radios = await waitFor(
            () => {
              const r = [
                ...document.querySelectorAll<HTMLInputElement>(
                  ".ios-devices input[type=radio]"
                )
              ];
              return r.length === 3 ? r : null;
            },
            10_000,
            "simulators"
          );
          const text = textOf(".ios-devices");
          expect(
            text.includes("iPad mini (A17 Pro) · iOS 26.4 (C91BAD30)") &&
              text.includes("iPad mini (A17 Pro) · iOS 18.1 (B4E149F7)"),
            `repeated names apart: ${text}`
          );
          const off = radios.find((r) => r.value.startsWith("B4E149F7"));
          expect(
            off?.disabled === true &&
              text.includes("xcrun simctl boot B4E149F7"),
            "shut-down simulator refused with the fix"
          );
          radios.find((r) => r.value === IPHONE)?.click();
          const proc = await waitFor(
            () => {
              const sel =
                byLabel<HTMLSelectElement>("Process") ??
                [
                  ...document.querySelectorAll<HTMLSelectElement>(
                    ".android-filter select"
                  )
                ][0];
              return sel && [...sel.options].some((o) => o.value === "Ledger")
                ? sel
                : null;
            },
            10_000,
            "processes"
          );
          setSelect(proc, "Ledger");
        },
        "iPhone 17 Pro · iOS 26.4 (EB89737D) · Ledger"
      );
      const cap = (await captureList(inv)).find(
        (c) => c.source_kind === "ios" && c.state.status === "running"
      );
      if (!cap) throw new Error("no iOS capture");
      const poll = async () => (await capturePoll(cap.id, 0, 5000)).items;
      await waitForAsync(
        async () =>
          (await poll()).filter((i) => i.kind === "line").length >= 15,
        15_000,
        "15 iOS lines"
      );
      const lines = (await poll()).filter((i) => i.kind === "line");
      expect(
        lines.every(
          (i) =>
            i.log?.pid === 7100 && i.request_id?.startsWith("req_EB89737D_")
        ),
        "only the iPhone's Ledger lines"
      );
      expect(
        lines.every((i) => !i.text.includes("not-a-real-secret")),
        "redacted"
      );
      await smokeFakeSimctl("restart", IPHONE);
      await waitFor(
        () =>
          liveRows().some((r) =>
            r.includes("Ledger restarted: pid 7100 → 7200")
          ) || null,
        10_000,
        "restart marker"
      );
      await smokeFakeSimctl("shutdown", IPHONE);
      await waitFor(
        () =>
          textOf(".live-state").includes(
            "is shutdown. Boot it in Simulator.app"
          ) || null,
        10_000,
        "waiting text"
      );
      await shot("ios-shutdown", checks);
      await smokeFakeSimctl("boot", IPHONE);
      await waitFor(
        () =>
          (textOf(".live-state").includes("Capturing") &&
            textOf(".live-state").includes("generation 2")) ||
          null,
        15_000,
        "generation 2"
      );
      await new Promise((r) => setTimeout(r, 600));
      buttonNamed("Stop capture")?.click();
      await waitFor(
        () => /Recorded [\d,]+ lines/.test(textOf(".live-status")) || null,
        10_000,
        "recorded"
      );
      return "3 simulators (2 named alike, told apart; 1 shut down, refused with the fix); Ledger followed, restart 7100 → 7200, shutdown → waiting, boot → generation 2; recorded";
    })
  );
  checks.push(
    await check("ios.recorded_run_compared_with_android", async () => {
      await startRecorded(
        "android",
        async () => {
          const radios = await waitFor(
            () => {
              const r = [
                ...document.querySelectorAll<HTMLInputElement>(
                  ".android-devices input[type=radio]"
                )
              ];
              return r.length === 3 ? r : null;
            },
            10_000,
            "devices"
          );
          radios[1]?.click();
          const app = await waitFor(
            () => {
              const sel = document.querySelectorAll<HTMLSelectElement>(
                ".android-filter select"
              )[0];
              return sel &&
                [...sel.options].some((o) => o.value === "com.example.ledger")
                ? sel
                : null;
            },
            10_000,
            "apps"
          );
          setSelect(app, "com.example.ledger");
        },
        "Pixel_B (emulator-5556) · com.example.ledger"
      );
      await new Promise((r) => setTimeout(r, 1500));
      buttonNamed("Stop capture")?.click();
      await waitFor(
        () => /Recorded [\d,]+ lines/.test(textOf(".live-status")) || null,
        10_000,
        "android recorded"
      );
      goTo("Runs");
      const section = await waitFor(
        () => byLabel("Recorded live runs"),
        10_000,
        "recorded runs"
      );
      await waitFor(
        () => (section.querySelectorAll("li").length >= 3 ? true : null),
        10_000,
        "three recorded runs"
      );
      const selects = [
        ...section.querySelectorAll<HTMLSelectElement>("select")
      ];
      const pick = (sel: HTMLSelectElement | undefined, label: string) => {
        const o =
          sel && [...sel.options].find((x) => x.textContent?.startsWith(label));
        if (!sel || !o) throw new Error(`no option ${label}`);
        setSelect(sel, o.value);
      };
      pick(selects[0], "Live: Pixel_B (emulator-5556)");
      pick(selects[1], "Live: iPhone 17 Pro");
      const cmp = buttonNamed("Compare these runs");
      if (!cmp || cmp.disabled) {
        throw new Error(
          `compare button ${cmp ? "disabled" : "missing"}; selects ${selects.map((x) => x.value).join(" / ")}; section ${section.textContent?.slice(0, 300)}`
        );
      }
      cmp.click();
      await waitFor(
        () =>
          (document.body.textContent ?? "").includes("Recorded live runs.") ||
          null,
        10_000,
        "recorded compare"
      ).catch(() => {
        throw new Error(
          `no recorded compare; page: ${(document.querySelector("main")?.textContent ?? document.body.textContent ?? "").slice(0, 300)}`
        );
      });
      const list = await waitFor(
        () => document.querySelector("[role=listbox]"),
        15_000,
        "compare rows"
      );
      await waitFor(
        () => (list.querySelectorAll("[role=option]").length > 0 ? true : null),
        15_000,
        "rows"
      );
      const finding = textOf("[aria-label=Result]");
      expect(finding.length > 0, "a result is shown");
      const body = document.body.textContent ?? "";
      expect(
        body.includes("android:emulator-5556") &&
          body.includes(`ios:${IPHONE}`),
        "both mobile sources in one comparison"
      );
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      await shot("compare-ios-android", checks);
      buttonNamed("Back to the sample comparison")?.click();
      await waitFor(
        () =>
          !(document.body.textContent ?? "").includes("Recorded live runs.")
            ? true
            : null,
        10_000,
        "back to sample"
      );
      return `Android and iOS recordings opened in Compare: ${list.querySelectorAll("[role=option]").length} rows; ${finding.slice(0, 120)}`;
    })
  );
}

async function startRecorded(
  kind: string,
  pick: () => Promise<void>,
  expectLabel: string
) {
  buttonNamed("New capture")?.click();
  const select = await waitFor(
    () => document.querySelector<HTMLSelectElement>(".live-page select"),
    10_000,
    "source select"
  );
  setSelect(select, kind);
  await pick();
  const rec = document.querySelector<HTMLInputElement>(
    ".live-page input[name=record]"
  );
  if (rec && !rec.checked) rec.click();
  const start = await waitFor(
    () => {
      const b = buttonNamed("Start capture");
      return b && !b.disabled ? b : null;
    },
    10_000,
    "Start enabled"
  );
  start.click();
  await waitFor(
    () =>
      (textOf(".live-state").includes("Capturing") &&
        textOf(".live-state").includes(expectLabel)) ||
      null,
    15_000,
    `capturing ${expectLabel}`
  ).catch(() => {
    throw new Error(
      `not capturing ${expectLabel}: alert ${JSON.stringify(textOf(".live-page [role=alert]"))}, ${liveDiag()}`
    );
  });
}

async function waitForAsync(
  probe: () => Promise<boolean>,
  timeoutMs: number,
  what: string
): Promise<void> {
  const end = performance.now() + timeoutMs;
  while (performance.now() < end) {
    if (await probe()) return;
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`timed out: ${what}`);
}

// ---- the user's databases (stage 11) -----------------------------------------------------

const DEMO_SQL =
  "SELECT t.id, t.client_ref, t.status, t.amount_minor, t.merchant FROM payment_requests r JOIN transactions t ON t.id = r.transaction_id WHERE r.request_id = :request_id";

/** Stage 12: the ledger demo's two runs (made by its README's headless command), imported as files. */
async function demoPhaseOne(checks: SmokeCheck[]) {
  checks.push(
    await check("demo.import_two_runs_and_compare", async () => {
      goTo("Runs");
      const section = await waitFor(
        () => byLabel("Recorded live runs"),
        10_000,
        "recorded runs"
      );
      for (const mode of ["good", "bad"]) {
        const btn = await waitFor(
          () =>
            [...section.querySelectorAll<HTMLButtonElement>("button")].find(
              (b) => b.textContent === "Import a run file…" && !b.disabled
            ),
          10_000,
          "import button"
        );
        btn.click();
        await waitFor(
          () =>
            section
              .querySelector("[role=status]")
              ?.textContent?.includes(`Imported: ${mode}:`)
              ? true
              : null,
          15_000,
          `imported ${mode}`
        ).catch(() => {
          throw new Error(
            `import ${mode}: ${section.querySelector("[role=status],[role=alert]")?.textContent ?? "no message"}`
          );
        });
      }
      const status = section.querySelector("[role=status]")?.textContent ?? "";
      expect(
        status.includes("16 events from backend.api (6), mobile.app (10)"),
        status
      );
      const selects = [
        ...section.querySelectorAll<HTMLSelectElement>("select")
      ];
      expect(
        selects[0]?.selectedOptions[0]?.textContent?.startsWith(
          "Imported: good"
        ) === true,
        `baseline ${selects[0]?.selectedOptions[0]?.textContent}`
      );
      expect(
        selects[1]?.selectedOptions[0]?.textContent?.startsWith(
          "Imported: bad"
        ) === true,
        `candidate ${selects[1]?.selectedOptions[0]?.textContent}`
      );
      buttonNamed("Compare these runs")?.click();
      await waitFor(
        () =>
          (document.body.textContent ?? "").includes("Recorded live runs.") ||
          null,
        10_000,
        "recorded compare"
      );
      const list = await waitFor(
        () => document.querySelector("[role=listbox]"),
        15_000,
        "compare rows"
      );
      await waitFor(
        () => (list.querySelectorAll("[role=option]").length > 0 ? true : null),
        15_000,
        "rows"
      );
      const finding = await waitFor(
        () =>
          textOf("[aria-label=Result]").includes("cache.merge")
            ? textOf("[aria-label=Result]")
            : null,
        10_000,
        "first difference"
      ).catch(() => {
        throw new Error(
          `result: ${textOf("[aria-label=Result]").slice(0, 300)}`
        );
      });
      expect(finding.includes("after_count: 2 → 3"), finding.slice(0, 300));
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      await shot("compare-imported-demo", checks);
      buttonNamed("Back to the sample comparison")?.click();
      await waitFor(
        () =>
          !(document.body.textContent ?? "").includes("Recorded live runs.")
            ? true
            : null,
        10_000,
        "back to sample"
      );
      return `imported good + bad (16 events each, mobile.app + backend.api); first difference: ${finding.slice(0, 140)}`;
    })
  );
  checks.push(
    await check("demo.request_id_from_import_finds_db_row", async () => {
      const ws = (await workspaceOpen()).workspace.id;
      const p = await smokeDbSqlite(ws, "demo");
      if (!p) throw new Error("no demo SQLite");
      goTo("Notes");
      await waitFor(
        () => (textOf(".toolbar-title") !== "Databases" ? true : null),
        5000,
        "left Databases"
      );
      goTo("Databases");
      const item = await waitFor(
        () =>
          [
            ...document.querySelectorAll<HTMLButtonElement>(".http-list button")
          ].find((b) => b.textContent?.includes(p.name)),
        10_000,
        "demo profile listed"
      );
      item.click();
      buttonNamed("New query")?.click();
      const q = await waitFor(
        () => byLabel("Saved query"),
        5000,
        "query editor"
      );
      const nameBox = labelled<HTMLInputElement>(q, "Query name");
      if (nameBox) setInput(nameBox, "Demo: transaction of a request");
      const sqlBox = q.querySelector<HTMLTextAreaElement>("textarea");
      if (!sqlBox) throw new Error("no SQL box");
      setTextArea(sqlBox, DEMO_SQL);
      const pname = await waitFor(
        () => byLabel<HTMLInputElement>("Parameter 1 name"),
        5000,
        "parameter row"
      );
      setInput(pname, "request_id");
      const fill = await waitFor(
        () => byLabel<HTMLSelectElement>("Fill :request_id from a request id"),
        5000,
        "request id picker"
      );
      // the demo's ids look like req_<12 hex>; the imported runs offer four of them
      const demoIds = [...fill.options]
        .map((o) => o.value)
        .filter((v) => /^req_[0-9a-f]{12}$/.test(v));
      expect(
        demoIds.length >= 4,
        `imported request ids offered: ${demoIds.join(", ")}`
      );
      const hits: string[] = [];
      const seen: string[] = [];
      for (const id of demoIds) {
        setSelect(fill, id);
        const res = await runAndWait(`Run on ${p.name}`);
        if (res.getAttribute("role") === "alert")
          throw new Error(`query failed: ${res.textContent}`);
        seen.push(`${id}: ${(res.textContent ?? "").slice(0, 80)}`);
        if ((res.textContent ?? "").includes("tx_1001")) hits.push(id);
      }
      // only the bad run's POST is in this database (the bad run's backend), and it made one row
      expect(
        hits.length === 1,
        `ids with a row: ${hits.join(", ")}; value box ${byLabel<HTMLInputElement>("Value of :request_id")?.value}; ${seen.join(" | ")}`
      );
      setSelect(fill, hits[0] ?? "");
      const last = await runAndWait(`Run on ${p.name}`);
      const body = last.textContent ?? "";
      expect(
        body.includes("1 row") &&
          body.includes("cr_55") &&
          body.includes("Demo Coffee"),
        body.slice(0, 200)
      );
      const cut = layoutProblems();
      expect(cut.length === 0, cut.join("; "));
      await shot("db-demo-request", checks);
      return `${demoIds.length} imported request ids offered; ${hits[0]} → 1 row tx_1001 (cr_55, Demo Coffee) in the demo backend's database`;
    })
  );
}

const GATE_SQL =
  "SELECT t.id, t.client_ref, t.status, t.amount, t.merchant, t.note, t.created_at, t.receipt, t.card_token FROM payment_requests r JOIN transactions t ON t.id = r.transaction_id WHERE r.request_id = :request_id";

function setTextArea(el: HTMLTextAreaElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(
    HTMLTextAreaElement.prototype,
    "value"
  )?.set;
  setter?.call(el, value);
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

function labelled<T extends HTMLElement>(
  root: ParentNode,
  text: string
): T | null {
  const label = [...root.querySelectorAll("label")].find(
    (l) => l.querySelector("span")?.textContent === text
  );
  return (label?.querySelector("input, select, textarea") as T | null) ?? null;
}

async function runAndWait(buttonPrefix: string): Promise<HTMLElement> {
  const b = await waitFor(
    () =>
      [...document.querySelectorAll<HTMLButtonElement>("button")].find(
        (x) => x.textContent?.startsWith(buttonPrefix) && !x.disabled
      ),
    10_000,
    `button ${buttonPrefix}`
  );
  const before = byLabel("Result");
  b.click();
  // the previous result stays until this run answers: wait for a new one, or an error
  return waitFor(
    () => {
      const r = byLabel("Result");
      if (r && r !== before) return r;
      const alert = document.querySelector<HTMLElement>(
        ".db-page [role=alert]"
      );
      return alert && alert.textContent ? alert : null;
    },
    15_000,
    "result or error"
  );
}

async function dbPhaseOne(checks: SmokeCheck[]) {
  checks.push(
    await check("db.gate_one_record_for_two_ui_rows", async () => {
      const pgc = await smokeDbPostgres();
      if (!pgc) throw new Error("no smoke PostgreSQL");
      goTo("Databases");
      await waitFor(
        () => (textOf(".toolbar-title") === "Databases" ? true : null),
        10_000,
        "Databases view"
      );
      buttonNamed("Add PostgreSQL")?.click();
      const conn = await waitFor(
        () => byLabel("Connection"),
        5000,
        "connection editor"
      );
      const set = (label: string, v: string) => {
        const el = labelled<HTMLInputElement>(conn, label);
        if (!el) throw new Error(`no field ${label}`);
        setInput(el, v);
      };
      set("Name", "Ledger (smoke)");
      set("Host", pgc.host);
      set("Port", String(pgc.port));
      set("Database", pgc.database);
      set("User", pgc.user);
      set("Password", pgc.password);
      buttonNamed("Save connection")?.click();
      await waitFor(
        () =>
          textOf(".db-profile").includes("password in Keychain") ? true : null,
        10_000,
        "saved"
      );
      buttonNamed("Test connection")?.click();
      await waitFor(
        () =>
          textOf(".db-tested").includes("Connected: PostgreSQL 16")
            ? true
            : null,
        15_000,
        "connected"
      );
      expect(
        textOf(".db-tested").includes("as branchdesk_reader") &&
          textOf(".db-tested").includes("transactions"),
        textOf(".db-tested").slice(0, 200)
      );

      const q = byLabel("Saved query");
      if (!q) throw new Error("no query editor");
      const nameBox = labelled<HTMLInputElement>(q, "Query name");
      if (nameBox) setInput(nameBox, "Transaction of a request");
      const sqlBox = q.querySelector<HTMLTextAreaElement>("textarea");
      if (sqlBox) setTextArea(sqlBox, GATE_SQL);
      const pname = byLabel<HTMLInputElement>("Parameter 1 name");
      if (pname) setInput(pname, "request_id");
      const fill = await waitFor(
        () => byLabel<HTMLSelectElement>("Fill :request_id from a request id"),
        5000,
        "request id picker"
      );
      expect(
        [...fill.options].some((o) => o.value === "req_6c2d1a88"),
        "the bad run's request id is offered"
      );
      setSelect(fill, "req_6c2d1a88");
      const res = await runAndWait("Run on Ledger (smoke)");
      if (res.getAttribute("role") === "alert")
        throw new Error(`query failed: ${res.textContent}`);
      const body = res.textContent ?? "";
      expect(
        body.includes("1 row") &&
          body.includes("tx_1001") &&
          body.includes("125000.00"),
        body.slice(0, 300)
      );
      expect(
        res.querySelector("[title='empty text, not NULL']") !== null,
        "note is empty text, not NULL"
      );
      expect(
        body.includes("6,614 characters, first 4,096 kept"),
        "long receipt previewed"
      );
      expect(
        body.includes("[REDACTED]") && !body.includes("card_tok_fake"),
        "secret column hidden"
      );
      // the bad run's list had two "Demo Coffee 125.000 ₫" rows; the database has this one
      (
        res.querySelector<HTMLInputElement>(
          "input[aria-label='Row 1']"
        ) as HTMLInputElement
      ).click();
      (
        res.querySelector<HTMLInputElement>(
          "input[aria-label='Column receipt']"
        ) as HTMLInputElement
      ).click();
      (
        res.querySelector<HTMLInputElement>(
          "input[aria-label='Column card_token']"
        ) as HTMLInputElement
      ).click();
      await new Promise((r) => setTimeout(r, 50));
      const pinBtn = [
        ...res.querySelectorAll<HTMLButtonElement>("button")
      ].find((b) => b.textContent?.startsWith("Pin 1 row"));
      if (!pinBtn) throw new Error("no pin button");
      pinBtn.click();
      await waitFor(
        () =>
          res.textContent?.includes(
            "Pinned: 1 row × 7 columns from Transaction of a request (local)"
          )
            ? true
            : null,
        5000,
        "pinned"
      );
      const note = await waitFor(
        () => res.querySelector<HTMLTextAreaElement>("textarea"),
        5000,
        "note box"
      );
      typeInto(
        note,
        "DB has one tx_1001 for req_6c2d1a88; the bad run listed two Demo Coffee rows (local_7f3a + tx_1001)"
      );
      await shot("db-gate", checks);

      // a write is refused by the database
      if (sqlBox)
        setTextArea(sqlBox, "DELETE FROM transactions WHERE id = :request_id");
      const err = await runAndWait("Run on Ledger (smoke)");
      const msg =
        err.getAttribute("role") === "alert"
          ? (err.textContent ?? "")
          : textOf(".db-page [role=alert]");
      expect(
        msg.includes("read-only transaction") ||
          msg.includes("permission denied"),
        `write: ${msg}`
      );
      if (sqlBox) setTextArea(sqlBox, GATE_SQL);
      buttonNamed("Save query")?.click();
      await waitFor(
        () => (buttonNamed("Saved") ? true : null),
        5000,
        "query saved"
      );
      return "Test connection as branchdesk_reader; req_6c2d1a88 → 1 row tx_1001 (125000.00, note empty not NULL, long receipt previewed, card_token hidden); pinned 1 row × 7 columns with a note; DELETE refused by the database";
    })
  );
  checks.push(
    await check("db.sqlite_fixture_same_answer", async () => {
      const ws = (await workspaceOpen()).workspace.id;
      const p = await smokeDbSqlite(ws);
      if (!p) throw new Error("no smoke SQLite");
      goTo("Notes");
      await waitFor(
        () => (textOf(".toolbar-title") !== "Databases" ? true : null),
        5000,
        "left Databases"
      );
      goTo("Databases");
      const item = await waitFor(
        () =>
          [
            ...document.querySelectorAll<HTMLButtonElement>(".http-list button")
          ].find((b) => b.textContent?.includes(p.name)),
        10_000,
        "sqlite profile listed"
      );
      item.click();
      const qItem = await waitFor(
        () =>
          [
            ...document.querySelectorAll<HTMLButtonElement>(".http-list button")
          ].find((b) => b.textContent === "Transaction of a request"),
        5000,
        "saved query listed"
      );
      qItem.click();
      const v = await waitFor(
        () => byLabel<HTMLInputElement>("Value of :request_id"),
        5000,
        "value box"
      );
      setInput(v, "req_6c2d1a88");
      const res = await runAndWait(`Run on ${p.name}`);
      if (res.getAttribute("role") === "alert")
        throw new Error(`query failed: ${res.textContent}`);
      const body = res.textContent ?? "";
      expect(
        body.includes("1 row") && body.includes("tx_1001"),
        body.slice(0, 200)
      );
      expect(
        body.includes("(read only)") ||
          textOf(".db-profile").includes("(read only)"),
        "opened read only"
      );
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      return `${p.name} opened read only: same query → 1 row tx_1001`;
    })
  );
}

// ---- stage 13: playbook from pins, retests, Markdown export -------------------------

const MARKED_NOTE = `Pasted by mistake: Authorization: Bearer eyJSMOKE.marked.jwt and the token ${"smoke-not-a-real-token"}\nWhy does it only happen after foreground?`;

function optionByText(sel: HTMLSelectElement, text: string): string {
  const o = [...sel.options].find((x) => x.textContent?.trim() === text);
  if (!o)
    throw new Error(
      `no option ${text} in ${[...sel.options].map((x) => x.textContent).join(" | ")}`
    );
  return o.value;
}

async function retestOnce(
  runLabel: string,
  withQueries: boolean
): Promise<string> {
  const side = await waitFor(
    () => byLabel("Retest a run"),
    5000,
    "retest panel"
  );
  const sel = side.querySelector<HTMLSelectElement>("select");
  if (!sel) throw new Error("no run picker");
  setSelect(sel, optionByText(sel, runLabel));
  const box = side.querySelector<HTMLInputElement>("input[type=checkbox]");
  if (box && box.checked !== withQueries) box.click();
  const before = byLabel("Retest result");
  const beforeText = before?.textContent ?? "";
  (
    await waitFor(
      () =>
        buttonNamed("Retest this run")?.disabled === false
          ? buttonNamed("Retest this run")
          : null,
      5000,
      "retest button"
    )
  ).click();
  const res = await waitFor(
    () => {
      const r = byLabel("Retest result");
      const alert = document.querySelector<HTMLElement>(
        ".handoff-page [role=alert]"
      );
      if (alert?.textContent) throw new Error(`retest: ${alert.textContent}`);
      return r &&
        (r !== before || r.textContent !== beforeText) &&
        buttonNamed("Retest this run")
        ? r
        : null;
    },
    20_000,
    `retest of ${runLabel}`
  );
  return res.textContent ?? "";
}

async function handoffPhaseOne(checks: SmokeCheck[]) {
  const inv = await currentInvestigation();
  checks.push(
    await check("handoff.playbook_from_pins_and_three_verdicts", async () => {
      goTo("Retest");
      await waitFor(
        () => (textOf(".toolbar-title") === "Retest" ? true : null),
        10_000,
        "Retest view"
      );
      buttonNamed("New playbook from pins")?.click();
      const from = await waitFor(
        () =>
          textOf(".handoff-page").match(/Draft from ([^.]+)\./)?.[1] ?? null,
        10_000,
        "draft"
      );
      expect(
        from.includes("compare pin") && from.includes("database pin"),
        `draft from ${from}`
      );
      buttonNamed("Save playbook")?.click();
      await waitFor(
        () =>
          textOf(".handoff-page [role=status]").includes("(revision 1)")
            ? true
            : null,
        10_000,
        "saved"
      );
      const bad = await retestOnce("Bad", false);
      expect(
        bad.startsWith("✕ Fail") || bad.includes("Fail"),
        `bad: ${bad.slice(0, 200)}`
      );
      expect(bad.includes("expected 2, got 3"), `bad: ${bad.slice(0, 300)}`);
      const goodNoDb = await retestOnce("Good", false);
      expect(
        goodNoDb.includes("Inconclusive") && goodNoDb.includes("not run"),
        `good without queries: ${goodNoDb.slice(0, 300)}`
      );
      const good = await retestOnce("Good", true);
      const goodHead = good.slice(0, 40);
      expect(
        goodHead.includes("Pass"),
        `good with queries: ${good.slice(0, 400)}`
      );
      const missing = await retestOnce("Bad · missing snapshot", false);
      expect(
        missing.slice(0, 40).includes("Inconclusive") &&
          missing.includes("not in this run"),
        `missing: ${missing.slice(0, 300)}`
      );
      const problems = layoutProblems();
      const widths = [
        ".handoff-page",
        ".handoff-layout",
        ".handoff-layout > nav",
        ".handoff-layout > section",
        ".handoff-layout > aside",
        ".handoff-table"
      ]
        .map(
          (sel) =>
            `${sel} ${Math.round(document.querySelector(sel)?.getBoundingClientRect().width ?? -1)}/${document.querySelector(sel)?.scrollWidth ?? -1}`
        )
        .join(", ");
      expect(
        problems.length === 0,
        `${problems.slice(0, 3).join("; ")} [${window.innerWidth}px: ${widths}]`
      );
      await shot("retest", checks);
      return `draft from ${from}; Bad → fail (expected 2, got 3); Good without queries → inconclusive; Good with the saved query on PostgreSQL → pass; Bad · missing snapshot → inconclusive`;
    })
  );
  checks.push(
    await check(
      "handoff.export_preview_cancel_save_and_note_edit",
      async () => {
        const note = await noteCreate(inv, null, MARKED_NOTE);
        goTo("Notes");
        await waitFor(
          () => (textOf(".toolbar-title") !== "Retest" ? true : null),
          5000,
          "left Retest"
        );
        goTo("Export");
        await waitFor(
          () => (textOf(".toolbar-title") === "Export" ? true : null),
          10_000,
          "Export view"
        );
        const pre = await waitFor(
          () =>
            document.querySelector<HTMLElement>("[data-testid=export-preview]"),
          10_000,
          "preview"
        );
        const loose = await waitFor(
          () =>
            [
              ...document.querySelectorAll<HTMLLabelElement>(
                ".export-options label"
              )
            ].find((l) =>
              l.textContent?.includes("Notes not attached to a pin")
            ),
          10_000,
          "loose notes option"
        );
        loose.querySelector("input")?.click();
        const save = () => buttonNamed("Save as Markdown…");
        await waitFor(
          () =>
            save()?.disabled === false &&
            (pre.textContent ?? "").includes("Pasted by mistake")
              ? true
              : null,
          10_000,
          "preview with the note"
        );
        const text = pre.textContent ?? "";
        for (const want of [
          "## Steps to reproduce",
          "## Build and commit",
          "## Expected and actual",
          "## Retest",
          "## Evidence",
          "## Open questions",
          "Why does it only happen after foreground?"
        ]) {
          expect(text.includes(want), `preview lacks ${want}`);
        }
        for (const secret of [
          "eyJSMOKE.marked.jwt",
          "smoke-not-a-real-token",
          "card_tok_fake"
        ]) {
          expect(!text.includes(secret), `preview shows ${secret}`);
        }
        // the save panel closed once (BRANCHDESK_SMOKE_EXPORT_DIR/cancel-once), then a save
        save()?.click();
        await waitFor(
          () =>
            textOf(".handoff-page [role=status]").includes("Not saved")
              ? true
              : null,
          10_000,
          "cancel reported"
        );
        save()?.click();
        const saved = await waitFor(
          () =>
            textOf(".handoff-page [role=status]").match(
              /^Saved (\S+\.md) to /
            )?.[1] ?? null,
          10_000,
          "saved"
        ).catch(() => {
          throw new Error(
            `save: ${textOf(".handoff-page [role=alert], .handoff-page [role=status]")}`
          );
        });
        await shot("export", checks);
        const history = await waitFor(
          () =>
            [
              ...document.querySelectorAll<HTMLButtonElement>(
                ".export-history button"
              )
            ].find((b) => b.textContent?.startsWith(saved)),
          5000,
          "export listed"
        );
        // editing the note afterwards does not change the saved export
        const edited = await noteSave(
          note.id,
          "Edited after the export (smoke)",
          note.revision
        );
        expect(edited.revision === note.revision + 1, "note edited");
        history.click();
        await waitFor(
          () =>
            textOf(".export-preview").includes("exactly as it was written")
              ? true
              : null,
          5000,
          "old export opened"
        );
        const kept = pre.textContent ?? "";
        expect(
          kept === text,
          "the saved text equals the preview and is unchanged by the note edit"
        );
        const ids = [...document.querySelectorAll(".export-history button")]
          .length;
        const rec = await exportGet(
          (await exportCatalog(inv)).exports[0]?.id ?? ""
        );
        expect(
          rec.markdown === text &&
            !rec.markdown.includes("Edited after the export"),
          "stored export unchanged"
        );
        return `preview with steps, build, expected/actual, retest, evidence, questions; marked JWT, Keychain token and card token absent; cancelled panel wrote nothing; saved ${saved} (${ids} export) = preview; note edited afterwards, export unchanged`;
      }
    )
  );
}

// ---- stage 14: menu bar, shortcuts, accessibility, panes, text size ------------------

let axSeq = 0;
/** Asks scripts/native-smoke.mjs to do something through System Events (outside the app). */
async function ax(
  kind: string,
  arg = ""
): Promise<{ ok: boolean; detail: string; data?: unknown }> {
  const name = `${kind}-${++axSeq}`;
  await smokeLog(`AX_REQUEST ${name} ${arg}`);
  const start = performance.now();
  for (;;) {
    const r = await smokeAxResult(name);
    if (r) return r;
    if (performance.now() - start > 60_000)
      throw new Error(`no answer to ${kind} ${arg}`);
    await new Promise((res) => setTimeout(res, 100));
  }
}

async function pressMenu(path: string) {
  const r = await ax("click", path);
  if (!r.ok) throw new Error(`menu ${path}: ${r.detail}`);
}

function pressEscape(el: Element | null) {
  el?.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true })
  );
}

async function shellPhaseOne(checks: SmokeCheck[]) {
  checks.push(
    await check("guide.opens_from_help_menu_with_progress", async () => {
      await pressMenu("Help/Branch Desk Guide");
      await waitFor(
        () => textOf("main h1.toolbar-title") === "Guide",
        10_000,
        "Guide page"
      );
      const steps = [...document.querySelectorAll<HTMLElement>("li.guide-step")];
      expect(steps.length === 5, `${steps.length} steps`);
      // the sample was opened and a row pinned earlier in this launch
      const done = steps.filter((x) => x.classList.contains("is-done")).map((x) => x.querySelector("h3")?.textContent ?? "");
      expect(
        done.some((t) => t.startsWith("Open the sample")) && done.some((t) => t.startsWith("Pin the first difference")),
        `done: ${done.join(" | ")}`
      );
      const topics = document.querySelectorAll("details.guide-topic").length;
      const progress = textOf(".guide-start-head .muted");
      await pressMenu("View/Compare");
      await waitFor(() => document.querySelector("[role=listbox][aria-label^='Aligned events']"), 10_000, "back on Compare");
      await reopenInspector();
      return `Help › Branch Desk Guide: ${progress}, ${topics} topics; back to Compare`;
    })
  );
  checks.push(
    await check("diagnostics.export_from_help_menu", async () => {
      await pressMenu("Help/Export Diagnostics…");
      const dlg = await waitFor(
        () =>
          document.querySelector<HTMLElement>(
            "[role=dialog][aria-labelledby=diag-title]"
          ),
        10_000,
        "diagnostics dialog"
      );
      const pre = await waitFor(
        () =>
          dlg.querySelector("pre")?.textContent?.includes("## Captures")
            ? dlg.querySelector("pre")
            : null,
        15_000,
        "diagnostics text"
      );
      const text = pre?.textContent ?? "";
      expect(text.includes("quick integrity check ok"), text.slice(0, 400));
      expect(!/\/Users\//.test(text), "a /Users/ path in the diagnostics");
      const ws = await workspaceOpen();
      const titles = ws.investigations
        .map((i) => i.title)
        .filter((t) => t.length > 3);
      const leaked = titles.filter((t) => text.includes(t));
      expect(
        leaked.length === 0,
        `investigation titles in the diagnostics: ${leaked.join(", ")}`
      );
      buttonNamed("Save…")?.click();
      const status = await waitFor(
        () =>
          dlg.querySelector("[role=status]")?.textContent?.startsWith("Saved")
            ? dlg.querySelector("[role=status]")?.textContent
            : null,
        15_000,
        "saved"
      );
      buttonNamed("Close")?.click();
      await waitFor(
        () =>
          document.querySelector("[aria-labelledby=diag-title]") ? null : true,
        5000,
        "dialog closed"
      );
      return `Help › Export Diagnostics…: ${text.split("\n").length} lines, integrity ok, no /Users/ path, none of ${titles.length} titles; ${status}`;
    })
  );
  checks.push(
    await check("shell.menu_bar_has_items_and_shortcuts", async () => {
      const r = await ax("menu");
      if (!r.ok) throw new Error(r.detail);
      const rows = r.data as string[][];
      const bar = rows.filter((x) => x[0] === "BAR").map((x) => x[1]);
      const item = (menu: string, name: string) =>
        rows.find((x) => x[0] === menu && x[1] === name);
      // AXMenuItemCmdModifiers: 0 = ⌘ only, 1 = ⇧⌘
      const want: [string, string, string, string][] = [
        ["File", "New Investigation", "N", "0"],
        ["File", "Open Repository…", "O", "0"],
        ["File", "Import a Run File…", "O", "1"],
        ["File", "Export as Markdown…", "E", "1"],
        ["Edit", "Find…", "F", "0"],
        ["Edit", "Copy", "C", "0"],
        ["View", "Action Palette…", "K", "0"],
        ["View", "Notes", "3", "0"],
        ["View", "Jump to First Difference", "J", "0"],
        ["Help", "Keyboard Shortcuts", "/", "0"],
        ["View", "Review", "R", "1"],
        ["Help", "Branch Desk Guide", "/", "1"]
      ];
      const bad = want.filter(([m, n, c, mod]) => {
        const x = item(m, n);
        return !x || x[2] !== c || x[3] !== mod;
      });
      expect(
        ["File", "Edit", "View", "Window", "Help"].every((b) =>
          bar.includes(b)
        ),
        `menu bar: ${bar.join(", ")}`
      );
      expect(
        bad.length === 0,
        `missing or wrong: ${bad.map((b) => b.join("/")).join("; ")} — got ${rows
          .filter((x) => x[0] !== "BAR")
          .map((x) => x.join("/"))
          .join("; ")
          .slice(0, 600)}`
      );
      return `menu bar ${bar.join(" · ")}; ${want.length} items with the expected shortcut (read from AXMenuItemCmdChar/Modifiers)`;
    })
  );
  checks.push(
    await check("shell.menu_items_run_actions", async () => {
      await pressMenu("View/Compare");
      await waitFor(
        () =>
          document.querySelector(
            "[role=listbox][aria-label^='Aligned events']"
          ),
        10_000,
        "Compare from the menu"
      );
      await pressMenu("View/Action Palette…");
      const box = await waitFor(
        () =>
          document.querySelector<HTMLInputElement>(
            "[role=dialog][aria-label=Actions] input"
          ),
        10_000,
        "palette from the menu"
      );
      expect(document.activeElement === box, "palette input focused");
      pressEscape(box);
      await waitFor(
        () =>
          document.querySelector("[role=dialog][aria-label=Actions]")
            ? null
            : true,
        5000,
        "palette closed"
      );
      await pressMenu("View/Notes");
      await waitFor(
        () => (textOf(".toolbar-title") === "Notes" ? true : null),
        10_000,
        "Notes from the menu"
      );
      await pressMenu("Edit/Find…");
      await waitFor(
        () => (document.activeElement?.hasAttribute("data-find") ? true : null),
        5000,
        "Find focused the notes search"
      );
      await pressMenu("View/Compare");
      await waitFor(
        () =>
          document.querySelector(
            "[role=listbox][aria-label^='Aligned events']"
          ),
        10_000,
        "back to Compare"
      );
      await pressMenu("Edit/Find…");
      const find = await waitFor(
        () =>
          document.activeElement?.getAttribute("aria-label") ===
          "Find in timeline"
            ? document.activeElement
            : null,
        5000,
        "Find in timeline focused"
      );
      pressEscape(find);
      const w0 = window.innerWidth;
      await pressMenu("View/Zoom In");
      await waitFor(
        () => (window.innerWidth < w0 - 50 ? true : null),
        5000,
        "zoomed in"
      );
      const zoomed = window.innerWidth;
      await pressMenu("View/Actual Size");
      await waitFor(
        () => (Math.abs(window.innerWidth - w0) < 2 ? true : null),
        5000,
        "actual size"
      );
      return `View/Compare, View/Action Palette… (focus in the box, Esc closes), View/Notes, Edit/Find… (Notes search, then Find in timeline), Zoom In (${w0}→${zoomed} css px), Actual Size`;
    })
  );
  checks.push(
    await check("shell.real_keystroke_cmd_k", async () => {
      const r = await ax("key", "k");
      if (!r.ok) return `NOT RUN: ${r.detail} (no key was sent to another app)`;
      const box = await waitFor(
        () =>
          document.querySelector<HTMLInputElement>(
            "[role=dialog][aria-label=Actions] input"
          ),
        5000,
        "palette from ⌘K"
      ).catch((e: Error) => {
        const a = document.activeElement;
        throw new Error(
          `${e.message}; window focused ${document.hasFocus()}, visibility ${document.visibilityState}, focus on ${a?.tagName ?? "-"}${a?.getAttribute("aria-label") ? ` "${a.getAttribute("aria-label")}"` : ""}`
        );
      });
      pressEscape(box);
      await waitFor(
        () =>
          document.querySelector("[role=dialog][aria-label=Actions]")
            ? null
            : true,
        5000,
        "palette closed"
      );
      return "System Events typed ⌘K into Branch Desk (frontmost): the palette opened once; Esc closed it";
    })
  );
  checks.push(
    await check("a11y.ax_tree_compare_for_voiceover", async () => {
      goTo("Compare");
      const jump = await waitFor(
        () => buttonNamed("Jump to first difference"),
        10_000,
        "jump button"
      );
      jump.click();
      await waitFor(
        () => document.querySelector("aside.inspector"),
        5000,
        "inspector"
      );
      await settle();
      const r = await ax("tree");
      if (!r.ok) throw new Error(r.detail);
      const rows = (r.data as string[][]).map(
        ([role = "", name = "", desc = ""]) => ({
          role,
          name: name === "missing value" ? "" : name,
          desc: desc === "missing value" ? "" : desc
        })
      );
      const text = (x: { name: string; desc: string }) =>
        `${x.name} ${x.desc}`.trim();
      const buttons = rows.filter((x) => x.role === "AXButton");
      const unnamed = buttons.filter((x) => !text(x));
      const has = (role: string, re: RegExp) =>
        rows.some((x) => x.role === role && re.test(text(x)));
      const want: [string, RegExp][] = [
        ["AXSplitter", /Resize sidebar/],
        ["AXSplitter", /Resize row details/],
        ["AXTextField", /Find in timeline/],
        ["AXButton", /Jump to first difference/],
        ["AXButton", /Swap baseline and candidate/],
        ["AXButton", /Close/]
      ];
      const missing = want
        .filter(([role, re]) => !has(role, re))
        .map(([role, re]) => `${role} ${re.source}`);
      const list = rows.find((x) => /Aligned events/.test(text(x)));
      expect(unnamed.length === 0, `${unnamed.length} buttons without a name`);
      expect(
        missing.length === 0,
        `not exposed: ${missing.join(", ")}; roles: ${[...new Set(rows.map((x) => x.role))].join(",")}`
      );
      expect(!!list, "timeline list not exposed");
      return `${rows.length} AX elements; ${buttons.length} buttons, all named; splitters, find field, timeline (${list?.role} "${text(list ?? { name: "", desc: "" }).slice(0, 40)}") exposed`;
    })
  );
  checks.push(
    await check("shell.panes_resize_and_layout_holds", async () => {
      // WebView storage is shared with the real app (same bundle id): keep the
      // person's layout and put it back in launch 3
      if (localStorage.getItem(SAVED_LAYOUT) === null)
        localStorage.setItem(
          SAVED_LAYOUT,
          localStorage.getItem("branchdesk.layout") ?? ""
        );
      const edge = await waitFor(
        () =>
          document.querySelector<HTMLElement>(
            "[role=separator][aria-label='Resize sidebar']"
          ),
        5000,
        "sidebar edge"
      );
      edge.focus();
      edge.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true })
      ); // start from 232
      await settle();
      for (let i = 0; i < 3; i++)
        edge.dispatchEvent(
          new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })
        );
      await settle();
      expect(
        edge.getAttribute("aria-valuenow") === "280",
        `sidebar ${edge.getAttribute("aria-valuenow")}`
      );
      const side =
        document.querySelector("aside.sidebar")?.getBoundingClientRect()
          .width ?? 0;
      expect(Math.abs(side - 280) < 2, `sidebar is ${side}px wide`);
      if (!document.querySelector("aside.inspector"))
        buttonNamed("Jump to first difference")?.click();
      const iedge = await waitFor(
        () =>
          document.querySelector<HTMLElement>(
            "[role=separator][aria-label='Resize row details']"
          ),
        5000,
        `inspector edge (inspector ${document.querySelector("aside.inspector") ? "open" : "closed"})`
      );
      iedge.focus();
      iedge.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true })
      ); // start from 400
      await settle();
      const h0 =
        document.querySelector("aside.inspector")?.getBoundingClientRect()
          .height ?? 0;
      // the row details sit under the timeline: ↑ makes them taller
      for (let i = 0; i < 2; i++)
        iedge.dispatchEvent(
          new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true })
        );
      await settle();
      const insp =
        document.querySelector("aside.inspector")?.getBoundingClientRect()
          .height ?? 0;
      // ↓↓ moves 2 steps, or stops at the minimum when the window leaves less room than that
      const atMin =
        iedge.getAttribute("aria-valuenow") === iedge.getAttribute("aria-valuemin");
      expect(
        insp < h0 - 20 || (atMin && insp < h0 - 4),
        `row details ${Math.round(h0)} → ${Math.round(insp)} px high after ↓↓ (min ${iedge.getAttribute("aria-valuemin")}, now ${iedge.getAttribute("aria-valuenow")})`
      );
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      return `sidebar 232→280 px, row details ${iedge.getAttribute("aria-valuenow")} px high (measured ${Math.round(h0)}→${Math.round(insp)}); no clipped control`;
    })
  );
  const sample = await currentInvestigation();
  checks.push(
    await check("a11y.vietnamese_long_title_zoom150", async () => {
      const title =
        "Giao dịch bị lặp sau khi mở lại ứng dụng từ nền — điều tra với tiêu đề rất dài để thử xuống dòng";
      // like a person: File → New Investigation, type the name, Return; then a note
      await pressMenu("File/New Investigation");
      const nameBox = await waitFor(
        () => document.querySelector<HTMLInputElement>("form.rename input"),
        10_000,
        "rename box"
      );
      setInput(nameBox, title);
      nameBox.form?.requestSubmit();
      await waitFor(
        () =>
          [
            ...document.querySelectorAll<HTMLButtonElement>(".sidebar button")
          ].find((b) => b.textContent?.includes("Giao dịch bị lặp")),
        10_000,
        "renamed"
      );
      goTo("Notes");
      (
        await waitFor(() => buttonNamed("New note"), 10_000, "New note")
      ).click();
      const box = await waitFor(
        () =>
          document.querySelector<HTMLTextAreaElement>(
            ".notes-content textarea"
          ),
        10_000,
        "note box"
      );
      typeInto(
        box,
        "Ghi chú tiếng Việt: số dư hiển thị hai lần “Cà phê Demo 125.000 ₫” sau khi ứng dụng trở lại từ nền. Câu hỏi: có xảy ra trên iOS không?"
      );
      await waitFor(
        () =>
          document.body.textContent?.includes("Cà phê Demo 125.000 ₫")
            ? true
            : null,
        10_000,
        "note text"
      );
      const out: string[] = [];
      for (const zoom of [1, 1.5]) {
        await smokeLayout(1280, 800, zoom);
        await settle();
        const problems = layoutProblems();
        const nav = [
          ...document.querySelectorAll<HTMLElement>(".sidebar button")
        ].find((b) => b.textContent?.includes("Giao dịch bị lặp"));
        // the title wraps rather than being cut
        const cut = nav && nav.scrollWidth > nav.clientWidth + 1;
        const where = `${textOf(".toolbar-title")} / ${document.querySelector(".sidebar [aria-current=true], .sidebar .active")?.textContent?.slice(0, 40) ?? "?"}`;
        expect(
          textOf(".toolbar-title") === "Notes" &&
            document.body.textContent?.includes("Cà phê Demo 125.000 ₫"),
          `zoom ${zoom}: not on the Vietnamese notes any more (${where})`
        );
        expect(
          problems.length === 0 && !cut,
          `zoom ${zoom}: ${problems.join("; ")}${cut ? " title cut" : ""}`
        );
        out.push(
          `zoom ${zoom * 100}% ok (${window.innerWidth}×${window.innerHeight} css px)`
        );
        await shot(`notes-vi-zoom${zoom * 100}`, checks);
      }
      await smokeLayout(1280, 800, 1);
      const back = await waitFor(
        () =>
          [
            ...document.querySelectorAll<HTMLButtonElement>(".sidebar button")
          ].find((b) =>
            b.textContent?.trim().startsWith("Duplicate transaction")
          ),
        10_000,
        "sample listed"
      );
      back.click();
      await waitForAsync(
        async () => (await currentInvestigation()) === sample,
        10_000,
        "sample open again"
      );
      return `long Vietnamese title and note: no clipping, title wraps; ${out.join(", ")}`;
    })
  );
  checks.push(
    await check("a11y.compare_zoom150", async () => {
      goTo("Compare");
      await waitFor(
        () => document.querySelector(".git-strip .strip-diff"),
        10_000,
        "Compare with its Git strip"
      );
      await smokeLayout(1280, 800, 1.5);
      await settle();
      const problems = layoutProblems();
      expect(problems.length === 0, problems.join("; "));
      await shot("compare-zoom150", checks);
      await smokeLayout(1280, 800, 1);
      return `${window.innerWidth}×${window.innerHeight} css px: verdict whole, Git strip clear of its link, no clipped control`;
    })
  );
  // Compare, Live and Notes at two window sizes, for the stage 14 review
  for (const [w, h] of [
    [1280, 800],
    [1024, 700]
  ] as const) {
    await smokeLayout(w, h, 1);
    for (const view of ["Compare", "Live", "Notes"]) {
      checks.push(
        await check(`layout.${view.toLowerCase()}-${w}x${h}`, async () => {
          goTo(view);
          const title = view === "Live" ? "Live capture" : view;
          await waitFor(
            () =>
              textOf(".toolbar-title") === title ||
              (view === "Compare" && document.querySelector(".compare-toolbar"))
                ? true
                : null,
            10_000,
            view
          );
          await settle();
          const problems = layoutProblems();
          expect(problems.length === 0, problems.join("; "));
          return `${window.innerWidth}×${window.innerHeight}`;
        })
      );
      await shot(`${view.toLowerCase()}-${w}x${h}`, checks);
    }
  }
  await smokeLayout(1280, 800, 1);
}

// ---- stage 15: load scenario (scripts/load.mjs, phase 10) and kill loop (phase 11) ----

/** Latency histogram in 1 ms buckets up to 10 s (exact percentiles over any run length). */
class Hist {
  counts = new Uint32Array(10_001);
  n = 0;
  max = 0;
  add(v: number) {
    const b = Math.max(0, Math.min(10_000, Math.round(v)));
    this.counts[b] = (this.counts[b] ?? 0) + 1;
    this.n++;
    if (v > this.max) this.max = v;
  }
  pct(p: number): number {
    if (this.n === 0) return NaN;
    const want = Math.ceil((p / 100) * this.n);
    let seen = 0;
    for (let i = 0; i < this.counts.length; i++) {
      seen += this.counts[i] ?? 0;
      if (seen >= want) return i;
    }
    return 10_000;
  }
  summary() {
    return {
      n: this.n,
      p50: this.pct(50),
      p95: this.pct(95),
      p99: this.pct(99),
      max: Math.round(this.max)
    };
  }
}

function nextFrame(): Promise<void> {
  return new Promise((r) =>
    requestAnimationFrame(() => requestAnimationFrame(() => r()))
  );
}

/** One interaction: dispatch, then wait for the frame after React's commit. */
async function timed(act: () => void): Promise<number> {
  const t0 = performance.now();
  act();
  await nextFrame();
  return performance.now() - t0;
}

async function loadScenario(checks: SmokeCheck[]) {
  const secs = Number((await smokeParam("SECS")) ?? "600");
  const record = ((await smokeParam("RECORD")) ?? "1") === "1";
  const inputLat = new Hist();
  const selectLat = new Hist();
  const ingest = new Hist();
  let windows = 0;
  checks.push(
    await check("load.setup", async () => {
      // the welcome page may not be wired yet right after launch: click until Compare shows
      const t0 = performance.now();
      while (!document.querySelector("[role=listbox] [role=option]")) {
        if (performance.now() - t0 > 30_000)
          throw new Error("the sample did not open");
        buttonNamed("Open sample")?.click();
        await sleep(1000);
      }
      goTo("Live");
      const select = await waitFor(() =>
        document.querySelector<HTMLSelectElement>(".live-page select")
      );
      setSelect(select, "steady");
      const rec = document.querySelector<HTMLInputElement>(
        ".live-page input[name=record]"
      );
      if (rec && rec.checked !== record) rec.click();
      return `Live, synthetic 500 lines/s, record to disk ${record ? "on" : "off"}, ${secs} s`;
    })
  );
  checks.push(
    await check("load.steady_500_per_s", async () => {
      liveMetrics.reset();
      (await waitFor(() => buttonNamed("Start capture"))).click();
      await waitFor(() => textOf(".live-state").includes("Capturing"));
      const t0 = performance.now();
      let lastLog = t0;
      let winIngest = new Hist();
      let winInput = new Hist();
      let winSelect = new Hist();
      // time the page was hidden (window covered or minimized: macOS stops drawing it)
      let hiddenMs = 0;
      let hiddenSince =
        document.visibilityState === "hidden" ? performance.now() : 0;
      const onVis = () => {
        if (document.visibilityState === "hidden")
          hiddenSince = performance.now();
        else if (hiddenSince) {
          hiddenMs += performance.now() - hiddenSince;
          hiddenSince = 0;
        }
      };
      document.addEventListener("visibilitychange", onVis);
      while (performance.now() - t0 < secs * 1000) {
        await sleep(1000);
        // ingest → frame latencies gathered by the Live view since the last second
        for (const v of liveMetrics.latencies) {
          ingest.add(v);
          winIngest.add(v);
        }
        liveMetrics.latencies = [];
        // a key in the request-id field: keydown + input, to the next frame
        const find = document.querySelector<HTMLInputElement>(
          ".live-page input[type=search], .live-page input[aria-label*='request']"
        );
        if (find) {
          const ch = String.fromCharCode(97 + (windows % 26));
          const dt = await timed(() => {
            find.dispatchEvent(
              new KeyboardEvent("keydown", { key: ch, bubbles: true })
            );
            setInput(find, find.value.length > 8 ? ch : find.value + ch);
          });
          inputLat.add(dt);
          winInput.add(dt);
        }
        // select a visible line (it shows its details), then follow live again
        const rows = [
          ...document.querySelectorAll<HTMLElement>(
            ".live-page [role=option], .live-page .live-row"
          )
        ];
        const row = rows[Math.floor(rows.length / 2)];
        if (row) {
          const dt = await timed(() => row.click());
          selectLat.add(dt);
          winSelect.add(dt);
          buttonNamed("Follow live")?.click();
        }
        if (performance.now() - lastLog >= 10_000) {
          lastLog = performance.now();
          windows++;
          const c = counters();
          await smokeLog(
            `LOAD_WINDOW ${JSON.stringify({
              t: Math.round((lastLog - t0) / 1000),
              ingest: winIngest.summary(),
              input: winInput.summary(),
              select: winSelect.summary(),
              visible: document.visibilityState,
              focused: document.hasFocus(),
              hidden_ms: hiddenMs,
              counters: c.replace(/\s+/g, " ").slice(0, 160)
            })}`
          );
          winIngest = new Hist();
          winInput = new Hist();
          winSelect = new Hist();
          hiddenMs = 0;
        }
      }
      document.removeEventListener("visibilitychange", onVis);
      const c = counters();
      (await waitFor(() => buttonNamed("Stop capture"))).click();
      await waitFor(() => textOf(".live-state").startsWith("Stopped"), 20_000);
      const received = Number(
        /Received ([\d,]+)/.exec(c)?.[1]?.replace(/,/g, "") ?? 0
      );
      const dropped = Number(
        /Dropped ([\d,]+)/.exec(c)?.[1]?.replace(/,/g, "") ?? -1
      );
      const result = {
        secs,
        received,
        dropped,
        ingest: ingest.summary(),
        input: inputLat.summary(),
        select: selectLat.summary()
      };
      await smokeLog(`LOAD_RESULT ${JSON.stringify(result)}`);
      expect(
        received >= secs * 500 * 0.95,
        `received ${received} in ${secs} s`
      );
      expect(dropped === 0, `dropped ${dropped}`);
      expect(
        ingest.pct(95) <= 250,
        `ingest→frame p95 ${ingest.pct(95)} ms (budget 250)`
      );
      expect(
        inputLat.pct(95) <= 100 && selectLat.pct(95) <= 100,
        `key p95 ${inputLat.pct(95)} ms, select p95 ${selectLat.pct(95)} ms (budget 100)`
      );
      return JSON.stringify(result);
    })
  );
  checks.push(
    await check("load.burst_20000_per_s", async () => {
      const inv = await currentInvestigation();
      const info = await captureStart(
        inv,
        { kind: "synthetic", profile: "steady", rate_per_sec: 20_000 },
        false
      );
      const t0 = performance.now();
      let after = 0;
      let got = 0;
      let gaps = 0;
      const pollLat = new Hist();
      while (performance.now() - t0 < 10_000) {
        const t = performance.now();
        const p = await capturePoll(info.id, after, 5000);
        pollLat.add(performance.now() - t);
        for (const it of p.items) {
          if (it.kind === "gap") gaps++;
          else got++;
          after = it.seq;
        }
        await sleep(50);
      }
      const stopped = await captureStop(info.id);
      const c = stopped.capture.counters;
      const r = {
        delivered_to_ui: got,
        gap_items: gaps,
        poll: pollLat.summary(),
        received: c.received,
        dropped: c.dropped,
        evicted_before_poll: stopped.capture.evicted
      };
      await smokeLog(`LOAD_BURST ${JSON.stringify(r)}`);
      expect(got > 0, "nothing delivered");
      return JSON.stringify(r);
    })
  );
  checks.push(
    await check("load.stop_start_30", async () => {
      const inv = await currentInvestigation();
      let lines = 0;
      for (let i = 0; i < 30; i++) {
        const info = await captureStart(inv, { kind: "smoke_process" }, false);
        const t0 = performance.now();
        let p = await capturePoll(info.id, 0, 50);
        while (
          p.items.filter((x) => x.kind === "line").length === 0 &&
          performance.now() - t0 < 5000
        ) {
          await sleep(50);
          p = await capturePoll(info.id, 0, 50);
        }
        lines += p.items.length;
        await captureStop(info.id);
      }
      await smokeLog("LOAD_STOPSTART_DONE");
      await sleep(1500); // the script counts processes and files now
      return `30 × start/stop of a service with a grandchild, ${lines} items seen`;
    })
  );
}

/** Stage 15: 20k-event compare, IPC (parse + compare + DTO + JSON + transfer) and in the WebView (to rows drawn). */
async function compareRenderScenario(checks: SmokeCheck[]) {
  checks.push(
    await check("load.compare_20k_render", async () => {
      const t0 = performance.now();
      while (!document.querySelector("[role=listbox] [role=option]")) {
        if (performance.now() - t0 > 30_000)
          throw new Error("the sample did not open");
        buttonNamed("Open sample")?.click();
        await sleep(1000);
      }
      goTo("Runs");
      const section = await waitFor(
        () => byLabel("Recorded live runs"),
        10_000,
        "recorded runs"
      );
      for (const name of ["baseline", "candidate"]) {
        const btn = await waitFor(
          () =>
            [...section.querySelectorAll<HTMLButtonElement>("button")].find(
              (b) => b.textContent === "Import a run file…" && !b.disabled
            ),
          10_000,
          "import button"
        );
        btn.click();
        await waitFor(
          () =>
            section
              .querySelector("[role=status]")
              ?.textContent?.includes(`Imported: ${name}`)
              ? true
              : null,
          60_000,
          `imported ${name}`
        ).catch(() => {
          throw new Error(
            `import ${name}: ${section.querySelector("[role=status],[role=alert]")?.textContent ?? "no message"}`
          );
        });
      }
      const imported =
        section.querySelector("[role=status]")?.textContent ?? "";
      const selects = [
        ...section.querySelectorAll<HTMLSelectElement>("select")
      ];
      const [b, c] = [selects[0]?.value ?? "", selects[1]?.value ?? ""];
      expect(Boolean(b && c && b !== c), `runs ${b} / ${c}`);
      const ipc = new Hist();
      const ui = new Hist();
      let rows = 0;
      for (let i = 0; i < 5; i++) {
        const t = performance.now();
        await compareRecordedRuns(b, c);
        ipc.add(performance.now() - t);
      }
      for (let i = 0; i < 5; i++) {
        const t0 = performance.now();
        buttonNamed("Compare these runs")?.click();
        // query again on every poll (the sample's list may be found first). In
        // Differences mode the top of a 20k comparison can be folded groups
        // only (headings and "N unchanged steps", not options): any drawn
        // timeline item counts.
        const drawn = () => {
          const l = document.querySelector("[role=listbox]");
          return l &&
            l.querySelectorAll(".row, .tl-head, .tl-fold").length > 0 &&
            textOf("[aria-label=Result]").length > 0
            ? l
            : null;
        };
        const list = await waitFor(drawn, 30_000, "rows").catch(
          (e: unknown) => {
            const l = document.querySelector("[role=listbox]");
            const view =
              document
                .querySelector("[aria-current=page]")
                ?.textContent?.trim() ?? "none";
            throw new Error(
              `${String(e)}; view ${view}; listbox ${l ? "yes" : "no"} with ${l?.querySelectorAll("[role=option]").length ?? 0} options; result “${textOf("[aria-label=Result]").slice(0, 60)}”; alerts “${[
                ...document.querySelectorAll("[role=alert]")
              ]
                .map((x) => x.textContent?.trim())
                .join(" / ")
                .slice(0, 160)}”`
            );
          }
        );
        await nextFrame();
        ui.add(performance.now() - t0);
        rows = list.querySelectorAll(".row, .tl-head, .tl-fold").length;
        buttonNamed("Back to the sample comparison")?.click();
        await waitFor(
          () =>
            !(document.body.textContent ?? "").includes("Recorded live runs.")
              ? true
              : null,
          10_000,
          "back to sample"
        );
        goTo("Runs");
        await waitFor(
          () => byLabel("Recorded live runs"),
          10_000,
          "recorded runs"
        );
      }
      const r = {
        imported: imported.slice(0, 160),
        ipc_ms: ipc.summary(),
        click_to_rows_drawn_ms: ui.summary(),
        rows_in_dom: rows
      };
      await smokeLog(`COMPARE_RENDER ${JSON.stringify(r)}`);
      return JSON.stringify(r);
    })
  );
}

async function killLoopRound(checks: SmokeCheck[]) {
  const round = Number((await smokeParam("ROUND")) ?? "1");
  const ws = await workspaceOpen();
  const inv = (await sampleInvestigationOpen(ws.workspace.id)).investigation;
  const view = await investigationOpen(inv.id);
  const before = { pins: view.evidence.length, notes: view.notes.length };
  // every earlier round acknowledged one pin with its note before it was killed
  const ok = before.pins === round - 1 && before.notes >= round - 1;
  const cmp = await compareSampleRuns("good", "bad");
  const row = cmp.rows[cmp.first_difference?.row ?? 0];
  await pinCompareRow(
    inv.id,
    {
      sample_id: "foreground-duplicate-tx",
      baseline_run_id: "good",
      candidate_run_id: "bad",
      volatile_fields: null,
      baseline_index: row?.baseline?.index ?? null,
      candidate_index: row?.candidate?.index ?? null
    },
    `pin of round ${round}`
  );
  const cap = await captureStart(inv.id, { kind: "smoke_process" }, true);
  const live = await captureStart(
    inv.id,
    { kind: "synthetic", profile: "steady", rate_per_sec: 500 },
    true
  );
  await smokeLog(
    `KILL_READY ${JSON.stringify({ round, before, ok, captures: [cap.id, live.id] })}`
  );
  checks.push({ name: "kill.pins_kept", ok, detail: JSON.stringify(before) });
  // keep writing notes until the script kills the app
  for (let i = 0; ; i++) {
    await noteCreate(inv.id, null, `filler ${round}.${i}`).catch(
      () => undefined
    );
    if (i === 0) await smokeLog("KILL_WRITING");
    await sleep(20);
  }
}
