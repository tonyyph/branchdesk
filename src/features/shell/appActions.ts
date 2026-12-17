// The app's action list: one source for the menu bar, the keys and the ⌘K
// palette (see commands.ts). Built from what App knows on each render.
import type { View } from "../session/session";
import type { Panel } from "../panels/panels";
import type { ThemeSetting } from "../settings/theme";
import { AGENT_DEMO } from "../panels/flags";
import { focusFind, useCommands, type Action } from "./commands";

export interface AppActionContext {
  view: View;
  viewLabel: Record<View, string>;
  /** Views reached with ⌘1–9, in that order. */
  order: View[];
  /** null: the view can be shown; otherwise why not. */
  canShow(v: View): string | null;
  goTo(v: View): void;
  goAndClick(v: View, action: string, fallback: string): void;
  storeReady: boolean;
  hasInvestigation: boolean;
  sampleCanOpen: boolean;
  inWorkspace: boolean;
  unread: number;
  sidebarHidden: boolean;
  zoom: { zoom: number; step(dir: -1 | 0 | 1): void };
  theme: ThemeSetting;
  openPalette(): void;
  setNotice(text: string | null): void;
  onCreate(): Promise<unknown>;
  onOpenRepository(): Promise<unknown>;
  onOpenSample(): Promise<unknown>;
  showWelcome(): void;
  openPanel(p: Panel): void;
  toggleSidebar(): void;
  setTheme(t: ThemeSetting): void;
  openGuide(): void;
  openDiagnostics(): void;
}

/** Registers the app's actions (menu bar, keys) for this render and returns them (⌘K palette). */
export function useAppActions(ctx: AppActionContext): Action[] {
  const actions = buildAppActions(ctx);
  useCommands(actions);
  return actions;
}

export function buildAppActions(ctx: AppActionContext): Action[] {
  const {
    view,
    viewLabel: VIEW_LABEL,
    order: ORDER,
    canShow,
    goTo,
    goAndClick,
    storeReady,
    hasInvestigation,
    sampleCanOpen,
    inWorkspace,
    unread,
    sidebarHidden,
    zoom,
    theme,
    openPalette,
    setNotice,
    onCreate,
    onOpenRepository,
    onOpenSample,
    showWelcome,
    openPanel,
    toggleSidebar,
    setTheme,
    openGuide,
    openDiagnostics,
  } = ctx;
  return [
  {
    id: "palette",
    label: "Show all actions",
    group: "Find",
    key: "k",
    enabled: true,
    run: () => openPalette()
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
    enabled: hasInvestigation && storeReady,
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
    enabled: hasInvestigation && storeReady,
    disabledReason: "open an investigation first",
    run: () => goTo("export")
  },
  {
    id: "open_sample",
    label: "Open sample investigation",
    group: "File",
    enabled: sampleCanOpen,
    run: () => void onOpenSample()
  },
  {
    id: "show_welcome",
    label: "Show the welcome window",
    group: "File",
    enabled: inWorkspace,
    disabledReason: "it is open",
    run: () => showWelcome()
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
    run: () => openPalette()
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
    run: () => openDiagnostics()
  }
  ];
}
