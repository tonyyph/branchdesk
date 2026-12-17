// Pure state of the Compare demo: selection, "Differences only", pins.
import { firstDifferenceIndex, milestones, type Milestone } from "./fixture";

export interface DemoState {
  selected: string;
  differencesOnly: boolean;
  /** Pinned milestone ids, in pin order. */
  pins: string[];
}

export type DemoAction =
  | { type: "select"; id: string }
  | { type: "jump" }
  | { type: "toggleDifferences" }
  | { type: "pin" }
  | { type: "unpin"; id: string }
  | { type: "reset" };

export const firstDifferenceId = (milestones[firstDifferenceIndex] as Milestone).id;

export const initialState: DemoState = { selected: firstDifferenceId, differencesOnly: false, pins: [] };

export function visibleMilestones(s: Pick<DemoState, "differencesOnly">): Milestone[] {
  return s.differencesOnly ? milestones.filter((m) => m.changed) : milestones;
}

export function demoReducer(s: DemoState, a: DemoAction): DemoState {
  switch (a.type) {
    case "select":
      return visibleMilestones(s).some((m) => m.id === a.id) ? { ...s, selected: a.id } : s;
    case "jump":
      return { ...s, selected: firstDifferenceId };
    case "toggleDifferences": {
      const next = { ...s, differencesOnly: !s.differencesOnly };
      // keep the selection when it is still shown; otherwise go to the first difference
      return visibleMilestones(next).some((m) => m.id === s.selected) ? next : { ...next, selected: firstDifferenceId };
    }
    case "pin":
      return s.pins.includes(s.selected) ? s : { ...s, pins: [...s.pins, s.selected] };
    case "unpin":
      return { ...s, pins: s.pins.filter((p) => p !== a.id) };
    case "reset":
      return initialState;
  }
}

export interface JsonLine {
  indent: number;
  text: string;
  added: boolean;
}

/**
 * Pretty-prints JSON one value per line and marks the lines whose path is in
 * `added`, so the inspector highlights only what is new, not the whole panel.
 */
export function jsonLines(value: unknown, added: (string | number)[][] = []): JsonLine[] {
  const key = (p: (string | number)[]) => JSON.stringify(p);
  const marks = new Set(added.map(key));
  const out: JsonLine[] = [];
  const walk = (v: unknown, path: (string | number)[], indent: number, prefix: string, comma: string) => {
    const isAdded = marks.has(key(path));
    if (Array.isArray(v)) {
      if (v.length === 0) return void out.push({ indent, text: `${prefix}[]${comma}`, added: isAdded });
      out.push({ indent, text: `${prefix}[`, added: isAdded });
      v.forEach((x, i) => walk(x, [...path, i], indent + 1, "", i < v.length - 1 ? "," : ""));
      out.push({ indent, text: `]${comma}`, added: isAdded });
    } else if (v !== null && typeof v === "object") {
      const entries = Object.entries(v as Record<string, unknown>);
      if (entries.length === 0) return void out.push({ indent, text: `${prefix}{}${comma}`, added: isAdded });
      out.push({ indent, text: `${prefix}{`, added: isAdded });
      entries.forEach(([k, x], i) => walk(x, [...path, k], indent + 1, `${JSON.stringify(k)}: `, i < entries.length - 1 ? "," : ""));
      out.push({ indent, text: `}${comma}`, added: isAdded });
    } else {
      out.push({ indent, text: `${prefix}${JSON.stringify(v)}${comma}`, added: isAdded });
    }
  };
  walk(value, [], 0, "", "");
  return out;
}
