import { forwardRef, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import type { CompareResult, CompareRow } from "../../ipc/contract";
import { laneText, railStates, rowLabel } from "./format";
import type { RailState } from "./format";

export const ROW_HEIGHT = 30;
export const HEAD_HEIGHT = 28;
export const FOLD_HEIGHT = 26;
const OVERSCAN = 8;
/** Rows rendered when the viewport has no measured height (e.g. tests). */
const FALLBACK_VISIBLE = 40;

export interface TimelineHandle {
  focus(): void;
}

/** "diff": unchanged steps fold away (Differences); "all": every step (All steps). */
export type StepMode = "diff" | "all";

interface Props {
  result: CompareResult;
  selected: number | null;
  /** Keyboard selection; does not open the inspector. */
  onSelect(row: number): void;
  /** Click or Enter: select and show details. */
  onOpen(row: number): void;
  mode: StepMode;
  /** Rows pinned as evidence get a dot after the step. */
  isPinned?: ((row: CompareRow) => boolean) | undefined;
}

type Item =
  | { kind: "head"; key: string; top: number; h: number; group: number; name: string; count: number; changed: number; hidden: number; rail: RailState }
  | { kind: "fold"; key: string; top: number; h: number; group: number; count: number; rail: RailState }
  | { kind: "row"; key: string; top: number; h: number; row: number; rail: RailState };

interface Group {
  start: number;
  end: number; // exclusive
  name: string;
}

/** Consecutive rows of one operation pair form a group. */
function groupsOf(rows: CompareRow[]): Group[] {
  const out: Group[] = [];
  for (const r of rows) {
    const g = out[out.length - 1];
    if (g && rows[g.start]?.operation_pair === r.operation_pair) g.end = r.index + 1;
    else out.push({ start: r.index, end: r.index + 1, name: r.operation });
  }
  return out;
}

const unchanged = (r: CompareRow) => r.status === "same" && r.note === null;
/** Fork and split lines continue through headers and folds as plain lines. */
const passRail = (s: RailState | undefined): RailState => (s === "fork" ? "joined" : (s ?? "joined"));

function buildItems(result: CompareResult, rails: RailState[], mode: StepMode, open: Set<number>): Item[] {
  const rows = result.rows;
  const items: Item[] = [];
  let top = 0;
  type NoTop<T> = T extends Item ? Omit<T, "top"> : never;
  const push = (it: NoTop<Item>) => {
    items.push({ ...it, top } as Item);
    top += it.h;
  };
  groupsOf(rows).forEach((g, gi) => {
    let changed = 0;
    let same = 0;
    for (let i = g.start; i < g.end; i++) {
      const r = rows[i] as CompareRow;
      if (unchanged(r)) same++;
      else if (r.significant) changed++;
    }
    const folding = mode === "diff" && !open.has(gi);
    push({ kind: "head", key: `h${gi}`, h: HEAD_HEIGHT, group: gi, name: g.name, count: g.end - g.start, changed, hidden: folding ? same : 0, rail: passRail(rails[g.start]) });
    let i = g.start;
    while (i < g.end) {
      const r = rows[i] as CompareRow;
      if (folding && unchanged(r)) {
        let j = i;
        while (j < g.end && unchanged(rows[j] as CompareRow)) j++;
        push({ kind: "fold", key: `f${i}`, h: FOLD_HEIGHT, group: gi, count: j - i, rail: passRail(rails[i]) });
        i = j;
      } else {
        push({ kind: "row", key: `r${i}`, h: ROW_HEIGHT, row: i, rail: rails[i] ?? "joined" });
        i++;
      }
    }
  });
  return items;
}

function Rail({ state }: { state: RailState }) {
  return <span className={`rail rail-${state}`} aria-hidden="true" />;
}

/** Index of the first item whose bottom is below `y`. */
function itemAt(items: Item[], y: number): number {
  let lo = 0;
  let hi = items.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    const it = items[mid] as Item;
    if (it.top + it.h <= y) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

export const Timeline = forwardRef<TimelineHandle, Props>(function Timeline({ result, selected, onSelect, onOpen, mode, isPinned }, ref) {
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(0);
  // groups whose unchanged steps the person chose to see (per comparison)
  const [opened, setOpened] = useState<{ result: CompareResult; groups: Set<number> }>({ result, groups: new Set() });
  const openGroups = useMemo(() => (opened.result === result ? opened.groups : new Set<number>()), [opened, result]);
  const rows = result.rows;
  const rails = useMemo(() => railStates(result), [result]);
  const groups = useMemo(() => groupsOf(rows), [rows]);
  const groupOfRow = (i: number) => groups.findIndex((g) => i >= g.start && i < g.end);
  // the selected row is always shown, even inside folded steps
  const selGroup = selected !== null && rows[selected] && unchanged(rows[selected]) ? groupOfRow(selected) : -1;
  const effectiveOpen = useMemo(() => (selGroup >= 0 && !openGroups.has(selGroup) ? new Set([...openGroups, selGroup]) : openGroups), [openGroups, selGroup]);
  const items = useMemo(() => buildItems(result, rails, mode, effectiveOpen), [result, rails, mode, effectiveOpen]);
  const total = items.length ? (items[items.length - 1] as Item).top + (items[items.length - 1] as Item).h : 0;
  const visibleRows = useMemo(() => items.flatMap((it) => (it.kind === "row" ? [it.row] : [])), [items]);
  const rowItem = useMemo(() => {
    const m = new Map<number, Item>();
    for (const it of items) if (it.kind === "row") m.set(it.row, it);
    return m;
  }, [items]);

  useImperativeHandle(ref, () => ({ focus: () => list.current?.focus() }), []);

  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const measure = () => setHeight(el.clientHeight);
    measure();
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    ro?.observe(el);
    return () => ro?.disconnect();
  }, []);

  // keep the selected row in view (keyboard moves, jump to first difference)
  const selItem = selected !== null ? rowItem.get(selected) : undefined;
  useEffect(() => {
    const el = scroller.current;
    if (!el || !selItem) return;
    const view = el.clientHeight;
    if (selItem.top < el.scrollTop) el.scrollTop = selItem.top;
    else if (view > 0 && selItem.top + selItem.h > el.scrollTop + view) el.scrollTop = selItem.top + selItem.h - view;
  }, [selItem]);

  function toggleGroup(g: number) {
    const next = new Set(openGroups);
    if (next.has(g)) next.delete(g);
    else next.add(g);
    setOpened({ result, groups: next });
  }

  const viewH = height > 0 ? height : FALLBACK_VISIBLE * ROW_HEIGHT;
  let start = items.length ? Math.max(0, itemAt(items, scrollTop) - OVERSCAN) : 0;
  let end = items.length ? Math.min(items.length, itemAt(items, scrollTop + viewH) + 1 + OVERSCAN) : 0;
  // the active descendant must exist in the DOM
  if (selItem) {
    const si = items.indexOf(selItem);
    if (si < start || si >= end) {
      start = Math.max(0, si - OVERSCAN);
      end = Math.min(items.length, si + Math.ceil(viewH / ROW_HEIGHT) + OVERSCAN);
    }
  }

  function onKeyDown(e: KeyboardEvent) {
    if (visibleRows.length === 0) return;
    const at = selected !== null ? visibleRows.indexOf(selected) : -1;
    const page = Math.max(1, Math.floor(viewH / ROW_HEIGHT) - 1);
    const go = (n: number) => {
      e.preventDefault();
      const v = visibleRows[Math.min(visibleRows.length - 1, Math.max(0, n))];
      if (v !== undefined) onSelect(v);
    };
    if ((e.key === "n" || e.key === "N") && !e.metaKey && !e.ctrlKey && !e.altKey) {
      // next / previous difference, folded or not
      const from = selected ?? (e.shiftKey ? rows.length : -1);
      const diff = (r: CompareRow) => r.status !== "same" && r.significant;
      const hit = e.shiftKey ? [...rows].reverse().find((r) => r.index < from && diff(r)) : rows.find((r) => r.index > from && diff(r));
      e.preventDefault();
      if (hit) onSelect(hit.index);
      return;
    }
    switch (e.key) {
      case "ArrowDown":
        return go(at < 0 ? 0 : at + 1);
      case "ArrowUp":
        return go(at <= 0 ? 0 : at - 1);
      case "PageDown":
        return go(at + page);
      case "PageUp":
        return go(at - page);
      case "Home":
        return go(0);
      case "End":
        return go(visibleRows.length - 1);
      case "Enter":
      case " ":
        if (selected !== null) {
          e.preventDefault();
          onOpen(selected);
        }
    }
  }

  const sources = result.sources;
  const hiddenTotal = rows.length - visibleRows.length;
  return (
    <div className="timeline">
      <div className="timeline-head" aria-hidden="true">
        <span />
        <span />
        <span>Step</span>
        <span>Baseline · {result.baseline.label}</span>
        <span>Candidate · {result.candidate.label}</span>
        <span>Source</span>
      </div>
      <div ref={scroller} className="timeline-scroll" onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}>
        <div
          ref={list}
          role="listbox"
          tabIndex={0}
          aria-label={`Aligned events, ${rows.length} rows${hiddenTotal > 0 ? `, ${hiddenTotal} unchanged hidden (U shows them)` : ""}`}
          aria-activedescendant={selected !== null && selItem ? `row-${selected}` : undefined}
          className="timeline-list"
          style={{ height: total }}
          onKeyDown={onKeyDown}
        >
          {items.slice(start, end).map((it) => {
            if (it.kind === "head") {
              const meta = it.changed > 0 ? `${it.count} steps · ${it.changed} changed` : `${it.count} step${it.count === 1 ? "" : "s"} · all same`;
              const canHide = mode === "diff" && openGroups.has(it.group);
              return (
                <div key={it.key} className="tl-head" style={{ top: it.top }} aria-hidden="true" onClick={() => (it.hidden > 0 || canHide) && toggleGroup(it.group)}>
                  <Rail state={it.rail} />
                  <span className="tl-head-name mono">{it.name}</span>
                  <span className="tl-head-meta">{meta}</span>
                  {it.hidden > 0 && <span className="tl-link">Show {it.hidden} unchanged</span>}
                  {canHide && <span className="tl-link">Hide unchanged</span>}
                </div>
              );
            }
            if (it.kind === "fold") {
              return (
                <div key={it.key} className="tl-fold" style={{ top: it.top }} aria-hidden="true" onClick={() => toggleGroup(it.group)}>
                  <Rail state={it.rail} />
                  <span className="tl-fold-dots">···</span>
                  {it.count} unchanged step{it.count === 1 ? "" : "s"}
                  <span className="tl-link">Show</span>
                </div>
              );
            }
            const r = rows[it.row] as CompareRow;
            const s = rowLabel(r);
            const low = r.confidence === "ambiguous";
            const lane = laneText(r);
            const pinned = isPinned?.(r) ?? false;
            return (
              <div
                key={it.key}
                id={`row-${r.index}`}
                role="option"
                aria-selected={selected === r.index}
                className={`row row-${r.status}${r.significant ? "" : " row-explained"}${selected === r.index ? " is-selected" : ""}`}
                style={{ top: it.top }}
                onClick={() => onOpen(r.index)}
              >
                <Rail state={it.rail} />
                <span className={`status status-${r.status}`} title={s.label}>
                  <span className="glyph" aria-hidden="true">
                    {s.glyph}
                  </span>
                  <span className="sr-only">{s.label} </span>
                  {low && (
                    <span className="flag-ambiguous" title="Ambiguous pairing">
                      <span aria-hidden="true">?</span>
                      <span className="sr-only">, ambiguous pairing</span>
                    </span>
                  )}
                </span>
                <span className="step mono" title={`${r.operation} › ${r.step}`}>
                  <span className="sr-only">{r.operation} </span>
                  <span className="step-name">{r.step}</span>
                  {pinned && (
                    <span className="pin-dot" title="Pinned">
                      <span className="sr-only">, pinned</span>
                    </span>
                  )}
                </span>
                <span className="lane lane-a mono">{lane.baseline}</span>
                <span className="lane lane-b mono">
                  <span className="lane-text">{lane.candidate}</span>
                  {lane.more > 0 && <span className="lane-more"> +{lane.more} more</span>}
                </span>
                <span className="src mono" title={sources[r.source]?.label}>
                  {sources[r.source]?.label}
                </span>
              </div>
            );
          })}
        </div>
        {mode === "diff" && visibleRows.length === 0 && rows.length > 0 && <p className="tl-empty muted">No differences. All {rows.length} steps match. Press U to show them.</p>}
      </div>
    </div>
  );
});
