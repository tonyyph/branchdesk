import { describe, expect, it } from "vitest";
import { buildAppActions, type AppActionContext } from "./appActions";
import type { View } from "../session/session";

const order: View[] = ["compare", "notes", "live"];
const ctx = (over: Partial<AppActionContext> = {}): AppActionContext => ({
  view: "compare",
  viewLabel: new Proxy({} as Record<View, string>, { get: (_t, k) => String(k) }),
  order,
  canShow: () => null,
  goTo: () => {},
  goAndClick: () => {},
  storeReady: true,
  hasInvestigation: true,
  sampleCanOpen: true,
  inWorkspace: true,
  unread: 0,
  sidebarHidden: false,
  zoom: { zoom: 1, step: () => {} },
  theme: "system",
  openPalette: () => {},
  setNotice: () => {},
  onCreate: async () => {},
  onOpenRepository: async () => {},
  onOpenSample: async () => {},
  showWelcome: () => {},
  openPanel: () => {},
  toggleSidebar: () => {},
  setTheme: () => {},
  openGuide: () => {},
  openDiagnostics: () => {},
  ...over,
});

describe("app actions", () => {
  it("have unique ids and no two share a shortcut", () => {
    const a = buildAppActions(ctx());
    expect(new Set(a.map((x) => x.id)).size).toBe(a.length);
    const keys = a.filter((x) => x.key).map((x) => `${x.shift ? "⇧" : ""}${x.key}`);
    expect(new Set(keys).size).toBe(keys.length);
  });

  it("explain why file actions are off without the store or an investigation", () => {
    const a = buildAppActions(ctx({ storeReady: false, hasInvestigation: false }));
    const exp = a.find((x) => x.id === "export_markdown");
    expect(exp?.enabled).toBe(false);
    expect(exp?.disabledReason).toBe("open an investigation first");
    expect(a.find((x) => x.id === "new_investigation")?.enabled).toBe(false);
  });
});
