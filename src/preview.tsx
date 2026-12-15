// Dev-only web preview: renders the real App in a browser with IPC answered
// from the golden contract files. NOT native verification — use `pnpm smoke`.
// Open http://localhost:1420/preview.html?theme=dark&open=1&jump=1
import sample from "../src-tauri/tests/golden/open_sample.v1.json";
import compare from "../src-tauri/tests/golden/compare_good_bad.v1.json";

const params = new URLSearchParams(location.search);
const answers: Record<string, unknown> = {
  app_version: { dto_version: 1, name: "Branch Desk", version: "0.1.0", tauri_version: "web preview", event_schema_version: 1 },
  open_sample: sample,
  compare_sample_runs: compare,
  smoke_mode: false,
};
// ?store=1: answer store commands from the in-memory fake the UI tests use
const store = params.has("store") ? new (await import("./test/fakeStore")).FakeStore() : null;
(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
  invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd in answers) return answers[cmd];
    const r = store?.handle(cmd, args);
    if (r?.handled) return r.value;
    throw { code: "preview", message: `${cmd} is not mocked in the web preview` };
  },
  transformCallback: () => 0,
};
(window as unknown as { __BRANCHDESK_PREVIEW__: boolean }).__BRANCHDESK_PREVIEW__ = true;
// ?titlebar=overlay: leave room for the traffic lights as the app does
if (params.get("titlebar") === "overlay") document.documentElement.dataset.titlebar = "overlay";
const theme = params.get("theme");
if (theme === "light" || theme === "dark") localStorage.setItem("branchdesk.theme", theme);

await import("./main");

function clickWhenReady(label: string, then?: () => void) {
  const t = setInterval(() => {
    const b = [...document.querySelectorAll<HTMLButtonElement>("button")].find((x) => x.textContent?.trim() === label && !x.disabled);
    if (b) {
      clearInterval(t);
      b.click();
      then?.();
    }
  }, 30);
}
if (params.has("open")) clickWhenReady("Open sample", () => params.has("jump") && clickWhenReady("Jump to first difference"));
