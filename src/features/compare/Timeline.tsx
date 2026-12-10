import { forwardRef, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import type { CompareResult } from "../../ipc/contract";
import { changeSummary, railStates, rowLabel } from "./format";
import type { RailState } from "./format";

export const ROW_HEIGHT = 32;
const OVERSCAN = 8;
/** Rows rendered when the viewport has no measured height (e.g. tests). */
const FALLBACK_VISIBLE = 40;

export interface TimelineHandle {
  focus(): void;
}

interface Props {
  result: CompareResult;
  selected: number | null;
  /** Keyboard selection; does not open the inspector. */
  onSelect(row: number): void;
  /** Click or Enter: select and show details. */
  onOpen(row: number): void;
}

function Rail({ state }: { state: RailState }) {
  return <span className={`rail rail-${state}`} aria-hidden="true" />;
}

export const Timeline = forwardRef<TimelineHandle, Props>(function Timeline({ result, selected, onSelect, onOpen }, ref) {
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(0);
  const rails = railStates(result);
  const rows = result.rows;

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
  useEffect(() => {
    const el = scroller.current;
    if (!el || selected === null) return;
    const top = selected * ROW_HEIGHT;
    const view = el.clientHeight;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (view > 0 && top + ROW_HEIGHT > el.scrollTop + view) el.scrollTop = top + ROW_HEIGHT - view;
  }, [selected]);

  const visible = height > 0 ? Math.ceil(height / ROW_HEIGHT) : FALLBACK_VISIBLE;
  let start = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN);
  let end = Math.min(rows.length, start + visible + 2 * OVERSCAN);
  // the active descendant must exist in the DOM
  if (selected !== null && (selected < start || selected >= end)) {
    start = Math.max(0, selected - OVERSCAN);
    end = Math.min(rows.length, start + visible + 2 * OVERSCAN);
  }

  function onKeyDown(e: KeyboardEvent) {
    if (rows.length === 0) return;
    const cur = selected ?? -1;
    const page = Math.max(1, visible - 1);
    const go = (n: number) => {
      e.preventDefault();
      onSelect(Math.min(rows.length - 1, Math.max(0, n)));
    };
    switch (e.key) {
      case "ArrowDown":
        return go(cur + 1);
      case "ArrowUp":
        return go(cur <= 0 ? 0 : cur - 1);
      case "PageDown":
        return go(cur + page);
      case "PageUp":
        return go(cur - page);
      case "Home":
        return go(0);
      case "End":
        return go(rows.length - 1);
      case "Enter":
      case " ":
        if (selected !== null) {
          e.preventDefault();
          onOpen(selected);
        }
    }
  }

  const sources = result.sources;
  return (
    <div className="timeline">
      <div className="timeline-head" aria-hidden="true">
        <span>Status</span>
        <span />
        <span>Operation / step</span>
        <span>Source</span>
        <span>Change</span>
      </div>
      <div ref={scroller} className="timeline-scroll" onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}>
        <div
          ref={list}
          role="listbox"
          tabIndex={0}
          aria-label={`Aligned events, ${rows.length} rows`}
          aria-activedescendant={selected !== null ? `row-${selected}` : undefined}
          className="timeline-list"
          style={{ height: rows.length * ROW_HEIGHT }}
          onKeyDown={onKeyDown}
        >
          {rows.slice(start, end).map((r) => {
            const s = rowLabel(r);
            const low = r.confidence === "ambiguous";
            return (
              <div
                key={r.index}
                id={`row-${r.index}`}
                role="option"
                aria-selected={selected === r.index}
                className={`row row-${r.status}${r.significant ? "" : " row-explained"}${selected === r.index ? " is-selected" : ""}`}
                style={{ top: r.index * ROW_HEIGHT }}
                onClick={() => onOpen(r.index)}
              >
                <span className={`status status-${r.status}`}>
                  <span className="glyph" aria-hidden="true">
                    {s.glyph}
                  </span>
                  {s.label}
                  {low && (
                    <span className="flag-ambiguous" title="Ambiguous pairing">
                      <span aria-hidden="true">?</span>
                      <span className="sr-only">, ambiguous pairing</span>
                    </span>
                  )}
                </span>
                <Rail state={rails[r.index] ?? "joined"} />
                <span className="opstep" title={`${r.operation} ${r.step}`}>
                  <span className="op">{r.operation}</span>
                  <span className="step mono">{r.step}</span>
                </span>
                <span className="src mono" title={sources[r.source]?.label}>{sources[r.source]?.label}</span>
                <span className="change mono">{changeSummary(r)}</span>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
});
