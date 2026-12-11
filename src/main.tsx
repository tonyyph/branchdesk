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

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);

void runSmokeIfRequested();
