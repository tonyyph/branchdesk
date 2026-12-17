"use client";
// Open header that sits on the hero sky: brand left, section links centred,
// the guide on the right (the hero already carries the demo CTA). On small
// screens the links sit in a <details> menu: it opens without JavaScript;
// with it, Escape and choosing a link close it and focus returns to the button.
import { useEffect, useRef } from "react";
import { ArrowUpRight, Menu, X } from "lucide-react";
import { verifiedFacts } from "@/content/release";
import { BrandMark } from "./BrandMark";

const LINKS = [
  { href: "#demo", label: "Demo" },
  { href: "#workflow", label: "Workflow" },
  { href: "#guide", label: "Guide" },
];

export function MarketingHeader() {
  const menu = useRef<HTMLDetailsElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const m = menu.current;
      if (e.key === "Escape" && m?.open) {
        m.open = false;
        m.querySelector("summary")?.focus();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  const closeMenu = () => {
    const m = menu.current;
    if (m) m.open = false;
  };

  return (
    <header className="site-header">
      <nav className="topnav" aria-label="Main">
        <a className="topnav-brand" href="#top" aria-label="Branchdesk, back to top">
          <BrandMark size={28} />
          <span>Branchdesk</span>
        </a>
        <ul className="topnav-links">
          {LINKS.map((l) => (
            <li key={l.href}>
              <a href={l.href}>{l.label}</a>
            </li>
          ))}
        </ul>
        <a className="topnav-action" href={verifiedFacts.guideUrl} rel="noopener">
          User guide
          <ArrowUpRight size={16} aria-hidden="true" />
        </a>
        <details className="topnav-menu" ref={menu}>
          <summary aria-label="Menu">
            <Menu className="icon-open" size={22} aria-hidden="true" />
            <X className="icon-close" size={22} aria-hidden="true" />
          </summary>
          <div className="topnav-panel">
            <ul>
              {LINKS.map((l) => (
                <li key={l.href}>
                  <a href={l.href} onClick={closeMenu}>
                    {l.label}
                  </a>
                </li>
              ))}
              <li>
                <a href={verifiedFacts.guideUrl} rel="noopener" onClick={closeMenu}>
                  User guide
                  <ArrowUpRight size={16} aria-hidden="true" />
                </a>
              </li>
            </ul>
          </div>
        </details>
      </nav>
    </header>
  );
}
