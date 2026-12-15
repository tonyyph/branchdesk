import { useEffect, useRef } from "react";

/**
 * The scene behind the liquid glass: natural light falling through water on
 * an organic ground (soft shafts from the top left, slow caustics, moss and
 * linen tones from the theme's --scene-* tokens). It is still until the
 * pointer moves or presses: then rings of water spread from it, bending the
 * scene and catching the light, and settle. Drawn once per change in WebGL at
 * reduced resolution (the glass above blurs it anyway); nothing runs while
 * still, while the window is in the background, with Reduce Motion (no
 * ripples), or with Reduce Transparency (html[data-glass=off] hides it).
 */

const MAX_RIPPLES = 10;
const LIFE = 1.8; // s a ring lives
// Rings only where the scene itself is under the pointer (the gaps between the
// cards, the top bar, the welcome window). Over the work cards and floating
// layers a ring would be barely visible through the dense glass, yet every
// frame re-blurs all glass above the canvas: hover and scrolling there felt
// slower. A press on a control makes no ring either, so the UI's own response
// to the click is the only thing drawing at that moment.
const NO_RINGS = ".main, .sidebar, .palette, .cmd-pop, .dmenu, .diag-dialog, [role=dialog]";
const CONTROL = "button, a, input, textarea, select, [role=button], [role=separator], [role=menuitem]";
const over = (e: PointerEvent, sel: string) => e.target instanceof Element && e.target.closest(sel) !== null;
const SCALE = 0.5; // canvas pixels per CSS pixel

const VERT = `attribute vec2 p; void main(){ gl_Position = vec4(p, 0.0, 1.0); }`;

const FRAG = `precision mediump float;
uniform vec2 res;
uniform vec3 deep, mid, tint, light;
uniform float dark;
uniform vec4 rip[${MAX_RIPPLES}]; // x, y (0..1, y down), age s, strength

float hash(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p){
  vec2 i = floor(p), f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), u.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), u.x), u.y);
}
float fbm(vec2 p){ float v = 0.0, a = 0.5; for (int i = 0; i < 5; i++){ v += a * noise(p); p *= 2.03; a *= 0.5; } return v; }

vec3 scene(vec2 uv){
  float aspect = res.x / res.y;
  vec2 q = vec2(uv.x * aspect, uv.y);
  // organic ground: two layers of slow noise between the deep and mid tones, a moss/sage tint in the hollows
  float g = fbm(q * 1.6 + vec2(3.1, 1.7));
  float h = fbm(q * 3.4 - g * 1.2);
  vec3 col = mix(deep, mid, smoothstep(0.15, 0.95, 1.0 - uv.y * 0.75 + (g - 0.5) * 0.5));
  col = mix(col, tint, smoothstep(0.45, 0.85, h) * 0.55);
  // natural light: a warm glow from the top left with soft shafts through it
  vec2 sun = vec2(0.12 * aspect, -0.18);
  vec2 d = q - sun;
  float r = length(d);
  float ang = atan(d.y, d.x);
  float shafts = pow(0.5 + 0.5 * sin(ang * 18.0 + fbm(vec2(ang * 3.0, 0.5)) * 6.0), 3.0);
  float glow = exp(-r * (dark > 0.5 ? 1.9 : 1.5));
  col += light * glow * (dark > 0.5 ? 0.28 : 0.20);
  col += light * shafts * glow * smoothstep(1.4, 0.1, r) * (dark > 0.5 ? 0.12 : 0.09);
  // caustics: the bright net light makes under shallow water
  vec2 c = q * 5.0 + g * 1.5;
  float net = abs(sin(c.x + sin(c.y * 1.3))) * abs(sin(c.y * 0.9 + sin(c.x * 1.1)));
  col += light * pow(1.0 - net, 8.0) * (0.35 + glow) * (dark > 0.5 ? 0.16 : 0.10);
  return col;
}

void main(){
  vec2 uv = gl_FragCoord.xy / res;
  uv.y = 1.0 - uv.y;
  float aspect = res.x / res.y;
  vec2 shift = vec2(0.0);
  float shine = 0.0;
  for (int i = 0; i < ${MAX_RIPPLES}; i++){
    vec4 w = rip[i];
    if (w.w <= 0.0) continue;
    vec2 d = (uv - w.xy) * vec2(aspect, 1.0);
    float dist = length(d);
    float front = w.z * 0.42;                       // ring radius grows with age
    float env = exp(-pow((dist - front) * 7.0, 2.0)) * exp(-w.z * 1.4) * w.w;
    float wave = sin((dist - front) * 42.0);
    vec2 dir = dist > 1e-4 ? d / dist : vec2(0.0);
    shift += dir * wave * env * 0.028;              // water displacement
    shine += max(0.0, cos((dist - front) * 42.0)) * env; // the slope catching the light
  }
  vec3 col = scene(uv + shift / vec2(aspect, 1.0));
  col += light * shine * (dark > 0.5 ? 0.45 : 0.30);
  gl_FragColor = vec4(col, 1.0);
}`;

interface Ripple {
  x: number;
  y: number;
  born: number;
  strength: number;
}

const hex = (s: string): [number, number, number] => {
  const m = /^#?([0-9a-f]{6})$/i.exec(s.trim());
  const n = m ? parseInt(m[1] as string, 16) : 0;
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
};
const reducedMotion = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export function LiquidBackdrop() {
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const cv = canvas.current;
    const gl = cv?.getContext("webgl", { antialias: false, alpha: false, preserveDrawingBuffer: false, powerPreference: "low-power" });
    // no WebGL (or the shader did not build): an empty bitmap, so the CSS scene shows
    const fallback = (why: string) => {
      if (!cv) return;
      cv.width = 0;
      cv.height = 0;
      cv.setAttribute("data-fallback", why);
    };
    if (!cv || !gl) return fallback("no webgl");
    const compile = (type: number, src: string) => {
      const sh = gl.createShader(type);
      if (!sh) return null;
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      if (gl.getShaderParameter(sh, gl.COMPILE_STATUS)) return sh;
      if (import.meta.env.DEV) console.warn("LiquidBackdrop shader:", gl.getShaderInfoLog(sh));
      return null;
    };
    const vs = compile(gl.VERTEX_SHADER, VERT), fs = compile(gl.FRAGMENT_SHADER, FRAG);
    const prog = gl.createProgram();
    if (!vs || !fs || !prog) return fallback("shader");
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return fallback("link");
    gl.useProgram(prog);
    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(prog, "p");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    const u = (n: string) => gl.getUniformLocation(prog, n);
    const uRes = u("res"), uDeep = u("deep"), uMid = u("mid"), uTint = u("tint"), uLight = u("light"), uDark = u("dark"), uRip = u("rip");

    let ripples: Ripple[] = [];
    let raf = 0;
    let last: { x: number; y: number; t: number } | null = null;
    const data = new Float32Array(MAX_RIPPLES * 4);

    const colours = () => {
      const cs = getComputedStyle(document.documentElement);
      gl.uniform3fv(uDeep, hex(cs.getPropertyValue("--scene-deep")));
      gl.uniform3fv(uMid, hex(cs.getPropertyValue("--scene-mid")));
      gl.uniform3fv(uTint, hex(cs.getPropertyValue("--scene-tint")));
      gl.uniform3fv(uLight, hex(cs.getPropertyValue("--scene-light")));
      gl.uniform1f(uDark, document.documentElement.dataset.appearance === "dark" ? 1 : 0);
    };
    const size = () => {
      const w = Math.max(1, Math.round(window.innerWidth * SCALE)), h = Math.max(1, Math.round(window.innerHeight * SCALE));
      if (cv.width !== w || cv.height !== h) {
        cv.width = w;
        cv.height = h;
      }
      gl.viewport(0, 0, w, h);
      gl.uniform2f(uRes, w, h);
    };
    const draw = () => {
      const now = performance.now() / 1000;
      ripples = ripples.filter((r) => now - r.born < LIFE);
      data.fill(0);
      ripples.slice(-MAX_RIPPLES).forEach((r, i) => data.set([r.x, r.y, now - r.born, r.strength], i * 4));
      gl.uniform4fv(uRip, data);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      raf = ripples.length ? requestAnimationFrame(draw) : 0;
    };
    const redraw = () => {
      if (!raf) raf = requestAnimationFrame(draw);
    };
    const restyle = () => {
      colours();
      redraw();
    };
    const add = (x: number, y: number, strength: number) => {
      if (reducedMotion() || document.documentElement.dataset.window === "inactive" || document.documentElement.dataset.glass === "off") return;
      ripples.push({ x: x / window.innerWidth, y: y / window.innerHeight, born: performance.now() / 1000, strength });
      if (ripples.length > MAX_RIPPLES) ripples.shift();
      redraw();
    };
    // a trail of small rings while the pointer moves (one per 70 ms or 40 px), a strong one on press
    const onMove = (e: PointerEvent) => {
      if (over(e, NO_RINGS)) return;
      const t = performance.now();
      if (last && t - last.t < 70 && Math.hypot(e.clientX - last.x, e.clientY - last.y) < 40) return;
      const speed = last ? Math.min(1, Math.hypot(e.clientX - last.x, e.clientY - last.y) / Math.max(16, t - last.t) / 1.5) : 0.4;
      last = { x: e.clientX, y: e.clientY, t };
      add(e.clientX, e.clientY, 0.35 + 0.45 * speed);
    };
    const onDown = (e: PointerEvent) => {
      if (over(e, NO_RINGS) || over(e, CONTROL)) return;
      add(e.clientX, e.clientY, 1.4);
    };
    const onResize = () => {
      size();
      redraw();
    };

    size();
    colours();
    redraw();
    // the theme or the glass switch changed: repaint the scene in the new tones
    const watch = new MutationObserver(restyle);
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ["data-appearance", "data-glass"] });
    window.addEventListener("pointermove", onMove, { passive: true });
    window.addEventListener("pointerdown", onDown, { passive: true });
    window.addEventListener("resize", onResize);
    return () => {
      cancelAnimationFrame(raf);
      watch.disconnect();
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("resize", onResize);
      // the context stays with the canvas (a remount reuses it); it goes when the canvas does
    };
  }, []);

  return <canvas ref={canvas} className="liquid-backdrop" aria-hidden="true" />;
}
