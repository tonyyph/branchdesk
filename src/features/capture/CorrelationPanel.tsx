import { useState } from "react";
import { isCommandError, pinManualLink } from "../../ipc/contract";
import type { Correlation, HttpExchange, LineRef, LiveItem, Note, PinDto, SourceLines } from "../../ipc/contract";
import { NoteEditor } from "../notes/NoteEditor";

interface Props {
  investigationId: string;
  correlation: Correlation;
  /** The line the search started from (for links by hand). */
  anchor: LineRef | null;
  onClose(): void;
  onPinned(p: PinDto): void;
  onNoteSaved(n: Note): void;
}

const SIDE_LABEL = { mobile: "Mobile", backend: "Backend", other: "Other source" } as const;

function clock(ms: number): string {
  const d = new Date(ms);
  return `${d.toLocaleTimeString("en-GB", { hour12: false })}.${String(d.getMilliseconds()).padStart(3, "0")}`;
}

function message(e: unknown): string {
  if (isCommandError(e)) return e.message;
  return e instanceof Error ? e.message : String(e);
}

function Line({ item }: { item: LiveItem }) {
  return (
    <li className="corr-line">
      <span className="mono muted">{clock(item.at_ms)}</span>
      {item.log && <span className="live-tag mono">{item.log.tag}</span>}
      {item.stream === "stderr" && <span className="live-flag">stderr</span>}
      <span className="mono corr-text">{item.text}</span>
    </li>
  );
}

function Group({ g, children }: { g: SourceLines; children?: React.ReactNode }) {
  return (
    <section className="corr-group" aria-label={`${SIDE_LABEL[g.side]}: ${g.label}`}>
      <h3 className="small">
        {SIDE_LABEL[g.side]} <span className="muted">· {g.label}</span>
      </h3>
      {children ?? (
        <ul className="corr-lines">
          {g.items.map((i) => (
            <Line key={i.seq} item={i} />
          ))}
        </ul>
      )}
    </section>
  );
}

function ExchangeLine({ x }: { x: HttpExchange }) {
  return (
    <li className="corr-line">
      <span className="mono muted">{clock(x.sent_at)}</span>
      <span className="mono">
        {x.method} {x.url}
      </span>
      <span className={x.status && x.status >= 400 ? "warn" : undefined}>
        {x.outcome === "response" ? `${x.status ?? ""}` : x.outcome} · {x.duration_ms} ms
      </span>
    </li>
  );
}

/** Where one request id shows up: mobile, backend, HTTP sends. */
export function CorrelationPanel({ investigationId, correlation: c, anchor, onClose, onPinned, onNoteSaved }: Props) {
  const [linked, setLinked] = useState<{ key: string; title: string; note: Note | null } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const order = { mobile: 0, backend: 1, other: 2 };
  const matches = [...c.matches].sort((a, b) => order[a.side] - order[b.side]);
  const backendFound = matches.some((m) => m.side === "backend");

  async function link(capture_id: string, seq: number) {
    if (!anchor) return;
    setError(null);
    try {
      const p = await pinManualLink(investigationId, anchor, { capture_id, seq }, "");
      setLinked({ key: `${capture_id}:${seq}`, title: p.evidence.title, note: p.note });
      onPinned(p);
    } catch (e) {
      setError(message(e));
    }
  }

  return (
    <section className="corr-panel" aria-label={`Request ${c.request_id} in all sources`}>
      <header className="corr-head">
        <h2 className="small">
          Request <span className="mono">{c.request_id}</span> in all sources
        </h2>
        <button type="button" className="btn-secondary small" onClick={onClose}>
          Close
        </button>
      </header>
      {matches.length === 0 && c.exchanges.length === 0 && <p className="muted small">No captured line carries this id.</p>}
      {matches.map((g) => (
        <Group key={g.capture_id} g={g} />
      ))}
      {c.exchanges.length > 0 && (
        <section className="corr-group" aria-label="HTTP sends">
          <h3 className="small">HTTP sends</h3>
          <ul className="corr-lines">
            {c.exchanges.map((x) => (
              <ExchangeLine key={x.id} x={x} />
            ))}
          </ul>
        </section>
      )}
      {!backendFound && c.near_in_time.length > 0 && (
        <>
          <p className="warn small corr-guess" role="note">
            No backend line carries {c.request_id}. These backend lines were read within {c.window_ms / 1000} s of it. That is a
            guess, not a match; link one by hand only if you know they belong together.
          </p>
          {c.near_in_time.map((g) => (
            <Group key={`near-${g.capture_id}`} g={g}>
              <ul className="corr-lines">
                {g.items.map((i) => {
                  const key = `${g.capture_id}:${i.seq}`;
                  return (
                    <li key={key} className="corr-line">
                      <span className="mono muted">{clock(i.at_ms)}</span>
                      <span className="mono corr-text">{i.text}</span>
                      {linked?.key === key ? (
                        <span className="small">Linked</span>
                      ) : (
                        <button type="button" className="btn-link small" disabled={!anchor || linked !== null} onClick={() => void link(g.capture_id, i.seq)}>
                          Link by hand
                        </button>
                      )}
                    </li>
                  );
                })}
              </ul>
            </Group>
          ))}
        </>
      )}
      {!backendFound && c.near_in_time.length === 0 && matches.length > 0 && (
        <p className="muted small">No backend capture of this investigation has this id or lines close in time to it.</p>
      )}
      {error && (
        <p className="note-msg note-msg-error" role="alert">
          <strong>Not linked.</strong> {error}
        </p>
      )}
      {linked && (
        <div className="corr-linked">
          <p className="small" role="status">
            Pinned: {linked.title}
          </p>
          {linked.note && <NoteEditor note={linked.note} onSaved={onNoteSaved} autoFocus />}
        </div>
      )}
    </section>
  );
}
