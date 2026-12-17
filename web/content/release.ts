// Release state of the website: the single source for the hero, header and
// final CTAs. Change only this file when a build is published.
//
// - "demo-only":       no build for outside users yet; CTAs go to the on-page demo.
// - "beta-request":    only with a real destination that receives requests.
// - "public-download": a notarized build at a real URL.
//
// Optional fields are shown only when set; set them only when verified.

export type ReleaseState =
  | { kind: "demo-only" }
  | { kind: "beta-request"; requestUrl: string }
  | {
      kind: "public-download";
      downloadUrl: string;
      version?: string;
      architecture?: string;
      minimumMacOS?: string;
      sha256?: string;
      releaseNotesUrl?: string;
    };

/**
 * 2026-12-17: no public build. The first release candidate (0.1.0-beta.1,
 * Developer ID signed) is waiting for Apple notarization and is not published
 * (see docs/release-readiness.md). Keep "demo-only" until a notarized build
 * has a public URL.
 */
export const release: ReleaseState = { kind: "demo-only" };

/** Facts checked in the repo (tauri.conf.json, docs/user-guide.md). */
export const verifiedFacts = {
  minimumMacOS: "13",
  repoUrl: "https://github.com/tonyyph/branchdesk",
  guideUrl: "https://github.com/tonyyph/branchdesk/blob/master/docs/user-guide.md",
  privacyUrl: "https://github.com/tonyyph/branchdesk/blob/master/docs/user-guide.md#15-privacy-and-safety",
  releaseNotesUrl: "https://github.com/tonyyph/branchdesk/blob/master/docs/release-notes.md",
  supportUrl: "https://github.com/tonyyph/branchdesk/issues",
} as const;

export interface Cta {
  label: string;
  href: string;
  /** true when it leaves the page */
  external: boolean;
}

/** Primary CTA for the current release state; used by header, hero and final CTA. */
export function primaryCta(r: ReleaseState = release): Cta {
  switch (r.kind) {
    case "public-download":
      return { label: "Download for macOS", href: r.downloadUrl, external: true };
    case "beta-request":
      return { label: "Request beta access", href: r.requestUrl, external: true };
    case "demo-only":
      return { label: "Try interactive demo", href: "#demo", external: false };
  }
}

/** Secondary CTA: only when the primary one leaves the page. */
export function secondaryCta(r: ReleaseState = release): Cta | null {
  return r.kind === "demo-only" ? null : { label: "Explore the demo", href: "#demo", external: false };
}

/** Verified build details, shown next to a download CTA only. */
export function releaseDetails(r: ReleaseState = release): string[] {
  if (r.kind !== "public-download") return [];
  return [
    r.version && `Version ${r.version}`,
    r.architecture,
    r.minimumMacOS && `macOS ${r.minimumMacOS} or later`,
  ].filter((x): x is string => typeof x === "string" && x.length > 0);
}
