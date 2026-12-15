// Line illustrations for empty pages. Drawn with theme colours (CSS classes
// in styles.css, "Empty-state art"), decorative only: the heading and text
// next to each one say what the page is for. Motion is gentle and stops
// entirely with Reduce Motion.
import { useId, type JSX } from "react";

export type ArtName = "runs" | "notes" | "git" | "live" | "http" | "db" | "retest" | "inbox" | "chat";

// A soft glow drawn as a radial gradient: CSS `filter: blur()` on an element
// inside an SVG works in Chromium but WebKit ignores it (a hard-edged oval).
function Halo() {
  const id = `halo-${useId().replace(/:/g, "")}`;
  return (
    <>
      <defs>
        <radialGradient id={id}>
          <stop offset="0%" className="art-halo-stop" stopOpacity="0.14" />
          <stop offset="55%" className="art-halo-stop" stopOpacity="0.07" />
          <stop offset="100%" className="art-halo-stop" stopOpacity="0" />
        </radialGradient>
      </defs>
      <ellipse className="art-halo" cx="100" cy="70" rx="96" ry="66" fill={`url(#${id})`} />
    </>
  );
}

const ART: Record<ArtName, () => JSX.Element> = {
  // two recordings, side by side, and a place for the next one
  runs: () => (
    <>
      <Halo />
      <g className="art-card art-rise" style={{ animationDelay: "0ms" }}>
        <rect x="34" y="34" width="132" height="28" rx="7" />
      </g>
      <g className="art-card art-rise" style={{ animationDelay: "90ms" }}>
        <rect x="34" y="72" width="132" height="28" rx="7" />
      </g>
      {[0, 1, 2, 3, 4].map((i) => (
        <circle key={`a${i}`} className="art-dot art-good art-pop" cx={52 + i * 22} cy="48" r="4" style={{ animationDelay: `${200 + i * 60}ms` }} />
      ))}
      {[0, 1, 2, 3].map((i) => (
        <circle
          key={`b${i}`}
          className={`art-dot art-pop ${i < 3 ? "art-good" : "art-bad"}`}
          cx={52 + i * 22}
          cy="86"
          r="4"
          style={{ animationDelay: `${260 + i * 60}ms` }}
        />
      ))}
      <path className="art-line art-draw" pathLength={1} d="M52 48H140M52 86H118" />
      <circle className="art-plus-ring art-breathe" cx="140" cy="86" r="8" />
      <path className="art-accent-line" d="M140 82.5v7M136.5 86h7" />
    </>
  ),
  // a note card with a pin dropping onto it
  notes: () => (
    <>
      <Halo />
      <g className="art-card art-rise" style={{ transform: "rotate(-4deg)", transformOrigin: "88px 76px" }}>
        <rect x="46" y="38" width="84" height="70" rx="8" />
      </g>
      <g className="art-card art-rise" style={{ animationDelay: "80ms" }}>
        <rect x="70" y="30" width="86" height="78" rx="8" />
      </g>
      <path className="art-line art-draw" pathLength={1} d="M84 58H140M84 70H132M84 82H120M84 94H128" style={{ animationDelay: "260ms" }} />
      <g className="art-pin">
        <circle className="art-accent-fill" cx="148" cy="32" r="7" />
        <path className="art-accent-line" d="M148 39v10" />
      </g>
    </>
  ),
  // main, a branch leaving it, and a link to the run
  git: () => (
    <>
      <Halo />
      <path className="art-line art-draw" pathLength={1} d="M30 82H170" />
      <path className="art-accent-line art-draw" pathLength={1} d="M70 82C92 82 96 46 118 46H150" style={{ animationDelay: "300ms" }} />
      {[30, 70, 110, 150].map((x, i) => (
        <circle key={x} className="art-node art-pop" cx={x === 30 ? 40 : x} cy="82" r="6" style={{ animationDelay: `${120 + i * 90}ms` }} />
      ))}
      <circle className="art-node art-node-accent art-pop" cx="118" cy="46" r="6" style={{ animationDelay: "700ms" }} />
      <circle className="art-node art-node-accent art-pop" cx="150" cy="46" r="6" style={{ animationDelay: "800ms" }} />
      <g className="art-card art-rise" style={{ animationDelay: "500ms" }}>
        <rect x="122" y="96" width="52" height="22" rx="6" />
      </g>
      <path className="art-line" d="M131 107h22" />
    </>
  ),
  // a source panel with lines streaming in and a live dot
  live: () => (
    <>
      <Halo />
      <g className="art-card art-rise">
        <rect x="38" y="26" width="124" height="90" rx="9" />
      </g>
      <path className="art-line" d="M38 42H162" />
      <circle className="art-live-dot" cx="50" cy="34" r="3" />
      <clipPath id="art-live-clip">
        <rect x="40" y="44" width="120" height="70" />
      </clipPath>
      <g clipPath="url(#art-live-clip)">
        <g className="art-stream">
          {[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11].map((i) => (
            <path
              key={i}
              className={i % 5 === 3 ? "art-accent-line" : "art-line"}
              d={`M52 ${54 + i * 12}H${70 + ((i * 37) % 70)}`}
            />
          ))}
        </g>
      </g>
    </>
  ),
  // one request out, one response back
  http: () => (
    <>
      <Halo />
      <g className="art-card art-rise">
        <rect x="24" y="46" width="58" height="48" rx="8" />
      </g>
      <g className="art-card art-rise" style={{ animationDelay: "90ms" }}>
        <rect x="118" y="46" width="58" height="48" rx="8" />
      </g>
      <path className="art-line" d="M34 60h22M34 70h34M34 80h16M128 60h30M128 70h20M128 80h36" />
      <path className="art-dash" d="M86 62H114M114 80H86" />
      <circle className="art-accent-fill art-travel-out" cx="86" cy="62" r="3.5" />
      <circle className="art-good-fill art-travel-back" cx="114" cy="80" r="3.5" />
    </>
  ),
  // a database and the rows a query reads from it
  db: () => (
    <>
      <Halo />
      <g className="art-card art-rise">
        <path d="M34 40c0-6 14-10 30-10s30 4 30 10v52c0 6-14 10-30 10s-30-4-30-10z" />
      </g>
      <path className="art-line" d="M34 40c0 6 14 10 30 10s30-4 30-10M34 66c0 6 14 10 30 10s30-4 30-10" />
      <g className="art-card art-rise" style={{ animationDelay: "120ms" }}>
        <rect x="98" y="38" width="76" height="66" rx="8" />
      </g>
      <path className="art-line" d="M98 54H174M98 70H174M98 86H174M124 38V104" />
      <rect className="art-row-scan" x="99" y="55" width="74" height="15" />
    </>
  ),
  // a checklist whose checks are ticked one by one
  retest: () => (
    <>
      <Halo />
      <g className="art-card art-rise">
        <rect x="46" y="24" width="108" height="94" rx="9" />
      </g>
      {[0, 1, 2].map((i) => (
        <g key={i}>
          <rect className="art-box" x="60" y={40 + i * 24} width="14" height="14" rx="4" />
          <path className="art-line" d={`M84 ${47 + i * 24}H${138 - i * 12}`} />
          <path
            className={`art-check art-draw ${i === 2 ? "art-check-wait" : ""}`}
            pathLength={1}
            d={`M63.5 ${47 + i * 24}l2.6 2.6 4.6-5.2`}
            style={{ animationDelay: `${350 + i * 260}ms` }}
          />
        </g>
      ))}
    </>
  ),
  // a quiet bell over an empty tray
  inbox: () => (
    <>
      <Halo />
      <g className="art-card art-rise">
        <rect x="46" y="74" width="108" height="34" rx="8" />
      </g>
      <path className="art-line art-draw" pathLength={1} d="M46 92h28l6 8h40l6-8h28" />
      <path className="art-accent-line art-breathe" d="M100 30c-13 0-21 9-21 22v10l-6 8h54l-6-8V52c0-13-8-22-21-22zM94 74a6 6 0 0 0 12 0" />
    </>
  ),
  // two speech bubbles, one still being written
  chat: () => (
    <>
      <Halo />
      <g className="art-card art-rise" style={{ animationDelay: "0ms" }}>
        <rect x="36" y="34" width="92" height="32" rx="10" />
      </g>
      <g className="art-card art-rise" style={{ animationDelay: "110ms" }}>
        <rect x="72" y="76" width="92" height="32" rx="10" />
      </g>
      <path className="art-line art-draw" pathLength={1} d="M50 46h56M50 55h36" />
      {[0, 1, 2].map((i) => (
        <circle key={i} className="art-dot art-good art-pop" cx={104 + i * 14} cy="92" r="3.5" style={{ animationDelay: `${260 + i * 90}ms` }} />
      ))}
    </>
  ),
};

/** Illustration for an empty page; `small` for an empty pane inside a page. */
export function EmptyArt({ name, small = false }: { name: ArtName; small?: boolean }) {
  const Art = ART[name];
  return (
    <svg
      className={`empty-art${small ? " empty-art-small" : ""}`}
      width={small ? 150 : 200}
      height={small ? 105 : 140}
      viewBox="0 0 200 140"
      fill="none"
      aria-hidden="true"
      focusable="false"
    >
      <Art />
    </svg>
  );
}
