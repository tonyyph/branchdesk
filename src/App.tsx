import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  appVersion,
  compareRecordedRuns,
  importRunFile,
  captureStopInvestigation,
  investigationCreate,
  investigationOpen,
  investigationRename,
  isCommandError,
  onCloseRequested,
  openSample,
  sampleInvestigationOpen,
  sessionSave,
  windowCloseReady,
  windowSetMode,
  workspaceChooseRepo,
  workspaceOpen
} from "./ipc/contract";
import type {
  AppVersion,
  Investigation,
  InvestigationDto,
  Note,
  PinDto,
  RowAnchor,
  Sample,
  SearchHit,
  Workspace
} from "./ipc/contract";
import { SampleView } from "./features/investigations/SampleView";
import { InvestigationNav, VIEWS } from "./features/investigations/InvestigationNav";
import { DynamicMenu } from "./features/motion/DynamicMenu";
import { CompareView } from "./features/compare/CompareView";
import { NotesView } from "./features/notes/NotesView";
import { GitView } from "./features/git/GitView";
import { GetStartedPill, GuideView } from "./features/guide/GuideView";
import { markDone, stepsSeen } from "./features/guide/onboarding";
import type { StepId } from "./features/guide/onboarding";
import { GitStrip } from "./features/git/GitStrip";
import { LiveView } from "./features/capture/LiveView";
import { RecordedRuns, recordedRuns } from "./features/compare/RecordedRuns";
import { anchorOf, sameAnchor } from "./features/compare/anchor";
import { PinPanel } from "./features/notes/PinPanel";
import { flushAllNotes } from "./features/notes/autosave";
import { parseSession } from "./features/session/session";
import type { SessionState, View } from "./features/session/session";
import { useTheme } from "./features/settings/theme";
import { ActionPalette } from "./features/shell/ActionPalette";
import { CommandButton } from "./features/shell/CommandButton";
import { clickAction, focusFind, useCommands } from "./features/shell/commands";
import type { Action } from "./features/shell/commands";
import { useZoom } from "./features/shell/zoom";
import {
  SIDEBAR,
  SIDEBAR_HIDDEN_KEY,
  useLayout
} from "./features/shell/layout";
import { Splitter } from "./ui/Splitter";
import { PathText } from "./ui/PathText";
import type { CSSProperties } from "react";
import type { ThemeSetting } from "./features/settings/theme";
import { HttpView } from "./features/http/HttpView";
import { ExportView } from "./features/handoff/ExportView";
import { DatabaseView } from "./features/database/DatabaseView";
import { RetestView } from "./features/handoff/RetestView";
import { onGoToView } from "./features/shell/navigate";
import { DiagnosticsDialog } from "./features/shell/DiagnosticsDialog";
import { BranchMark, Icon, type IconName } from "./ui/icons";
import { AGENT_DEMO } from "./features/panels/flags";
import { NotificationsView } from "./features/panels/NotificationsView";
import { SettingsView } from "./features/panels/SettingsView";
import type { NoticeEntry, Panel } from "./features/panels/panels";
import "./features/panels/panels.css";
import { Launcher } from "./features/launcher/Launcher";
import "./features/launcher/launcher.css";
import type { NavBadge } from "./features/investigations/InvestigationNav";
import appIcon from "./assets/branchdesk-icon.png";
import { EmptyArt } from "./ui/illustrations";

type SampleState =
  | { status: "idle" }
  | { status: "loading" }
  | { status: "ready"; sample: Sample }
  | { status: "error"; message: string };

type StoreState =
  | { status: "loading" }
  | { status: "ready"; workspace: Workspace; investigations: Investigation[] }
  | { status: "unavailable"; message: string };

function errorMessage(e: unknown): string {
  if (isCommandError(e)) return `${e.message} (${e.code})`;
  return e instanceof Error ? e.message : String(e);
}

const THEMES: { value: ThemeSetting; label: string }[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" }
];

const SESSION_SAVE_DELAY_MS = 300;

/** Shortcut hints in the status bar, for the view in use. */
const DEFAULT_KEYS: [string, string][] = [
  ["⌘K", "Actions"],
  ["⌘1–9", "Views"]
];
const VIEW_KEYS: Partial<Record<View, [string, string][]>> = {
  compare: [
    ["↑↓", "Move"],
    ["N", "Next difference"],
    ["U", "Unchanged steps"],
    ["⌘J", "First difference"],
    ["Esc", "Close"]
  ],
  notes: [
    ["⌘F", "Search"],
    ["⌘K", "Actions"]
  ],
  live: [
    ["⌘F", "Find"],
    ["⌘K", "Actions"]
  ]
};

function defaultPair(s: Sample) {
  const base =
    s.runs.find((r) => r.role === "baseline")?.run_id ??
    s.runs[0]?.run_id ??
    "";
  const cand = s.runs.find((r) => r.role === "candidate")?.run_id ?? base;
  return { baseline: base, candidate: cand };
}

function sampleIdOf(inv: Investigation): string | null {
  return inv.origin?.startsWith("sample:")
    ? inv.origin.slice("sample:".length)
    : null;
}

function upsert(list: Investigation[], inv: Investigation): Investigation[] {
  return [inv, ...list.filter((i) => i.id !== inv.id)].sort(
    (a, b) => b.opened_at - a.opened_at
  );
}

/** Top bar buttons for the pages that are not part of an investigation. */
const PANEL_BUTTONS: [Panel, string, IconName][] = [
  ["guide", "Guide", "guide"],
  ["settings", "Settings", "settings"],
  ["notifications", "Notifications", "notifications"],
  ...(AGENT_DEMO ? ([["agent", "Agent chat", "agent"]] as [Panel, string, IconName][]) : [])
];

// Review loads on first use (smaller startup bundle); pages sharing code with others stay in the main chunk.
const ReviewView = lazy(() => import("./features/review/ReviewView").then((m) => ({ default: m.ReviewView })));

// The Agent chat example page exists in dev and test builds only (see flags.ts):
// in a release build the condition is false at build time and the page is not bundled.
const AgentView = AGENT_DEMO
  ? lazy(() => import("./features/panels/AgentView").then((m) => ({ default: m.AgentView })))
  : null;

export default function App() {
  const [version, setVersion] = useState<AppVersion | null>(null);
  const [versionError, setVersionError] = useState<string | null>(null);
  const [store, setStore] = useState<StoreState>({ status: "loading" });
  const [restoring, setRestoring] = useState(true);
  const [inv, setInv] = useState<InvestigationDto | null>(null);
  const [invError, setInvError] = useState<string | null>(null);
  const [sample, setSample] = useState<SampleState>({ status: "idle" });
  const [view, setViewState] = useState<View>("compare");
  /** Settings, Notifications or Agent: shown instead of the view until a view is picked. */
  const [panel, setPanel] = useState<Panel | null>(null);
  /** The small welcome window at launch, then the full workspace. */
  const [mode, setMode] = useState<"launcher" | "workspace">("launcher");
  /** The session saved at the last close: applied when its investigation is picked again. */
  const [lastSession, setLastSession] = useState<SessionState | null>(null);
  // Rust sizes the window: small and fixed for the welcome window, full for the workspace
  useEffect(() => {
    windowSetMode(mode).catch(() => {
      /* web preview / tests: no window */
    });
  }, [mode]);
  const setView = useCallback((v: View) => {
    setPanel(null);
    setViewState(v);
    setMode("workspace");
  }, []);
  const [pair, setPair] = useState({ baseline: "good", candidate: "bad" });
  /** Two recorded live runs open in Compare (instead of the sample's runs). */
  const [recordedPair, setRecordedPair] = useState<{
    baseline: string;
    candidate: string;
  } | null>(null);
  const [selection, setSelection] = useState<{
    anchor: RowAnchor | null;
    open: boolean;
  }>({
    anchor: null,
    open: false
  });
  // `key` remounts Compare so it applies `anchor` (restore, "Show row in Compare")
  const [nav, setNav] = useState<{
    key: number;
    anchor: RowAnchor | null;
    open: boolean;
  }>({
    key: 0,
    anchor: null,
    open: false
  });
  const [renamingId, setRenamingId] = useState<string | null>(null);
  // Git view: run to show first; bumped after a capture so the Compare strip reloads
  const [gitRun, setGitRun] = useState<string | null>(null);
  const [gitVersion, setGitVersion] = useState(0);
  const [theme, setTheme] = useTheme();
  const zoom = useZoom();
  const [layout, setLayout] = useLayout();
  const [sidebarHidden, setSidebarHidden] = useState(() => {
    try {
      return localStorage.getItem(SIDEBAR_HIDDEN_KEY) === "1";
    } catch {
      return false;
    }
  });
  const toggleSidebar = () =>
    setSidebarHidden((h) => {
      try {
        localStorage.setItem(SIDEBAR_HIDDEN_KEY, h ? "0" : "1");
      } catch {
        /* storage unavailable: keep for this session */
      }
      return !h;
    });
  const [paletteOpen, setPaletteOpen] = useState(false);
  const openPalette = useCallback(() => setPaletteOpen(true), []);
  const closePalette = useCallback(() => setPaletteOpen(false), []);
  const [diagOpen, setDiagOpen] = useState(false);
  /** Short message read by VoiceOver and shown in the status bar (shortcut feedback). */
  const [notice, setNoticeState] = useState<string | null>(null);
  /** Every notice of this launch, newest first, for the Notifications page (memory only). */
  const [noticeLog, setNoticeLog] = useState<NoticeEntry[]>([]);
  const [unread, setUnread] = useState(0);
  const noticeSeq = useRef(0);
  const setNotice = useCallback((text: string | null) => {
    setNoticeState(text);
    if (!text) return;
    const id = ++noticeSeq.current;
    setNoticeLog((l) => [{ id, text, at: Date.now() }, ...l].slice(0, 200));
    setUnread((n) => n + 1);
  }, []);
  const openPanel = useCallback((p: Panel) => {
    if (p === "agent" && !AGENT_DEMO) return;
    setPanel((cur) => (cur === p ? null : p));
    if (p === "notifications") setUnread(0);
  }, []);

  const workspaceId = store.status === "ready" ? store.workspace.id : null;

  useEffect(() => {
    appVersion().then(setVersion, (e: unknown) =>
      setVersionError(errorMessage(e))
    );
  }, []);

  // live captures belong to one investigation; opening another one stops them
  const shownId = useRef<string | null>(null);

  /** Shows an opened investigation; `restore` reapplies a saved session. */
  const show = useCallback(
    async (dto: InvestigationDto, restore?: SessionState) => {
      const previous = shownId.current;
      if (previous && previous !== dto.investigation.id) {
        captureStopInvestigation(previous).catch(() => undefined);
      }
      shownId.current = dto.investigation.id;
      // whatever opened it (welcome window, menu, palette), the workspace shows it
      setMode("workspace");
      setRecordedPair(null);
      setInv(dto);
      setInvError(null);
      const sampleId = sampleIdOf(dto.investigation);
      const anchor = restore?.anchor ?? null;
      const open = restore?.inspector_open ?? false;
      setView(restore?.view ?? (sampleId ? "compare" : "notes"));
      setSelection({ anchor, open });
      if (!sampleId) {
        setSample({ status: "idle" });
        setNav((n) => ({ key: n.key + 1, anchor: null, open: false }));
        return;
      }
      setSample({ status: "loading" });
      try {
        const s = await openSample(sampleId);
        const ids = new Set(s.runs.map((r) => r.run_id));
        const saved = restore?.pair;
        setPair(
          saved && ids.has(saved.baseline) && ids.has(saved.candidate)
            ? saved
            : defaultPair(s)
        );
        setNav((n) => ({ key: n.key + 1, anchor, open }));
        setSample({ status: "ready", sample: s });
      } catch (e) {
        setSample({ status: "error", message: errorMessage(e) });
      }
    },
    [setView]
  );

  // open the workspace and restore the last session
  useEffect(() => {
    let live = true;
    workspaceOpen().then(
      async (ws) => {
        if (!live) return;
        setStore({
          status: "ready",
          workspace: ws.workspace,
          investigations: ws.investigations
        });
        const s = parseSession(ws.session);
        if (s.investigation_id) {
          try {
            // only check it still opens: the welcome window offers it first
            await investigationOpen(s.investigation_id);
            if (live) setLastSession(s);
          } catch {
            /* deleted or unreadable: start from the welcome screen */
          }
        }
        if (live) setRestoring(false);
      },
      (e: unknown) => {
        if (!live) return;
        setStore({
          status: "unavailable",
          message: isCommandError(e) ? e.message : String(e)
        });
        setRestoring(false);
      }
    );
    return () => {
      live = false;
    };
  }, [show]);

  // ---- session: saved shortly after every change, and on close ----------------
  const session = useMemo<SessionState>(
    () => ({
      v: 1,
      investigation_id: inv?.investigation.id ?? null,
      view,
      pair: inv && sampleIdOf(inv.investigation) ? pair : null,
      anchor: selection.anchor,
      inspector_open: selection.open
    }),
    [inv, view, pair, selection]
  );
  const latest = useRef({ workspaceId, session, mode });
  useEffect(() => {
    latest.current = { workspaceId, session, mode };
  }, [workspaceId, session, mode]);

  useEffect(() => {
    if (!workspaceId || restoring || mode === "launcher") return;
    const t = setTimeout(() => {
      sessionSave(workspaceId, session).catch(() => {
        /* best effort: the next change saves again */
      });
    }, SESSION_SAVE_DELAY_MS);
    return () => clearTimeout(t);
  }, [workspaceId, session, restoring, mode]);

  // window close / quit: flush note saves and the session, then let it close
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    onCloseRequested(() => {
      void (async () => {
        await flushAllNotes();
        const { workspaceId: ws, session: s, mode: m } = latest.current;
        // closed from the welcome window: keep the session of the last workspace
        if (ws && m === "workspace")
          await sessionSave(ws, s).catch(() => undefined);
        await windowCloseReady().catch(() => undefined);
      })();
    }).then(
      (u) => {
        if (disposed) u();
        else unlisten = u;
      },
      () => {
        /* no event bridge (web preview): nothing to hand shake with */
      }
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // ---- actions ------------------------------------------------------------------
  function remember(i: Investigation) {
    setStore((s) =>
      s.status === "ready"
        ? { ...s, investigations: upsert(s.investigations, i) }
        : s
    );
  }

  async function onOpenSample() {
    if (store.status !== "ready") {
      // store unavailable: the sample still works, without pins or notes
      setSample({ status: "loading" });
      try {
        const s = await openSample();
        setPair(defaultPair(s));
        setView("compare");
        setNav((n) => ({ key: n.key + 1, anchor: null, open: false }));
        setSample({ status: "ready", sample: s });
      } catch (e) {
        setSample({ status: "error", message: errorMessage(e) });
      }
      return;
    }
    setSample({ status: "loading" });
    try {
      const dto = await sampleInvestigationOpen(store.workspace.id);
      remember(dto.investigation);
      await show(dto);
    } catch (e) {
      setSample({ status: "error", message: errorMessage(e) });
    }
  }

  async function onOpenInvestigation(
    id: string
  ): Promise<InvestigationDto | null> {
    try {
      const dto = await investigationOpen(id);
      remember(dto.investigation);
      const saved =
        lastSession?.investigation_id === id ? lastSession : undefined;
      setLastSession(null);
      await show(dto, saved);
      return dto;
    } catch (e) {
      setInvError(errorMessage(e));
      return null;
    }
  }

  async function onCreate() {
    if (store.status !== "ready") return;
    try {
      const dto = await investigationCreate(
        store.workspace.id,
        "Untitled investigation"
      );
      remember(dto.investigation);
      await show(dto);
      setRenamingId(dto.investigation.id);
    } catch (e) {
      setInvError(errorMessage(e));
    }
  }

  async function onRename(id: string, title: string): Promise<string | null> {
    try {
      const i = await investigationRename(id, title);
      remember(i);
      setInv((cur) =>
        cur && cur.investigation.id === i.id
          ? { ...cur, investigation: i }
          : cur
      );
      return null;
    } catch (e) {
      return isCommandError(e) ? e.message : String(e);
    }
  }

  function onPinned(p: PinDto) {
    setInv((cur) =>
      cur && cur.investigation.id === p.evidence.investigation_id
        ? {
            ...cur,
            evidence: [...cur.evidence, p.evidence],
            notes: p.note ? [...cur.notes, p.note] : cur.notes
          }
        : cur
    );
  }

  const onNoteSaved = useCallback((n: Note) => {
    setInv((cur) =>
      cur && cur.investigation.id === n.investigation_id
        ? { ...cur, notes: cur.notes.map((x) => (x.id === n.id ? n : x)) }
        : cur
    );
  }, []);

  function onNoteCreated(n: Note) {
    setInv((cur) =>
      cur && cur.investigation.id === n.investigation_id
        ? { ...cur, notes: [...cur.notes, n] }
        : cur
    );
  }

  function openRow(anchor: RowAnchor) {
    setPair({
      baseline: anchor.baseline_run_id,
      candidate: anchor.candidate_run_id
    });
    setSelection({ anchor, open: true });
    setNav((n) => ({ key: n.key + 1, anchor, open: true }));
    setView("compare");
  }

  async function onOpenHit(hit: SearchHit) {
    const dto =
      inv?.investigation.id === hit.investigation_id
        ? inv
        : await onOpenInvestigation(hit.investigation_id);
    if (!dto) return;
    const anchor = dto.evidence.find((e) => e.id === hit.evidence_id)
      ?.provenance.anchor;
    if (anchor) openRow(anchor);
    else setView("notes");
  }

  /** Stored run id for a sample run id (Compare works on sample ids). */
  function storedRun(sampleRunId: string): string | null {
    return inv?.runs.find((r) => r.origin.run_id === sampleRunId)?.id ?? null;
  }

  function openGit(runId: string | null) {
    setGitRun(runId);
    setView("git");
  }

  // ---- menu bar, shortcuts, action palette ---------------------------------------
  const VIEW_LABEL: Record<View, string> = {
    compare: "Compare",
    runs: "Runs",
    notes: "Notes",
    git: "Git",
    review: "Review",
    live: "Live",
    http: "HTTP",
    db: "Databases",
    retest: "Retest",
    export: "Export"
  };
  const ORDER: View[] = [
    "compare",
    "runs",
    "notes",
    "git",
    "live",
    "http",
    "db",
    "retest",
    "export"
  ];
  const storeReady = store.status === "ready";
  function canShow(v: View): string | null {
    if (v === "compare")
      return sample.status === "ready" || recordedPair
        ? null
        : "open the sample or compare two recorded runs first";
    if (v === "runs") return null;
    if (v === "http" || v === "db" || v === "review")
      return storeReady ? null : "the workspace store is unavailable";
    return inv && storeReady ? null : "open an investigation first";
  }
  function goTo(v: View) {
    setView(v);
  }
  /** Shows the view, then presses its button once it is on screen. */
  function goAndClick(v: View, action: string, fallback: string) {
    setView(v);
    window.setTimeout(() => {
      if (!clickAction(action)) setNotice(fallback);
    }, 50);
  }
  // ---- Guide and the Get started checklist -----------------------------------------
  function openGuide() {
    setMode("workspace");
    setPanel("guide");
  }
  async function showStep(id: StepId) {
    if (id === "sample") return onOpenSample();
    if (id === "repo") return onOpenRepository();
    if (id === "run") return setView("runs");
    if (id === "review") return setView(storeReady ? "review" : "compare");
    // pin: the first difference of the sample (opened first when nothing is compared)
    if (canShow("compare") !== null) await onOpenSample();
    goAndClick(
      "compare",
      "jump-first-difference",
      "Open the sample first, then Jump to first difference."
    );
  }
  const onboardingFacts = {
    sampleOpen: sample.status === "ready",
    hasPin: (inv?.evidence.length ?? 0) > 0,
    hasRepo: store.status === "ready" && !!store.workspace.root_path,
    hasOwnRun: !!inv?.runs.some(
      (r) => r.persistence === "recorded" && !r.origin.sample_id
    ),
    reviewOpen: !panel && view === "review"
  };
  const seen = stepsSeen(onboardingFacts).join(",");
  // a step seen once stays ticked (kept in localStorage)
  useEffect(() => {
    if (seen) markDone(seen.split(",") as StepId[]);
  }, [seen]);

  const actions: Action[] = [
    {
      id: "palette",
      label: "Show all actions",
      group: "Find",
      key: "k",
      enabled: true,
      run: () => setPaletteOpen(true)
    },
    {
      id: "find",
      label: "Find in this view",
      group: "Find",
      key: "f",
      enabled: true,
      run: () => {
        if (!focusFind())
          setNotice(
            `${VIEW_LABEL[view]} has nothing to search. Compare, Notes and Live do.`
          );
      }
    },
    ...ORDER.map((v, i): Action => {
      const why = canShow(v);
      return {
        id: `view:${v}`,
        label: `Go to ${VIEW_LABEL[v]}`,
        group: "Go to",
        key: String(i + 1),
        enabled: why === null,
        ...(why ? { disabledReason: why } : {}),
        run: () => goTo(v)
      };
    }),
    {
      id: "view:review",
      label: "Go to Review",
      group: "Go to",
      key: "r",
      shift: true,
      enabled: canShow("review") === null,
      disabledReason: "the workspace store is unavailable",
      run: () => goTo("review")
    },
    {
      id: "jump_first_difference",
      label: "Jump to first difference",
      group: "Compare",
      key: "j",
      enabled: canShow("compare") === null,
      disabledReason: "open a comparison first",
      run: () =>
        goAndClick(
          "compare",
          "jump-first-difference",
          "These runs have no difference to jump to."
        )
    },
    {
      id: "new_investigation",
      label: "New investigation",
      group: "File",
      key: "n",
      enabled: storeReady,
      disabledReason: "the workspace store is unavailable",
      run: () => void onCreate()
    },
    {
      id: "open_repository",
      label: "Open repository…",
      group: "File",
      key: "o",
      enabled: storeReady,
      disabledReason: "the workspace store is unavailable",
      run: () => void onOpenRepository()
    },
    {
      id: "import_run",
      label: "Import a run file…",
      group: "File",
      key: "o",
      shift: true,
      enabled: !!inv && storeReady,
      disabledReason: "open an investigation first",
      run: () =>
        goAndClick(
          "runs",
          "import-run",
          "Open an investigation to import a run file."
        )
    },
    {
      id: "export_markdown",
      label: "Export as Markdown…",
      group: "File",
      key: "e",
      shift: true,
      enabled: !!inv && storeReady,
      disabledReason: "open an investigation first",
      run: () => goTo("export")
    },
    {
      id: "open_sample",
      label: "Open sample investigation",
      group: "File",
      enabled: sample.status !== "loading" && store.status !== "loading",
      run: () => void onOpenSample()
    },
    {
      id: "show_welcome",
      label: "Show the welcome window",
      group: "File",
      enabled: mode === "workspace",
      disabledReason: "it is open",
      run: () => setMode("launcher")
    },
    {
      id: "open_settings",
      label: "Open settings",
      group: "View",
      key: ",",
      enabled: true,
      run: () => openPanel("settings")
    },
    {
      id: "show_notifications",
      label:
        unread > 0
          ? `Show notifications (${unread} new)`
          : "Show notifications",
      group: "View",
      enabled: true,
      run: () => openPanel("notifications")
    },
    ...(AGENT_DEMO
      ? [
          {
            id: "open_agent",
            label: "Open agent chat",
            group: "View",
            enabled: true,
            run: () => openPanel("agent")
          } satisfies Action
        ]
      : []),
    {
      id: "toggle_sidebar",
      label: sidebarHidden ? "Show sidebar" : "Hide sidebar",
      group: "View",
      key: "\\",
      enabled: true,
      run: toggleSidebar
    },
    {
      id: "zoom_in",
      label: "Zoom in",
      group: "View",
      key: "=",
      enabled: zoom.zoom < 2,
      run: () => zoom.step(1)
    },
    {
      id: "zoom_out",
      label: "Zoom out",
      group: "View",
      key: "-",
      enabled: zoom.zoom > 0.75,
      run: () => zoom.step(-1)
    },
    {
      id: "zoom_reset",
      label: `Actual size (now ${Math.round(zoom.zoom * 100)} %)`,
      group: "View",
      key: "0",
      enabled: true,
      run: () => zoom.step(0)
    },
    ...(["system", "light", "dark"] as const).map(
      (t): Action => ({
        id: `theme:${t}`,
        label:
          t === "system" ? "Use the system appearance" : `Use ${t} appearance`,
        group: "Appearance",
        enabled: theme !== t,
        disabledReason: "in use",
        run: () => setTheme(t)
      })
    ),
    {
      id: "shortcuts",
      label: "Keyboard shortcuts",
      group: "Help",
      key: "/",
      enabled: true,
      run: () => setPaletteOpen(true)
    },
    {
      id: "guide",
      label: "Branch Desk guide",
      group: "Help",
      key: "?",
      shift: true,
      enabled: true,
      run: () => openGuide()
    },
    {
      id: "export_diagnostics",
      label: "Export diagnostics…",
      group: "Help",
      enabled: true,
      run: () => setDiagOpen(true)
    }
  ];
  useCommands(actions);
  // "Go to …" buttons inside empty states
  useEffect(() => onGoToView((v) => setView(v)), [setView]);

  useEffect(() => {
    if (!notice) return;
    const t = window.setTimeout(() => setNoticeState(null), 6000);
    return () => window.clearTimeout(t);
  }, [notice]);

  async function onOpenRepository() {
    if (store.status !== "ready") return;
    try {
      const w = await workspaceChooseRepo(store.workspace.id);
      if (!w) return; // panel closed
      setStore((s) => (s.status === "ready" ? { ...s, workspace: w } : s));
      setGitVersion((n) => n + 1);
      setNotice(`Repository: ${w.root_path ?? "none"}`);
      setMode("workspace");
    } catch (e) {
      setNotice(errorMessage(e));
    }
  }

  // ---- render --------------------------------------------------------------------
  const ready = sample.status === "ready" ? sample.sample : null;
  const runCount = ready ? ready.runs.length : (inv?.runs.length ?? 0);
  const navBadges: Partial<Record<View, NavBadge>> = {
    ...(runCount > 0
      ? {
          runs: {
            text: String(runCount),
            label: `${runCount} run${runCount === 1 ? "" : "s"}`
          }
        }
      : {}),
    ...(inv && inv.notes.length > 0
      ? {
          notes: {
            text: String(inv.notes.length),
            label: `${inv.notes.length} note${inv.notes.length === 1 ? "" : "s"}`
          }
        }
      : {})
  };
  const storeMessage = store.status === "unavailable" ? store.message : null;

  let main;
  // the welcome / runs page stands in when a view has nothing to show: its keys are the default ones
  let keysFor: View | null = view;
  if (panel === "guide") {
    keysFor = null;
    main = (
      <GuideView
        onStep={(id) => void showStep(id)}
        onOpenView={setView}
        viewLabel={VIEW_LABEL}
      />
    );
  } else if (panel === "settings") {
    keysFor = null;
    main = (
      <SettingsView
        theme={theme}
        onTheme={setTheme}
        zoom={zoom.zoom}
        onZoom={zoom.step}
        sidebarWidth={layout.sidebar}
        onSidebarWidth={(w) => setLayout({ sidebar: w })}
        sidebarHidden={sidebarHidden}
        onToggleSidebar={toggleSidebar}
        onShortcuts={() => setPaletteOpen(true)}
        onDiagnostics={() => setDiagOpen(true)}
      />
    );
  } else if (panel === "notifications") {
    keysFor = null;
    main = (
      <NotificationsView entries={noticeLog} onClear={() => setNoticeLog([])} />
    );
  } else if (panel === "agent" && AgentView) {
    keysFor = null;
    main = (
      <Suspense fallback={null}>
        <AgentView investigation={inv} />
      </Suspense>
    );
  } else if (view === "review" && store.status === "ready") {
    main = <ReviewView key={store.workspace.id} workspace={store.workspace} />;
  } else if (view === "db" && store.status === "ready") {
    main = (
      <DatabaseView
        key={store.workspace.id}
        workspaceId={store.workspace.id}
        investigation={inv}
        onPinned={onPinned}
        onNoteSaved={onNoteSaved}
      />
    );
  } else if (view === "http" && store.status === "ready") {
    main = (
      <HttpView
        key={store.workspace.id}
        workspaceId={store.workspace.id}
        investigation={inv}
        onPinned={onPinned}
        onNoteSaved={onNoteSaved}
      />
    );
  } else if (view === "retest" && inv && store.status === "ready") {
    main = <RetestView key={inv.investigation.id} investigation={inv} />;
  } else if (view === "export" && inv && store.status === "ready") {
    main = (
      <ExportView
        key={`${inv.investigation.id}:${inv.notes.length}:${inv.evidence.length}`}
        investigation={inv}
      />
    );
  } else if (view === "live" && inv && store.status === "ready") {
    main = (
      <LiveView
        key={inv.investigation.id}
        workspaceId={store.workspace.id}
        investigation={inv}
        onPinned={onPinned}
        onNoteSaved={onNoteSaved}
        onRunsChanged={() => {
          const id = inv.investigation.id;
          investigationOpen(id).then(
            (dto) =>
              setInv((cur) => (cur && cur.investigation.id === id ? dto : cur)),
            () => undefined
          );
        }}
      />
    );
  } else if (view === "git" && inv && store.status === "ready") {
    main = (
      <GitView
        key={inv.investigation.id}
        workspace={store.workspace}
        investigation={inv}
        initialRunId={gitRun}
        onWorkspaceChange={(w) =>
          setStore((s) => (s.status === "ready" ? { ...s, workspace: w } : s))
        }
        onCaptured={() => setGitVersion((n) => n + 1)}
        onPinned={onPinned}
        onNoteCreated={onNoteCreated}
        onNoteSaved={onNoteSaved}
      />
    );
  } else if (view === "notes" && inv && workspaceId) {
    main = (
      <NotesView
        key={inv.investigation.id}
        workspaceId={workspaceId}
        investigation={inv}
        onOpenRow={openRow}
        onOpenHit={(h) => void onOpenHit(h)}
        onNoteCreated={onNoteCreated}
        onNoteSaved={onNoteSaved}
      />
    );
  } else if (view === "compare" && recordedPair && inv) {
    main = (
      <CompareView
        key={`recorded:${inv.investigation.id}`}
        runs={recordedRuns(inv).map((r) => ({ run_id: r.id, label: r.label }))}
        load={compareRecordedRuns}
        baseline={recordedPair.baseline}
        candidate={recordedPair.candidate}
        onPairChange={(baseline, candidate) =>
          setRecordedPair({ baseline, candidate })
        }
        detailHeight={layout.detail}
        onDetailHeight={(h) => setLayout({ detail: h })}
        context={
          <p className="strip small">
            Recorded live runs.{" "}
            {ready && (
              <button
                type="button"
                className="btn-link small"
                onClick={() => setRecordedPair(null)}
              >
                Back to the sample comparison
              </button>
            )}
          </p>
        }
      />
    );
  } else if (ready && view === "compare") {
    main = (
      <CompareView
        key={nav.key}
        runs={ready.runs}
        baseline={pair.baseline}
        candidate={pair.candidate}
        onPairChange={(baseline, candidate) => {
          setPair({ baseline, candidate });
          setSelection({ anchor: null, open: false });
        }}
        initialAnchor={nav.anchor}
        initialOpen={nav.open}
        detailHeight={layout.detail}
        onDetailHeight={(h) => setLayout({ detail: h })}
        onSelectionChange={(anchor, open) => setSelection({ anchor, open })}
        context={
          inv && store.status === "ready" ? (
            <GitStrip
              key={`${gitVersion}:${store.workspace.root_path ?? ""}`}
              baselineRunId={storedRun(pair.baseline)}
              candidateRunId={storedRun(pair.candidate)}
              onOpenGit={openGit}
            />
          ) : null
        }
        renderPin={(result, row, render) => (
          <PinPanel
            key={`${row.baseline?.index ?? "-"}:${row.candidate?.index ?? "-"}`}
            investigation={inv}
            unavailable={
              storeMessage ? `Notes are unavailable: ${storeMessage}` : null
            }
            result={result}
            row={row}
            onPinned={onPinned}
            onNoteCreated={onNoteCreated}
            onNoteSaved={onNoteSaved}
            render={render}
          />
        )}
        isPinned={(result, row) => {
          if (!inv || inv.evidence.length === 0) return false;
          const a = anchorOf(result, row);
          return inv.evidence.some((e) => sameAnchor(e.provenance.anchor, a));
        }}
      />
    );
  } else {
    keysFor = null;
    const title = ready
      ? "Runs in this sample"
      : inv
        ? inv.investigation.title
        : "Welcome";
    main = (
      <div className="page">
        <header className="toolbar">
          <h1 className="toolbar-title">{title}</h1>
          {!ready && !inv && (
            <button
              type="button"
              className="btn-primary"
              onClick={() => void onOpenSample()}
              disabled={
                sample.status === "loading" || store.status === "loading"
              }
            >
              Open sample
            </button>
          )}
        </header>
        <section className="content" aria-live="polite">
          {restoring && sample.status === "idle" && (
            <p className="muted">Opening your last investigation…</p>
          )}
          {!restoring && !inv && sample.status === "idle" && (
            <div className="empty welcome">
              <BranchMark />
              <h2>Find where a good run and a bad run part ways</h2>
              <p className="muted">
                The sample holds two recordings of a duplicate-transaction bug,
                plus edge cases. It runs offline, no device or database needed.
              </p>
              <button
                type="button"
                className="btn-primary"
                onClick={() => void onOpenSample()}
                disabled={store.status === "loading"}
              >
                Open sample
              </button>
            </div>
          )}
          {inv && !sampleIdOf(inv.investigation) && (
            <div className="empty">
              <EmptyArt name="runs" />
              <h2>No runs in this investigation yet</h2>
              <p className="muted">
                Recording runs from a device arrives with live capture. Notes
                already work here; to try Compare, open the sample
                investigation.
              </p>
              <div className="empty-actions">
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => setView("notes")}
                >
                  Go to notes
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => void onOpenSample()}
                >
                  Open sample
                </button>
              </div>
            </div>
          )}
          {sample.status === "loading" && (
            <p className="muted">Reading sample runs…</p>
          )}
          {sample.status === "error" && (
            <div className="error" role="alert">
              <strong>The sample could not be opened.</strong> {sample.message}
            </div>
          )}
          {ready && <SampleView sample={ready} />}
          {inv && (
            <RecordedRuns
              key={inv.investigation.id}
              investigation={inv}
              onCompare={(baseline, candidate) => {
                setRecordedPair({ baseline, candidate });
                setView("compare");
              }}
              onImport={async () => {
                const r = await importRunFile(inv.investigation.id);
                if (r) {
                  setInv((cur) =>
                    cur && cur.investigation.id === r.run.investigation_id
                      ? { ...cur, runs: [...cur.runs, r.run] }
                      : cur
                  );
                }
                return r;
              }}
            />
          )}
        </section>
      </div>
    );
  }

  if (mode === "launcher") {
    return (
      <div className="launcher-shell">
        <Launcher
          version={version?.version ?? null}
          repoPath={store.status === "ready" ? store.workspace.root_path : null}
          investigations={store.status === "ready" ? store.investigations : []}
          lastId={
            lastSession?.investigation_id ?? inv?.investigation.id ?? null
          }
          problem={
            storeMessage ??
            invError ??
            (sample.status === "error" ? sample.message : null)
          }
          busy={store.status === "loading" || sample.status === "loading"}
          onOpenSample={() => void onOpenSample()}
          onOpenRepository={() => void onOpenRepository()}
          onNew={() => void onCreate()}
          onOpen={(id) => void onOpenInvestigation(id)}
          onTour={openGuide}
        />
        {paletteOpen && (
          <ActionPalette
            actions={actions}
            onClose={() => setPaletteOpen(false)}
          />
        )}
        {diagOpen && <DiagnosticsDialog onClose={() => setDiagOpen(false)} />}
      </div>
    );
  }

  return (
    <div
      className="app"
      data-sidebar={sidebarHidden ? "hidden" : "shown"}
      style={{ "--sidebar-width": `${layout.sidebar}px` } as CSSProperties}
    >
      <header className="topbar" data-tauri-drag-region>
        <div className="topbar-start" data-tauri-drag-region>
          <button
            type="button"
            className="topbar-btn"
            aria-label={sidebarHidden ? "Show sidebar" : "Hide sidebar"}
            aria-expanded={!sidebarHidden}
            aria-controls="sidebar"
            title={`${sidebarHidden ? "Show" : "Hide"} sidebar (⌘\\)`}
            onClick={toggleSidebar}
          >
            <Icon
              name={sidebarHidden ? "panel-left-open" : "panel-left-close"}
            />
          </button>
          {sidebarHidden && (inv || ready) && (
            <DynamicMenu
              label="Go to"
              title={
                panel
                  ? (PANEL_BUTTONS.find(([p]) => p === panel)?.[1] ?? "Pages")
                  : (VIEWS.find((v) => v.value === view)?.label ?? "Pages")
              }
              items={VIEWS.map((v) => ({
                id: v.value,
                label: v.label,
                icon: <Icon name={v.value} />,
                badge: navBadges[v.value]?.text,
                description: navBadges[v.value]?.label,
                current: !panel && view === v.value
              }))}
              onPick={(id) => setView(id as View)}
            />
          )}
          <span className="topbar-sep" aria-hidden="true" />
          <div className="topbar-actions" role="group" aria-label="Pages">
            {PANEL_BUTTONS.map(([p, label, icon]) => (
              <button
                key={p}
                type="button"
                className="topbar-btn"
                aria-label={
                  p === "notifications" && unread > 0
                    ? `${label}, ${unread} new`
                    : label
                }
                aria-pressed={panel === p}
                title={p === "settings" ? `${label} (⌘,)` : label}
                onClick={() => openPanel(p)}
              >
                <Icon name={icon} />
                {p === "notifications" && unread > 0 && (
                  <span className="topbar-badge" aria-hidden="true">
                    {unread > 9 ? "9+" : unread}
                  </span>
                )}
              </button>
            ))}
          </div>
        </div>
        <CommandButton
          open={paletteOpen}
          actions={actions}
          onOpen={openPalette}
          onClose={closePalette}
        />
        <fieldset className="theme-pick">
          <legend className="visually-hidden">Appearance</legend>
          <div className="theme-switch">
            {THEMES.map((t) => (
              <label key={t.value} title={t.label}>
                <input
                  type="radio"
                  name="theme"
                  value={t.value}
                  checked={theme === t.value}
                  onChange={() => setTheme(t.value)}
                />
                <Icon name={t.value} />
                <span className="theme-switch-label">{t.label}</span>
              </label>
            ))}
          </div>
        </fieldset>
      </header>
      {!sidebarHidden && (
        <Splitter
          label="Resize sidebar"
          pane="left"
          className="sidebar-edge"
          value={layout.sidebar}
          min={SIDEBAR.min}
          max={SIDEBAR.max}
          initial={SIDEBAR.initial}
          onChange={(w) => setLayout({ sidebar: w })}
        />
      )}
      <aside
        className="sidebar"
        id="sidebar"
        aria-label="Workspace"
        inert={sidebarHidden}
        aria-hidden={sidebarHidden || undefined}
      >
        <div className="wordmark">
          <img src={appIcon} alt="" width={24} height={24} />
          <span>Branch Desk</span>
        </div>
        <nav className="nav" aria-label="Investigation">
          <section
            className="nav-block repo-card"
            aria-labelledby="nav-workspace"
          >
            <span className="repo-card-icon" aria-hidden="true">
              <Icon name="folder" />
            </span>
            <div className="repo-card-body">
              <h2 className="nav-title" id="nav-workspace">
                Repository
              </h2>
              {store.status === "ready" &&
                (store.workspace.root_path ? (
                  <p className="nav-context">
                    <span className="nav-repo-name">
                      {store.workspace.root_path
                        .split("/")
                        .filter(Boolean)
                        .pop()}
                    </span>
                    <PathText
                      className="nav-repo"
                      path={store.workspace.root_path}
                    />
                  </p>
                ) : (
                  <p className="nav-context nav-row">
                    <span className="muted">None open</span>
                    <button
                      type="button"
                      className="btn-link small nav-link"
                      onClick={() => void onOpenRepository()}
                    >
                      Open…
                    </button>
                  </p>
                ))}
              {store.status === "loading" && (
                <p className="nav-empty">Opening…</p>
              )}
            </div>
          </section>
          {store.status === "unavailable" && (
            <p className="nav-warning" role="alert">
              <span aria-hidden="true">⚠ </span>Notes and investigations are
              unavailable. {store.message}
            </p>
          )}
          {store.status === "ready" && (
            <InvestigationNav
              investigations={store.investigations}
              currentId={inv?.investigation.id ?? null}
              view={panel ? null : view}
              renamingId={renamingId}
              onRenamingChange={setRenamingId}
              onOpen={(id) => void onOpenInvestigation(id)}
              onCreate={() => void onCreate()}
              onRename={onRename}
              onView={setView}
              badges={navBadges}
            />
          )}
          {store.status === "unavailable" && ready && (
            <div className="view-nav" role="group" aria-label="Views">
              {(["compare", "runs"] as const).map((v) => (
                <button
                  key={v}
                  type="button"
                  className="nav-item"
                  aria-current={view === v ? "page" : undefined}
                  onClick={() => setView(v)}
                >
                  <span className="nav-label">
                    {v === "compare" ? "Compare" : "Runs"}
                  </span>
                </button>
              ))}
            </div>
          )}
          {invError && (
            <p className="nav-warning" role="alert">
              {invError}
            </p>
          )}
          <GetStartedPill onOpen={openGuide} />
        </nav>
      </aside>

      <main className="main">
        <Suspense fallback={<p className="muted small page-loading" role="status">Loading…</p>}>{main}</Suspense>
        {diagOpen && <DiagnosticsDialog onClose={() => setDiagOpen(false)} />}

        <footer className="statusbar">
          {version ? (
            <span className="statusbar-version" data-testid="app-version">
              {version.name} {version.version} · Tauri {version.tauri_version} ·
              event schema v{version.event_schema_version}
            </span>
          ) : versionError ? (
            <span className="health-warning" role="alert">
              <span aria-hidden="true">⚠</span> Backend unavailable:{" "}
              {versionError}
            </span>
          ) : (
            <span className="muted">Connecting to backend…</span>
          )}
          <span
            className="statusbar-notice"
            aria-live="polite"
            data-testid="notice"
          >
            {notice}
          </span>
          <span className="statusbar-keys" aria-label="Shortcuts">
            {((keysFor && VIEW_KEYS[keysFor]) ?? DEFAULT_KEYS).map(
              ([k, what]) => (
                <span key={what} className="statusbar-key">
                  <kbd>{k}</kbd>
                  {what}
                </span>
              )
            )}
          </span>
        </footer>
      </main>
    </div>
  );
}
