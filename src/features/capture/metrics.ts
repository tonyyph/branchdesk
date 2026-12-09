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
