import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { LiquidBackdrop } from "./features/shell/LiquidBackdrop";
import { smokeMode } from "./ipc/contract";
import { applyTheme, readTheme } from "./features/settings/theme";
import { startMaterial } from "./features/settings/material";
import "./styles.css";
import "./ui/glass.css";
// Inter (variable) and JetBrains Mono, Latin / Latin Extended / Vietnamese only: see ui/fonts.css
import "./ui/fonts.css";
import "@fontsource/jetbrains-mono/latin-400.css";
import "@fontsource/jetbrains-mono/latin-500.css";
import "@fontsource/jetbrains-mono/latin-600.css";
import "@fontsource/jetbrains-mono/latin-ext-400.css";
import "@fontsource/jetbrains-mono/latin-ext-500.css";
import "@fontsource/jetbrains-mono/latin-ext-600.css";
import "@fontsource/jetbrains-mono/vietnamese-400.css";
import "@fontsource/jetbrains-mono/vietnamese-500.css";
import "@fontsource/jetbrains-mono/vietnamese-600.css";

// The window's title bar is an overlay (tauri.conf.json): the top bar sits on
// the traffic lights' row and leaves room for them, except in full screen
// where macOS hides them. Not in the web preview (it opts in with ?titlebar=overlay).
const inApp = "__TAURI_INTERNALS__" in window && !("__BRANCHDESK_PREVIEW__" in window);
if (inApp && /Mac/.test(navigator.platform)) {
  const root = document.documentElement;
  const mark = () => {
    const fullScreen = window.outerWidth >= screen.width && window.outerHeight >= screen.height;
    root.dataset.titlebar = fullScreen ? "fullscreen" : "overlay";
  };
  // the window is transparent with the native sidebar material behind it (tauri.conf.json)
  root.dataset.material = "vibrancy";
  mark();
  window.addEventListener("resize", mark);
}

// key window or not: background windows show grey selection, as macOS apps do
const markWindow = () => {
  document.documentElement.dataset.window = document.hasFocus() ? "active" : "inactive";
};
window.addEventListener("focus", markWindow);
window.addEventListener("blur", markWindow);
markWindow();

// appearance before the first paint, so the window never flashes the other theme
applyTheme(readTheme());
// liquid glass, or opaque surfaces with Reduce Transparency
startMaterial();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <LiquidBackdrop />
    <App />
  </React.StrictMode>,
);

// The native smoke (test-harness builds only) is loaded only when Rust says a
// smoke run is on: a release build never downloads or parses it.
smokeMode().then(
  (on) => {
    if (on) void import("./smoke").then((m) => m.runSmokeIfRequested());
  },
  () => {}, // not inside Tauri (plain browser)
);
