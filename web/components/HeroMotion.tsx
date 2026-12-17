"use client";
// Very light scroll parallax on the hero photo (the photo has no separate
// cloud layer to animate). Off with Reduced Motion, while the hero is off
// screen, and when the tab is hidden. Renders nothing.
import { useEffect } from "react";

export function HeroMotion() {
  useEffect(() => {
    const hero = document.querySelector<HTMLElement>(".hero");
    if (!hero) return;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)");
    let onScreen = true;
    let frame = 0;
    const paint = () => {
      frame = 0;
      const shift = reduce.matches || !onScreen ? 0 : Math.min(window.scrollY, hero.offsetHeight) * 0.12;
      hero.style.setProperty("--hero-shift", `${shift.toFixed(1)}px`);
    };
    const onScroll = () => {
      if (!frame && onScreen && !document.hidden) frame = requestAnimationFrame(paint);
    };
    const io = new IntersectionObserver(([e]) => {
      onScreen = !!e?.isIntersecting;
    });
    io.observe(hero);
    window.addEventListener("scroll", onScroll, { passive: true });
    reduce.addEventListener("change", paint);
    return () => {
      io.disconnect();
      window.removeEventListener("scroll", onScroll);
      reduce.removeEventListener("change", paint);
      if (frame) cancelAnimationFrame(frame);
    };
  }, []);
  return null;
}
