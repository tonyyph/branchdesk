import type { Investigation } from "../../ipc/contract";
import { EmptyArt } from "../../ui/illustrations";
import { WordRoll } from "../motion/WordRoll";
import { WeightWave } from "../motion/WeightWave";
import { Icon, type IconName } from "../../ui/icons";
import appIcon from "../../assets/branchdesk-icon.png";

export interface LauncherProps {
  version: string | null;
  repoPath: string | null;
  investigations: Investigation[];
  /** The investigation open when Branch Desk last closed: reopened where it was left. */
  lastId: string | null;
  /** Store unavailable, or opening failed: shown, never hidden. */
  problem: string | null;
  busy: boolean;
  onOpenSample(): void;
  onOpenRepository(): void;
  onNew(): void;
  onOpen(id: string): void;
  /** The workspace with the Get started checklist. */
  onTour(): void;
}

const when = (ms: number) => {
  const d = new Date(ms);
  const today = new Date();
  return d.toDateString() === today.toDateString()
    ? `Today, ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`
    : d.toLocaleDateString([], {
        day: "numeric",
        month: "short",
        year: d.getFullYear() === today.getFullYear() ? undefined : "numeric"
      });
};

function Action({
  icon,
  label,
  hint,
  disabled,
  onClick
}: {
  icon: IconName;
  label: string;
  hint: string;
  disabled?: boolean;
  onClick(): void;
}) {
  // the hint sits inside the row (one hover and click target) but is not part of the button's name
  return (
    <li>
      <button
        type="button"
        className="launcher-action"
        disabled={disabled}
        aria-labelledby={`label-${icon}`}
        aria-describedby={`hint-${icon}`}
        onClick={onClick}
      >
        <span className="launcher-action-icon" aria-hidden="true">
          <Icon name={icon} size={18} />
        </span>
        <span className="launcher-action-label" id={`label-${icon}`}>
          {label}
        </span>
        <span className="launcher-action-hint" id={`hint-${icon}`}>
          {hint}
        </span>
      </button>
    </li>
  );
}

/** What a run can come from: rolled in the empty recent list. */
const SOURCES = [
  "Android",
  "iOS Simulator",
  "your backend",
  "HTTP calls",
  "PostgreSQL",
  "SQLite"
] as const;

/** The small window shown at launch: pick a repository or an investigation, then the workspace opens full size. */
export function Launcher(p: LauncherProps) {
  // the last one first, then by when they were opened
  const recent = [...p.investigations]
    .sort((a, b) =>
      a.id === p.lastId ? -1 : b.id === p.lastId ? 1 : b.opened_at - a.opened_at
    )
    .slice(0, 8);
  const repoName = p.repoPath?.split("/").filter(Boolean).pop() ?? null;
  return (
    <div className="launcher" data-tauri-drag-region>
      <section
        className="launcher-start"
        aria-labelledby="launcher-title"
        data-tauri-drag-region
      >
        <div className="launcher-hero" data-tauri-drag-region>
          <img
            className="launcher-icon"
            src={appIcon}
            alt=""
            width={64}
            height={64}
          />
          <h1 id="launcher-title">
            <WeightWave text="Branch Desk" />
          </h1>

          <p className="launcher-version muted">
            {p.version ? `Version ${p.version}` : " "}
          </p>
        </div>
        <ul className="launcher-actions">
          <Action
            icon="plus"
            label="New investigation"
            hint="An empty case to record runs into"
            disabled={p.busy}
            onClick={p.onNew}
          />
          <Action
            icon="folder-open"
            label="Open repository…"
            hint={
              repoName
                ? `Now ${repoName}`
                : "Runs record its branch and changes"
            }
            disabled={p.busy}
            onClick={p.onOpenRepository}
          />
          <Action
            icon="compare"
            label="Open sample"
            hint="A good run against a bad one"
            disabled={p.busy}
            onClick={p.onOpenSample}
          />
          <Action
            icon="guide"
            label="Take the tour"
            hint="Five steps, about five minutes"
            disabled={p.busy}
            onClick={p.onTour}
          />
        </ul>
      </section>
      <section
        className="launcher-recent"
        aria-labelledby="launcher-recent-title"
      >
        <h2 id="launcher-recent-title">Recent investigations</h2>
        {p.problem && (
          <p className="launcher-problem" role="alert">
            {p.problem}
          </p>
        )}
        {recent.length === 0 ? (
          <div className="launcher-empty">
            <EmptyArt name="runs" small />
            <WordRoll
              className="launcher-roll"
              lead="Compare runs from"
              words={SOURCES}
            />
            <p className="muted">
              Nothing yet. Start an investigation or open the sample to see how
              two runs compare.
            </p>
          </div>
        ) : (
          <ul className="launcher-list">
            {recent.map((i) => (
              <li key={i.id}>
                <button
                  type="button"
                  className="launcher-item"
                  data-last={i.id === p.lastId || undefined}
                  disabled={p.busy}
                  onClick={() => p.onOpen(i.id)}
                >
                  <span className="launcher-item-icon" aria-hidden="true">
                    <Icon name={i.origin ? "compare" : "notes"} />
                  </span>
                  <span className="launcher-item-text">
                    <span className="launcher-item-title">{i.title}</span>
                    <span className="launcher-item-meta">
                      {i.id === p.lastId
                        ? `Last open · ${when(i.opened_at)}`
                        : when(i.opened_at)}
                    </span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
