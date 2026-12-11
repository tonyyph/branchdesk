import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { runSmokeIfRequested } from "./smoke";
// Be Vietnam Pro, bundled with the app (OFL; never from a CDN, see the CSP)
import "@fontsource/be-vietnam-pro/400.css";
import "@fontsource/be-vietnam-pro/500.css";
import "@fontsource/be-vietnam-pro/600.css";
import "@fontsource/be-vietnam-pro/700.css";
import "./styles.css";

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

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);

void runSmokeIfRequested();
