import { useState } from "react";
import type { InvestigationDto } from "../../ipc/contract";
import { EmptyArt } from "../../ui/illustrations";
import { Icon } from "../../ui/icons";
import { StreamingReply } from "../motion/StreamingReply";
import { agentExample } from "./agentExample";

/**
 * Chat with an agent about the open investigation. Layout only: no agent is
 * connected yet, so nothing typed here leaves the Mac (the composer is
 * disabled and there is no network call).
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
        <form className="agent-composer" onSubmit={(e) => e.preventDefault()}>
          <textarea
            aria-label="Message to the agent"
            placeholder="Connect an agent to start a conversation"
            rows={2}
            disabled
          />
          <button
            type="submit"
            className="btn-primary agent-send"
            aria-label="Send"
            disabled
          >
            <Icon name="agent" />
            Send
          </button>
        </form>
      </div>
    </div>
  );
}
