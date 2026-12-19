import { GetStartedPill } from "../guide/GuideView";
import { InvestigationNav } from "../investigations/InvestigationNav";
import type { NavBadge } from "../investigations/InvestigationNav";
import type { View } from "../session/session";
import type { Investigation, Workspace } from "../../ipc/contract";
import { Icon } from "../../ui/icons";
import { PathText } from "../../ui/PathText";
import appIcon from "../../assets/branchdesk-icon.png";

/** The app's store as the shell sees it. */
export type StoreState =
  | { status: "loading" }
  | { status: "ready"; workspace: Workspace; investigations: Investigation[] }
  | { status: "unavailable"; message: string };

export interface SidebarProps {
  hidden: boolean;
  store: StoreState;
  currentId: string | null;
  /** The view shown in the nav as current (null while a panel is open). */
  currentView: View | null;
  view: View;
  /** The sample is loaded (Compare and Runs work without a store). */
  sampleReady: boolean;
  invError: string | null;
  renamingId: string | null;
  onRenamingChange(id: string | null): void;
  onOpen(id: string): void;
  onCreate(): void;
  onRename(id: string, title: string): Promise<string | null>;
  onView(v: View): void;
  onOpenRepository(): void;
  onOpenGuide(): void;
  badges: Partial<Record<View, NavBadge>>;
}

/** The sidebar: repository, investigations and their views, Get started. */
export function Sidebar({
  hidden: sidebarHidden,
  store,
  currentId,
  currentView,
  view,
  sampleReady: ready,
  invError,
  renamingId,
  onRenamingChange,
  onOpen,
  onCreate,
  onRename,
  onView,
  onOpenRepository,
  onOpenGuide,
  badges
}: SidebarProps) {
  return (
    <aside
      className="sidebar"
      id="sidebar"
      aria-label="Workspace"
      inert={sidebarHidden}
      aria-hidden={sidebarHidden || undefined}
    >
      <div className="wordmark">
        <img src={appIcon} alt="" width={24} height={24} />
        <span>Branch Desk</span>
      </div>
      <nav className="nav" aria-label="Investigation">
        <section
          className="nav-block repo-card"
          aria-labelledby="nav-workspace"
        >
          <span className="repo-card-icon" aria-hidden="true">
            <Icon name="folder" />
          </span>
          <div className="repo-card-body">
            <h2 className="nav-title" id="nav-workspace">
              Repository
            </h2>
            {store.status === "ready" &&
              (store.workspace.root_path ? (
                <p className="nav-context">
                  <span className="nav-repo-name">
                    {store.workspace.root_path
                      .split("/")
                      .filter(Boolean)
                      .pop()}
                  </span>
                  <PathText
                    className="nav-repo"
                    path={store.workspace.root_path}
                  />
                </p>
              ) : (
                <p className="nav-context nav-row">
                  <span className="muted">None open</span>
                  <button
                    type="button"
                    className="btn-link small nav-link"
                    onClick={onOpenRepository}
                  >
                    Open…
                  </button>
                </p>
              ))}
            {store.status === "loading" && (
              <p className="nav-empty">Opening…</p>
            )}
          </div>
        </section>
        {store.status === "unavailable" && (
          <p className="nav-warning" role="alert">
            <span aria-hidden="true">⚠ </span>Notes and investigations are
            unavailable. {store.message}
          </p>
        )}
        {store.status === "ready" && (
          <InvestigationNav
            investigations={store.investigations}
            currentId={currentId}
            view={currentView}
            renamingId={renamingId}
            onRenamingChange={onRenamingChange}
            onOpen={onOpen}
            onCreate={onCreate}
            onRename={onRename}
            onView={onView}
            badges={badges}
          />
        )}
        {store.status === "unavailable" && ready && (
          <div className="view-nav" role="group" aria-label="Views">
            {(["compare", "runs"] as const).map((v) => (
              <button
                key={v}
                type="button"
                className="nav-item"
                aria-current={view === v ? "page" : undefined}
                onClick={() => onView(v)}
              >
                <span className="nav-label">
                  {v === "compare" ? "Compare" : "Runs"}
                </span>
              </button>
            ))}
          </div>
        )}
        {invError && (
          <p className="nav-warning" role="alert">
            {invError}
          </p>
        )}
        <GetStartedPill onOpen={onOpenGuide} />
      </nav>
    </aside>
  );
}
