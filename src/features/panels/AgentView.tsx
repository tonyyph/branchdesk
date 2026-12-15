import { useEffect, useRef, useState } from "react";
import type { InvestigationDto } from "../../ipc/contract";
import { EmptyArt } from "../../ui/illustrations";
import { PromptBox, type PromptStatus } from "../motion/PromptBox";
import { StreamingReply } from "../motion/StreamingReply";
import { agentExample } from "./agentExample";

/**
 * Chat with an agent about the open investigation. No agent is connected
 * yet: nothing typed here leaves the Mac (no IPC, no network call). Sending
 * a question shows "Thinking", then the labelled example answer written from
 * this investigation's own data; Stop cancels it halfway.
 */
export function AgentView({
  investigation,
}: {
  investigation: InvestigationDto | null;
}) {
  const investigationTitle = investigation?.investigation.title ?? null;
  // an example exchange written from this investigation's data, shown on request
  const [example, setExample] = useState<{
    question: string;
    answer: string;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<PromptStatus | null>(null);
  const timers = useRef<number[]>([]);
  const clear = () => {
    timers.current.forEach((t) => window.clearTimeout(t));
    timers.current = [];
  };
  const later = (ms: number, fn: () => void) => timers.current.push(window.setTimeout(fn, ms));
  useEffect(() => clear, []);
  // timing as in the original prompt box: thinks 2.3 s, the status closes 1.6 s after
  const finish = (s: PromptStatus) => {
    setBusy(false);
    setStatus(s);
    later(1600, () => setStatus(null));
  };
  const ask = (question: string) => {
    clear();
    setExample(null);
    setBusy(true);
    setStatus({ kind: "think", text: "Thinking" });
    later(2300, () => {
      setExample({ question, answer: agentExample(investigation).answer });
      finish({ kind: "done", text: "Example ready · no agent answered" });
    });
  };
  const stop = () => {
    clear();
    finish({ kind: "done", text: "Stopped" });
  };
  return (
    <div className="page panel-page agent-page">
      <header className="toolbar">
        <h1 className="toolbar-title">Agent</h1>
        <span className="agent-status">
          <span className="agent-status-dot" aria-hidden="true" />
          Not connected
        </span>
      </header>
      <div className="agent-body">
        <div className="agent-thread" aria-label="Conversation">
          {example ? (
            <div className="agent-example">
              <p className="agent-example-label">
                <span className="agent-example-tag">Example</span>
                Written from this investigation&apos;s runs, pins and notes on
                this Mac. No agent answered.
              </p>
              <StreamingReply
                question={example.question}
                answer={example.answer}
              />
              <button
                type="button"
                className="btn-link small agent-example-close"
                onClick={() => setExample(null)}
              >
                Clear example
              </button>
            </div>
          ) : (
            <div className="empty">
              <EmptyArt name="chat" />
              <h2>
                Ask about{" "}
                {investigationTitle
                  ? `“${investigationTitle}”`
                  : "an investigation"}
              </h2>
              <p className="muted">
                The agent will read what you pick from this investigation (runs,
                pins, notes) and answer here. No agent is connected yet: nothing
                you type is sent anywhere.
              </p>
              <ul className="agent-suggestions" aria-label="Example questions">
                <li>
                  Why do the good and bad runs part ways at the first
                  difference?
                </li>
                <li>Draft a retest playbook from my pins</li>
                <li>Summarise the notes for a bug report</li>
              </ul>
              <div className="empty-actions">
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => setExample(agentExample(investigation))}
                >
                  Show an example answer
                </button>
              </div>
            </div>
          )}
        </div>
        <div className="agent-composer">
          <PromptBox
            label="Message to the agent"
            placeholder="Ask about this investigation"
            busy={busy}
            status={status}
            onSend={ask}
            onStop={stop}
          />
        </div>
      </div>
    </div>
  );
}
