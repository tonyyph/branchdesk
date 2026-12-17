import { ArrowRight, BookOpen, Database, GitBranch, Link2, NotebookPen, Radio, FileDown } from "lucide-react";
import { MarketingHeader } from "@/components/MarketingHeader";
import { HeroPhoto } from "@/components/HeroPhoto";
import { HeroMotion } from "@/components/HeroMotion";
import { CompareDemo } from "@/components/CompareDemo";
import { BrandMark } from "@/components/BrandMark";
import { primaryCta, releaseDetails, secondaryCta, verifiedFacts } from "@/content/release";

function Cta({ variant = "primary", label, href, external }: { variant?: "primary" | "secondary"; label: string; href: string; external: boolean }) {
  return (
    <a className={`button button-${variant}`} href={href} {...(external ? { rel: "noopener" } : {})}>
      {label}
      {variant === "primary" && <ArrowRight size={18} aria-hidden="true" />}
    </a>
  );
}

export default function Home() {
  const primary = primaryCta();
  const secondary = secondaryCta();
  const details = releaseDetails();

  return (
    <>
      <MarketingHeader />
      <main id="main">
        {/* ---- Hero ---------------------------------------------------------- */}
        <section className="hero" id="top" aria-labelledby="hero-title">
          <HeroPhoto />
          <HeroMotion />
          <div className="hero-inner">
            <p className="hero-kicker">A debugging workspace for macOS</p>
            <h1 id="hero-title" className="hero-title">
              <span className="hero-line">Debug two runs.</span> <span className="hero-line accent"><span className="hero-chunk">Find where</span> <span className="hero-chunk">they diverge.</span></span>
            </h1>
            <p className="hero-lede">Compare a working run with a failing one, then open the evidence at the first observed difference.</p>
            <div className="hero-actions">
              <a className="button button-ink" href={primary.href} {...(primary.external ? { rel: "noopener" } : {})}>
                {primary.label}
                <ArrowRight size={18} aria-hidden="true" />
              </a>
              {secondary && <Cta variant="secondary" {...secondary} />}
            </div>
            {details.length > 0 && <p className="hero-meta">{details.join(" · ")}</p>}
          </div>
        </section>

        {/* ---- Demo ---------------------------------------------------------- */}
        <section className="section section-demo" id="demo" aria-labelledby="demo-title">
          <div className="wrap">
            <header className="section-head">
              <p className="eyebrow">Interactive sample</p>
              <h2 id="demo-title">One response. Two rows.</h2>
              <p>The API sent one transaction. Follow the two runs to see where the second row appeared.</p>
            </header>
            <CompareDemo />
          </div>
        </section>

        {/* ---- Workflow ------------------------------------------------------ */}
        <section className="section" id="workflow" aria-labelledby="workflow-title">
          <div className="wrap">
            <header className="section-head">
              <h2 id="workflow-title">From reproduction to evidence</h2>
            </header>
            <ol className="steps">
              <li className="step">
                <div className="step-copy">
                  <span className="step-number" aria-hidden="true">1</span>
                  <h3>Bring in a run.</h3>
                  <p>
                    Capture live from an Android device or emulator, a booted iOS Simulator, a backend log file or a backend service, with{" "}
                    <strong>Record to disk</strong> on. Or import a JSON Lines run file. Each try of the flow becomes a run.
                  </p>
                </div>
                <figure className="step-visual visual-runs" aria-label="Illustration: a list of recorded runs">
                  <ul>
                    <li>
                      <Radio size={16} aria-hidden="true" />
                      <span className="v-name">Checkout, good</span>
                      <span className="v-meta">Android emulator · 214 events</span>
                    </li>
                    <li>
                      <Radio size={16} aria-hidden="true" />
                      <span className="v-name">Checkout, failing</span>
                      <span className="v-meta">Android emulator · 231 events</span>
                    </li>
                    <li>
                      <FileDown size={16} aria-hidden="true" />
                      <span className="v-name">nightly-api.jsonl</span>
                      <span className="v-meta">Imported run file · 1,082 events</span>
                    </li>
                  </ul>
                  <figcaption>Illustration with sample data</figcaption>
                </figure>
              </li>
              <li className="step">
                <div className="step-copy">
                  <span className="step-number" aria-hidden="true">2</span>
                  <h3>Compare what happened.</h3>
                  <p>
                    Branchdesk pairs the two runs by operation and step, ignores volatile fields such as times and ids, and jumps to the first row
                    that differs with <kbd>⌘J</kbd>. Rows above it are the last ones where both runs agree.
                  </p>
                </div>
                <figure className="step-visual visual-timeline" aria-label="Illustration: two runs aligned, with the first difference marked">
                  <div className="vt-row">
                    <code>history.response</code>
                    <span>1 transaction</span>
                    <span>1 transaction</span>
                  </div>
                  <div className="vt-row vt-first">
                    <code>cache.merge</code>
                    <span>1 transaction</span>
                    <span>2 transactions</span>
                  </div>
                  <div className="vt-row vt-changed">
                    <code>history.render</code>
                    <span>1 row</span>
                    <span>2 rows</span>
                  </div>
                  <figcaption>Illustration with sample data</figcaption>
                </figure>
              </li>
              <li className="step">
                <div className="step-copy">
                  <span className="step-number" aria-hidden="true">3</span>
                  <h3>Keep the evidence.</h3>
                  <p>
                    Pin the row and write a note next to it. A pin stays readable when the run or the code changes. Export the investigation as
                    Markdown: the preview is exactly the file that is saved, with secrets shown as <code>[REDACTED]</code>.
                  </p>
                </div>
                <figure className="step-visual visual-note" aria-label="Illustration: a pinned snapshot with a note">
                  <div className="vn-pin">
                    <code>cache.merge</code>
                    <span>Candidate · ids: 2 items</span>
                  </div>
                  <p className="vn-note">The response has one id. The merge appends it again on foreground; check the de-duplication key.</p>
                  <figcaption>Illustration with sample data</figcaption>
                </figure>
              </li>
            </ol>
          </div>
        </section>

        {/* ---- Capabilities -------------------------------------------------- */}
        <section className="section section-tint" id="capabilities" aria-labelledby="cap-title">
          <div className="wrap">
            <header className="section-head">
              <h2 id="cap-title">The context behind each run</h2>
              <p>Branchdesk only reads your repositories, devices and databases. It never changes them.</p>
            </header>
            <div className="caps">
              <article className="cap">
                <Link2 size={24} aria-hidden="true" className="cap-icon" />
                <h3>Follow the request</h3>
                <p>Lines that carry the same request id are linked across sources: the phone, the HTTP request you sent and the backend log.</p>
                <p className="cap-example">
                  <code>req_demo_7f3a</code> → mobile app · HTTP · backend
                </p>
              </article>
              <article className="cap">
                <Database size={24} aria-hidden="true" className="cap-icon" />
                <h3>Check the state</h3>
                <p>
                  Run read-only queries on PostgreSQL or SQLite, only when you press Run, always rolled back. Record the Git branch, HEAD and
                  uncommitted changes a run came from.
                </p>
                <p className="cap-example">
                  <GitBranch size={14} aria-hidden="true" /> Pinned rows keep the query, its parameters, the time and the environment.
                </p>
              </article>
              <article className="cap">
                <NotebookPen size={24} aria-hidden="true" className="cap-icon" />
                <h3>Keep the investigation readable</h3>
                <p>
                  Notes sit next to the evidence. A retest checks a fixed build against the good run&apos;s values; anything missing is
                  inconclusive, never a pass.
                </p>
                <p className="cap-example">Export a Markdown handoff for QA, with the steps, the build and the evidence.</p>
              </article>
            </div>
          </div>
        </section>

        {/* ---- Guide --------------------------------------------------------- */}
        <section className="section" id="guide" aria-labelledby="guide-title">
          <div className="wrap wrap-narrow">
            <header className="section-head">
              <h2 id="guide-title">Start with a sample</h2>
            </header>
            <ol className="guide-steps">
              <li>
                <strong>Try the demo above.</strong> Jump to the difference, open both snapshots and pin the one that shows the bug.
              </li>
              <li>
                <strong>In the app, press Open sample.</strong> It opens a good run and a bad run that ship with Branchdesk. Press{" "}
                <em>Jump to first difference</em> (<kbd>⌘J</kbd>), then <em>Pin and add note</em>. The Get started checklist takes about five
                minutes.
              </li>
              <li>
                <strong>Connect your own sources.</strong> The guide covers live capture, run files, HTTP, databases, Git and retests.
              </li>
            </ol>
            <p>
              <a className="text-link" href={verifiedFacts.guideUrl} rel="noopener">
                <BookOpen size={18} aria-hidden="true" />
                Read the Branchdesk guide
              </a>
            </p>

            <h3 className="faq-title">Questions</h3>
            <div className="faq">
              <details>
                <summary>Which macOS versions are supported?</summary>
                <p>macOS {verifiedFacts.minimumMacOS} or later. The builds tested so far are for Macs with Apple silicon.</p>
              </details>
              <details>
                <summary>Can I try it without connecting a device?</summary>
                <p>
                  Yes. The demo on this page uses sample data, and the app ships with a sample investigation you can open from the welcome window.
                </p>
              </details>
              <details>
                <summary>What data does Branchdesk keep locally?</summary>
                <p>
                  Everything stays on your Mac, in Branchdesk&apos;s data folder. There is no account and no server. Passwords and secret header
                  values are kept only in the macOS Keychain, and values that look like secrets are replaced with <code>[REDACTED]</code> before
                  they are stored, shown or exported.
                </p>
              </details>
              <details>
                <summary>Can I use a captured run in Compare?</summary>
                <p>
                  Yes. Turn on <strong>Record to disk</strong> while you capture live. When you stop, the run is kept, and you can pick it under
                  Runs and press <em>Compare these runs</em>.
                </p>
              </details>
              <details>
                <summary>Can I download it?</summary>
                <p>
                  Not yet. There is no public build. Follow the{" "}
                  <a className="text-link text-link-inline" href={verifiedFacts.releaseNotesUrl} rel="noopener">
                    release notes
                  </a>{" "}
                  for news.
                </p>
              </details>
            </div>
          </div>
        </section>

        {/* ---- Final CTA ----------------------------------------------------- */}
        <section className="final" aria-labelledby="final-title">
          <div className="wrap final-inner">
            <BrandMark size={72} />
            <h2 id="final-title">Bring your next investigation into focus.</h2>
            <div className="hero-actions">
              <Cta {...primary} />
              {secondary && <Cta variant="secondary" {...secondary} />}
            </div>
          </div>
        </section>
      </main>

      <footer className="site-footer">
        <div className="wrap footer-inner">
          <div className="footer-brand">
            <BrandMark size={24} />
            <span>Branchdesk</span>
            <p>Compare runs and keep the evidence, on your Mac.</p>
          </div>
          <nav aria-label="Footer">
            <ul className="footer-links">
              <li>
                <a href={verifiedFacts.guideUrl} rel="noopener">
                  Guide
                </a>
              </li>
              <li>
                <a href={verifiedFacts.releaseNotesUrl} rel="noopener">
                  Release notes
                </a>
              </li>
              <li>
                <a href={verifiedFacts.supportUrl} rel="noopener">
                  Support
                </a>
              </li>
              <li>
                <a href={verifiedFacts.privacyUrl} rel="noopener">
                  Privacy
                </a>
              </li>
              <li>
                <a href={verifiedFacts.repoUrl} rel="noopener">
                  Source
                </a>
              </li>
            </ul>
          </nav>
        </div>
      </footer>
    </>
  );
}
