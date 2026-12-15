import type { InvestigationDto } from "../../ipc/contract";

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const clip = (s: string, n: number) => (s.length > n ? `${s.slice(0, n - 1).trimEnd()}…` : s);

/**
 * The Agent page's example exchange: a question and an answer written only
 * from what is in this investigation (runs, pins, notes), with no agent and
 * no network. Shown under an "Example" label.
 */
export function agentExample(inv: InvestigationDto | null): { question: string; answer: string } {
  const question = "What have I found so far?";
  if (!inv) {
    return {
      question,
      answer:
        "Nothing yet: open an investigation first. Then record or import a good run and a bad run, compare them, and pin the rows that matter. I will read those pins and notes when an agent is connected.",
    };
  }
  const runs = inv.runs.map((r) => r.label);
  const pins = inv.evidence;
  const notes = inv.notes.filter((n) => n.body.trim());
  const parts = [
    `“${clip(inv.investigation.title, 60)}” has ${plural(runs.length, "run")}${runs.length ? ` (${runs.slice(0, 3).join(", ")}${runs.length > 3 ? ", …" : ""})` : ""}, ${plural(pins.length, "pinned row")} and ${plural(notes.length, "note")}.`,
  ];
  const first = pins[0];
  if (first) parts.push(`The first pin is ${clip(first.title, 80)}.`);
  const note = notes[0];
  if (note) parts.push(`Your note on it says: “${clip(note.body.trim().replace(/\s+/g, " "), 120)}”`);
  parts.push(
    pins.length > 0
      ? "Next step: turn the pins into a retest playbook on the Retest page, then check the fixed build against it."
      : "Next step: compare the two runs and pin the first difference, so there is something to retest.",
  );
  return { question, answer: parts.join(" ") };
}
