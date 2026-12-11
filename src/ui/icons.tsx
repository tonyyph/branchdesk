// 16 px line icons, drawn in currentColor. Decorative: the label next to
// each one names the action, so they are hidden from VoiceOver.
import type { ReactNode } from "react";

const PATHS: Record<string, ReactNode> = {
  // two runs that agree, then part ways
  compare: (
    <>
      <path d="M4 2.5v4.5c0 2 1.2 3 3 3.5l2 .5c1.8.5 3 1.5 3 3.5" />
      <path d="M4 7v6.5" />
      <circle cx="4" cy="7" r="1.25" fill="currentColor" stroke="none" />
    </>
  ),
  runs: (
    <>
      <rect x="2.5" y="3" width="11" height="3.5" rx="1" />
      <rect x="2.5" y="9.5" width="11" height="3.5" rx="1" />
    </>
  ),
  notes: (
    <>
      <path d="M4 2.5h6l2.5 2.5v8.5H4z" />
      <path d="M6.5 7.5h4M6.5 10h3" />
    </>
  ),
  git: (
    <>
      <circle cx="5" cy="4" r="1.5" />
      <circle cx="5" cy="12" r="1.5" />
      <circle cx="11" cy="6" r="1.5" />
      <path d="M5 5.5v5M11 7.5c0 2-1.5 3-4.5 3.5" />
    </>
  ),
  live: (
    <>
      <path d="M1.5 8h2.5l1.5-4 3 8 1.5-4h4.5" />
    </>
  ),
  http: (
    <>
      <circle cx="8" cy="8" r="5.5" />
      <path d="M2.5 8h11M8 2.5c1.6 1.6 2.3 3.4 2.3 5.5S9.6 11.9 8 13.5M8 2.5C6.4 4.1 5.7 5.9 5.7 8s.7 3.9 2.3 5.5" />
    </>
  ),
  db: (
    <>
      <ellipse cx="8" cy="4" rx="5" ry="1.8" />
      <path d="M3 4v8c0 1 2.2 1.8 5 1.8s5-.8 5-1.8V4M3 8c0 1 2.2 1.8 5 1.8S13 9 13 8" />
    </>
  ),
  retest: (
    <>
      <path d="M13 8a5 5 0 1 1-1.5-3.6" />
      <path d="M13 2.5v2.5h-2.5" />
      <path d="M6 8.2l1.5 1.5 2.7-3" />
    </>
  ),
  export: (
    <>
      <path d="M8 2.5v7.5M5 5.5l3-3 3 3" />
      <path d="M3 9.5v3a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1v-3" />
    </>
  ),
  command: (
    <>
      <path d="M6 6V4.5A1.5 1.5 0 1 0 4.5 6H6zm0 0h4m-4 0v4m4-4V4.5A1.5 1.5 0 1 1 11.5 6H10zm0 0v4m0 0h1.5A1.5 1.5 0 1 1 10 11.5V10zm0 0H6m0 0v1.5A1.5 1.5 0 1 1 4.5 10H6z" />
    </>
  ),
  search: (
    <>
      <circle cx="7" cy="7" r="4.25" />
      <path d="M10.2 10.2l3.3 3.3" />
    </>
  ),
  folder: <path d="M2 4.5a1 1 0 0 1 1-1h3l1.5 1.5H13a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z" />,
  plus: <path d="M8 3.5v9M3.5 8h9" />,
  pen: (
    <>
      <path d="M10.5 3l2.5 2.5-7 7H3.5V10z" />
      <path d="M9 4.5l2.5 2.5" />
    </>
  ),
  system: (
    <>
      <rect x="2" y="3" width="12" height="8.5" rx="1.25" />
      <path d="M6 13.5h4M8 11.5v2" />
    </>
  ),
  light: (
    <>
      <circle cx="8" cy="8" r="2.75" />
      <path d="M8 1.75v1.5M8 12.75v1.5M1.75 8h1.5M12.75 8h1.5M3.6 3.6l1 1M11.4 11.4l1 1M3.6 12.4l1-1M11.4 4.6l1-1" />
    </>
  ),
  dark: <path d="M13 9.8A5.5 5.5 0 0 1 6.2 3a5.5 5.5 0 1 0 6.8 6.8z" />,
  sidebar: (
    <>
      <rect x="2" y="3" width="12" height="10" rx="2" />
      <path d="M6.5 3v10" />
    </>
  ),
};

export type IconName = keyof typeof PATHS;

export function Icon({ name, className }: { name: IconName; className?: string }) {
  return (
    <svg
      className={className}
      width="16"
      height="16"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {PATHS[name]}
    </svg>
  );
}

/** Welcome mark: two runs share one line, then part ways at the first
 *  difference. Drawn once when the page opens (no motion if reduced). */
export function BranchMark() {
  return (
    <svg className="branch-mark" width="168" height="72" viewBox="0 0 168 72" fill="none" aria-hidden="true" focusable="false">
      <path className="branch-mark-trunk" d="M8 36H76" />
      <path className="branch-mark-good" d="M76 36C96 36 100 18 120 18H160" />
      <path className="branch-mark-bad" d="M76 36C96 36 100 54 120 54H160" />
      <circle className="branch-mark-fork" cx="76" cy="36" r="5" />
      <circle className="branch-mark-end good" cx="160" cy="18" r="3.5" />
      <circle className="branch-mark-end bad" cx="160" cy="54" r="3.5" />
    </svg>
  );
}
