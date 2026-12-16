// Line icons from Neat Icons Free (rounded stroke, see `neat-icons.ts` for the
// licence), bundled with the app — never loaded from a CDN. Decorative: the
// label next to each one names the action, so they are hidden from VoiceOver.
import { createElement } from "react";
import { NEAT, type NeatName } from "./neat-icons";

const ICONS = {
  compare: "files",
  runs: "list",
  notes: "sticky-note",
  git: "git-branch",
  review: "check-circle",
  guide: "book-open",
  good: "check",
  "needs-change": "flag",
  live: "activity",
  http: "globe",
  db: "database",
  retest: "clipboard",
  export: "upload",
  search: "search",
  folder: "folder",
  "folder-open": "folder-open",
  plus: "plus",
  pen: "edit",
  import: "download",
  system: "monitor",
  light: "sun",
  dark: "moon",
  "panel-left-open": "layout-sidebar",
  "panel-left-close": "layout-sidebar",
  settings: "settings",
  notifications: "notification",
  agent: "bot",
  close: "close",
  send: "arrow-up"
} satisfies Record<string, NeatName>;

export type IconName = keyof typeof ICONS;

export function Icon({
  name,
  className,
  size = 16
}: {
  name: IconName;
  className?: string;
  size?: number;
}) {
  return (
    <svg
      className={className ? `icon ${className}` : "icon"}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      focusable="false"
    >
      {NEAT[ICONS[name]].map(([tag, attrs], i) => createElement(tag, { key: i, ...attrs }))}
    </svg>
  );
}

/** Welcome mark: two runs share one line, then part ways at the first
 *  difference. Drawn once when the page opens (no motion if reduced). */
export function BranchMark() {
  return (
    <svg
      className="branch-mark"
      width="168"
      height="72"
      viewBox="0 0 168 72"
      fill="none"
      aria-hidden="true"
      focusable="false"
    >
      <path className="branch-mark-trunk" d="M8 36H76" />
      <path className="branch-mark-good" d="M76 36C96 36 100 18 120 18H160" />
      <path className="branch-mark-bad" d="M76 36C96 36 100 54 120 54H160" />
      <circle className="branch-mark-fork" cx="76" cy="36" r="5" />
      <circle className="branch-mark-end good" cx="160" cy="18" r="3.5" />
      <circle className="branch-mark-end bad" cx="160" cy="54" r="3.5" />
    </svg>
  );
}
