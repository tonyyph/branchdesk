import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import golden from "../src-tauri/tests/golden/open_sample.v1.json";

// Mock the Tauri IPC boundary with the same golden payload the Rust contract test checks.
const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const { default: App } = await import("./App");

const VERSION = { dto_version: 1, name: "Branchdesk", version: "0.1.0", tauri_version: "2.x", event_schema_version: 1 };

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

function clickOpenSample() {
  const [first] = screen.getAllByRole("button", { name: "Open sample" });
  if (!first) throw new Error("no Open sample button");
  fireEvent.click(first);
}

function routeIpc(overrides: Record<string, () => unknown> = {}) {
  invoke.mockImplementation(async (cmd: string, args?: unknown) => {
    if (overrides[cmd]) return overrides[cmd]();
    if (cmd === "app_version") return VERSION;
    if (cmd === "open_sample") {
      expect(args).toEqual({ sampleId: "foreground-duplicate-tx" });
      return golden;
    }
    throw new Error(`unexpected command ${cmd}`);
  });
}

describe("App", () => {
  it("shows the backend version in the status bar", async () => {
    routeIpc();
    render(<App />);
    expect(await screen.findByTestId("app-version")).toHaveProperty(
      "textContent",
      "Branchdesk 0.1.0 · Tauri 2.x · event schema v1",
    );
  });

  it("opens the sample and shows good/bad metadata plus variants", async () => {
    routeIpc();
    render(<App />);
    clickOpenSample();

    const good = await screen.findByRole("article", { name: "Good" });
    const bad = screen.getByRole("article", { name: "Bad" });
    expect(within(good).getByText("Baseline")).toBeTruthy();
    expect(within(bad).getByText("Candidate")).toBeTruthy();
    expect(within(good).getByText("backend.api (backend) 6 · mobile.android (mobile) 10")).toBeTruthy();
    expect(within(bad).getByText("Parsed cleanly")).toBeTruthy();

    const variants = screen.getByRole("table");
    expect(within(variants).getAllByRole("row")).toHaveLength(1 + 5);
    expect(within(variants).getByText(/1 parse error · line 7: invalid_json/)).toBeTruthy();
    expect(within(variants).getByText(/line 1: unsupported_version/)).toBeTruthy();
    expect(within(variants).getByText(/1 capture gap/)).toBeTruthy();
    const parallel = within(variants).getByRole("row", { name: /Bad · parallel refresh/ });
    expect(within(parallel).getByText("24")).toBeTruthy();
  });

  it("shows a recoverable error when the backend rejects the sample", async () => {
    routeIpc({ open_sample: () => Promise.reject({ code: "sample_broken", message: "manifest invalid" }) });
    render(<App />);
    clickOpenSample();
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("manifest invalid (sample_broken)");
    // retry still possible
    routeIpc();
    fireEvent.click(screen.getByRole("button", { name: "Open sample" }));
    await waitFor(() => expect(screen.getByRole("article", { name: "Good" })).toBeTruthy());
  });

  it("rejects an unknown DTO version instead of rendering it", async () => {
    routeIpc({ open_sample: () => ({ ...golden, dto_version: 2 }) });
    render(<App />);
    clickOpenSample();
    expect((await screen.findByRole("alert")).textContent).toContain("Unsupported DTO version 2");
  });
});
