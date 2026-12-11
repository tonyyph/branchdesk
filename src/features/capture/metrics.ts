// What the Live view did, for the native smoke and tests: how many times the
// list committed vs how many lines arrived (it must batch), and the delay
// from Rust reading a line to the frame that shows it.

export const liveMetrics = {
  commits: 0,
  lines: 0,
  latencies: [] as number[],
  reset() {
    this.commits = 0;
    this.lines = 0;
    this.latencies = [];
  },
};

const MAX_SAMPLES = 50_000;

// One pending frame callback at a time, holding only numbers. A callback per
// commit that closed over the render (as before stage 15) kept every
// commit's 5,000-line array alive while the window was hidden, because
// hidden pages get no frames: +29 MB a minute.
let pending: number[] = [];
let scheduled = false;
// a frame still pending when the page hides would time the hidden period too
if (typeof document !== "undefined") {
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") pending = [];
  });
}

/** Lines just committed: their delay is taken at the next frame. Lines that
 *  arrive while the page is hidden are not timed (nothing is drawn then). */
export function frameAfterCommit(atMs: number[]) {
  if (atMs.length === 0 || document.visibilityState === "hidden") return;
  const room = MAX_SAMPLES - pending.length;
  if (room > 0) pending.push(...(atMs.length > room ? atMs.slice(0, room) : atMs));
  if (scheduled) return;
  scheduled = true;
  requestAnimationFrame(() => {
    scheduled = false;
    const batch = pending;
    pending = [];
    recordFrame(batch);
  });
}

export function recordFrame(atMs: number[]) {
  const now = Date.now();
  for (const at of atMs) {
    if (liveMetrics.latencies.length < MAX_SAMPLES) liveMetrics.latencies.push(now - at);
  }
}

export function percentile(values: number[], p: number): number {
  if (values.length === 0) return NaN;
  const sorted = [...values].sort((a, b) => a - b);
  const i = Math.min(sorted.length - 1, Math.ceil((p / 100) * sorted.length) - 1);
  return sorted[Math.max(0, i)] ?? NaN;
}
