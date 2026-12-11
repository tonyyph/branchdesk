import { EmptyArt } from "../../ui/illustrations";
import type { NoticeEntry } from "./panels";

const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });

/** The status-bar messages of this launch, newest first. Nothing is stored. */
export function NotificationsView({ entries, onClear }: { entries: NoticeEntry[]; onClear(): void }) {
  return (
    <div className="page panel-page notifications-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Notifications</h1>
        {entries.length > 0 && (
          <button type="button" className="btn-secondary toolbar-end" onClick={onClear}>
            Clear all
          </button>
        )}
      </header>
      <div className="panel-body">
        {entries.length === 0 ? (
          <div className="empty">
            <EmptyArt name="inbox" />
            <h2>Nothing new</h2>
            <p className="muted">
              Messages from this session show up here: a repository opened, an action that could not run, an export saved. They are
              kept until you quit and never written to disk.
            </p>
          </div>
        ) : (
          <ol className="notice-list" aria-label="Notifications, newest first">
            {entries.map((e) => (
              <li key={e.id} className="notice-item">
                <span className="notice-dot" aria-hidden="true" />
                <span className="notice-text">{e.text}</span>
                <time className="muted small mono" dateTime={new Date(e.at).toISOString()}>
                  {time(e.at)}
                </time>
              </li>
            ))}
          </ol>
        )}
      </div>
    </div>
  );
}
