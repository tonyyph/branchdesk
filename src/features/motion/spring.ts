// A tiny spring engine, the same integration as designbookmark's shared
// motion.js: springs are "stiffness damping", stepped 4 times a frame with
// dt capped at 1/30 s, and timers run on the same clock. Unlike the original
// it only runs while something moves (no idle rAF loop in a desktop app).

export interface Spring {
  x: number; // current value
  v: number; // velocity
  t: number; // target
  k: number; // stiffness
  c: number; // damping
}

export const spring = (x: number, k: number, c: number): Spring => ({ x, v: 0, t: x, k, c });

export function step(s: Spring, dt: number) {
  const a = -s.k * (s.x - s.t) - s.c * s.v;
  s.v += a * dt;
  s.x += s.v * dt;
}

const atRest = (s: Spring) => Math.abs(s.x - s.t) < 1e-3 && Math.abs(s.v) < 1e-3;

export const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));

interface Timer {
  t: number;
  fn: () => void;
}

/** One rAF loop for a component: steps its springs, fires its timers, then renders; sleeps when everything is still. */
export class SpringLoop {
  private springs = new Set<Spring>();
  private timers: Timer[] = [];
  private raf = 0;
  private last = 0;

  constructor(private render: () => void) {}

  add(s: Spring) {
    this.springs.add(s);
    this.wake();
    return s;
  }
  remove(s: Spring) {
    this.springs.delete(s);
  }
  /** Runs `fn` after `sec` seconds of loop time. */
  after(sec: number, fn: () => void) {
    const t = { t: sec, fn };
    this.timers.push(t);
    this.wake();
    return t;
  }
  wake() {
    if (this.raf) return;
    this.last = performance.now();
    this.raf = requestAnimationFrame(this.tick);
  }
  stop() {
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.timers = [];
    this.springs.clear();
  }

  private tick = (now: number) => {
    const dt = Math.min((now - this.last) / 1000, 1 / 30);
    this.last = now;
    for (let i = this.timers.length - 1; i >= 0; i--) {
      const t = this.timers[i] as Timer;
      if ((t.t -= dt) <= 0) {
        this.timers.splice(i, 1);
        t.fn();
      }
    }
    const sub = 4;
    for (let k = 0; k < sub; k++) for (const s of this.springs) step(s, dt / sub);
    this.render();
    let moving = this.timers.length > 0;
    for (const s of this.springs) {
      if (atRest(s)) {
        s.x = s.t;
        s.v = 0;
      } else moving = true;
    }
    this.raf = moving ? requestAnimationFrame(this.tick) : 0;
    if (!moving) this.render();
  };
}
