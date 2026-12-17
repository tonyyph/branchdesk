// A release build has no Agent chat: the example page (no agent behind it) must
// not be reachable from the top bar, the ⌘K palette, a menu id or an old session.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import sampleGolden from "../src-tauri/tests/golden/open_sample.v1.json";
import compareGolden from "../src-tauri/tests/golden/compare_good_bad.v1.json";
import { FakeStore } from "./test/fakeStore";
import { agentDemoEnabled } from "./features/panels/flags";

// what `vite build` (production) resolves the switch to
vi.mock("./features/panels/flags", async (orig) => ({
  ...(await orig<typeof import("./features/panels/flags")>()),
  AGENT_DEMO: false,
}));

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const menuHandlers = new Set<(e: { payload: string }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, h: (e: { payload: string }) => void) => {
    if (name === "branchdesk://menu") menuHandlers.add(h);
    return Promise.resolve(() => menuHandlers.delete(h));
  },
}));

const { default: App } = await import("./App");

const VERSION = { dto_version: 1, name: "Branch Desk", version: "0.1.0", tauri_version: "2.x", event_schema_version: 1 };
let store = new FakeStore();

function routeIpc() {
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === "app_version") return VERSION;
    if (cmd === "open_sample") return sampleGolden;
    if (cmd === "compare_sample_runs") return compareGolden;
    const r = store.handle(cmd, args);
    if (r.handled) return r.value;
    throw new Error(`unexpected command ${cmd}`);
  });
}

beforeEach(() => {
  localStorage.clear();
  store = new FakeStore();
});
afterEach(() => {
  cleanup();
  invoke.mockReset();
  menuHandlers.clear();
});

async function openSampleToCompare() {
  routeIpc();
  render(<App />);
  const [button] = await screen.findAllByRole("button", { name: "Open sample" });
  if (!button) throw new Error("no Open sample button");
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(button);
  return screen.findByRole("listbox");
}

describe("Agent chat in a release build", () => {
  it("the switch is on only in dev or with the explicit build variable", () => {
    expect(agentDemoEnabled({ DEV: false })).toBe(false);
    expect(agentDemoEnabled({ DEV: false, VITE_BRANCHDESK_AGENT_DEMO: "0" })).toBe(false);
    expect(agentDemoEnabled({ DEV: false, VITE_BRANCHDESK_AGENT_DEMO: "1" })).toBe(true);
    expect(agentDemoEnabled({ DEV: true })).toBe(true);
  });

  it("has no top bar button, palette action or menu route", async () => {
    await openSampleToCompare();
    const pages = screen.getByRole("group", { name: "Pages" });
    expect(within(pages).queryByRole("button", { name: /Agent/ })).toBeNull();
    expect(within(pages).getByRole("button", { name: "Settings" })).toBeTruthy();
    // ⌘K palette: nothing named agent
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: true, bubbles: true }));
    });
    const box = await screen.findByRole("combobox", { name: "Find an action" });
    fireEvent.change(box, { target: { value: "agent" } });
    const list = screen.getByRole("listbox", { name: "Actions" });
    expect(within(list).queryAllByRole("option")).toHaveLength(0);
    fireEvent.keyDown(box, { key: "Escape" });
    // a menu id from an older build is ignored: the compare view stays
    act(() => {
      for (const h of menuHandlers) h({ payload: "open_agent" });
    });
    expect(screen.queryByRole("textbox", { name: "Message to the agent" })).toBeNull();
    expect(screen.queryByText("Not connected")).toBeNull();
    expect(screen.getAllByRole("option").length).toBeGreaterThan(0);
  });
});
