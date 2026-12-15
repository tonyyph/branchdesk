import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { LiquidBackdrop } from "./features/shell/LiquidBackdrop";
import { runSmokeIfRequested } from "./smoke";
import { applyTheme, readTheme } from "./features/settings/theme";
import { startMaterial } from "./features/settings/material";
import "./styles.css";
import "./ui/glass.css";
// Inter, Space Grotesk, JetBrains Mono: bundled with the app (OFL; never from a CDN, see the CSP)
import "@fontsource/inter/400.css";
import "@fontsource/inter/500.css";
import "@fontsource/inter/600.css";
import "@fontsource/inter/700.css";
import "@fontsource/space-grotesk/500.css";
import "@fontsource/space-grotesk/600.css";
import "@fontsource/space-grotesk/700.css";
import "@fontsource/jetbrains-mono/400.css";
import "@fontsource/jetbrains-mono/500.css";
import "@fontsource/jetbrains-mono/600.css";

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

void runSmokeIfRequested();
