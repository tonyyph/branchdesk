// "Get started" checklist: five steps, each ticked by itself when the app sees
// it done. Ticks are kept in localStorage (like the theme and the layout), so
// a step stays done after the investigation or the repository changes.
import { useSyncExternalStore } from "react";

export type StepId = "sample" | "pin" | "repo" | "run" | "review";

export interface Step {
  id: StepId;
  title: string;
  /** One sentence: what to do and why. */
  body: string;
  /** Label of the button that takes you there. */
  action: string;
}

export const STEPS: readonly Step[] = [
  {
    id: "sample",
    title: "Open the sample",
    body: "A good run and a bad run of the same flow ship with the app, so you can try everything without setup.",
    action: "Open sample",
  },
  {
    id: "pin",
    title: "Pin the first difference",
    body: "Jump to the first row where the runs disagree, then press Pin and add note to keep it as evidence.",
    action: "Jump to it",
  },
  {
    id: "repo",
    title: "Link your repository",
    body: "Choose your project's Git folder. Runs record their branch and changes, and Review starts watching it.",
    action: "Choose folder…",
  },
  {
    id: "run",
    title: "Bring in a run of your own",
    body: "Capture live from Android, the iOS Simulator or your backend, or import a run file.",
    action: "Go to Runs",
  },
  {
    id: "review",
    title: "Review your changes",
    body: "Edit a file in your repository: each save shows up in Review, where you mark files Good or Needs change.",
    action: "Open Review",
  },
];

export interface OnboardingState {
  v: 1;
  done: StepId[];
  /** The person hid the checklist; the Guide page still shows it. */
  hidden: boolean;
}

export const ONBOARDING_KEY = "branchdesk.onboarding";
const EMPTY: OnboardingState = { v: 1, done: [], hidden: false };
const IDS = new Set<string>(STEPS.map((s) => s.id));

/** Tolerant reader: anything unexpected starts the checklist over. */
export function parseOnboarding(raw: string | null): OnboardingState {
  if (!raw) return EMPTY;
  try {
    const o = JSON.parse(raw) as Partial<OnboardingState>;
    if (o.v !== 1 || !Array.isArray(o.done)) return EMPTY;
    const done = [...new Set(o.done.filter((d): d is StepId => typeof d === "string" && IDS.has(d)))];
    return { v: 1, done, hidden: o.hidden === true };
  } catch {
    return EMPTY;
  }
}

// ---- a tiny store over localStorage (React reads it with useSyncExternalStore) ----

const listeners = new Set<() => void>();
let cached: { raw: string | null; state: OnboardingState } | null = null;

function read(): OnboardingState {
  let raw: string | null = null;
  try {
    raw = localStorage.getItem(ONBOARDING_KEY);
  } catch {
    /* storage unavailable: start empty */
  }
  if (!cached || cached.raw !== raw) cached = { raw, state: parseOnboarding(raw) };
  return cached.state;
}

function write(next: OnboardingState) {
  try {
    localStorage.setItem(ONBOARDING_KEY, JSON.stringify(next));
  } catch {
    /* kept for this launch only */
    cached = { raw: JSON.stringify(next), state: next };
  }
  for (const l of listeners) l();
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => listeners.delete(l);
}

export function useOnboarding(): OnboardingState {
  return useSyncExternalStore(subscribe, read, read);
}

/** Ticks steps (no-op for steps already done). */
export function markDone(ids: StepId[]) {
  const cur = read();
  const add = ids.filter((id) => !cur.done.includes(id));
  if (add.length === 0) return;
  write({ ...cur, done: [...cur.done, ...add] });
}

export function setHidden(hidden: boolean) {
  const cur = read();
  if (cur.hidden !== hidden) write({ ...cur, hidden });
}

/** Starts the checklist over (Guide › Start over). */
export function resetOnboarding() {
  write(EMPTY);
}

/** What the app can see right now; a step ticked once stays ticked. */
export interface OnboardingFacts {
  sampleOpen: boolean;
  hasPin: boolean;
  hasRepo: boolean;
  hasOwnRun: boolean;
  reviewOpen: boolean;
}

export function stepsSeen(f: OnboardingFacts): StepId[] {
  const out: StepId[] = [];
  if (f.sampleOpen) out.push("sample");
  if (f.hasPin) out.push("pin");
  if (f.hasRepo) out.push("repo");
  if (f.hasOwnRun) out.push("run");
  if (f.reviewOpen && f.hasRepo) out.push("review");
  return out;
}

export function progressOf(s: OnboardingState): { done: number; total: number; next: Step | null } {
  const next = STEPS.find((x) => !s.done.includes(x.id)) ?? null;
  return { done: STEPS.filter((x) => s.done.includes(x.id)).length, total: STEPS.length, next };
}
