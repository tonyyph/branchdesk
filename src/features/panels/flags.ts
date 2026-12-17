// Build-time switches for pages that must not reach a release build.
//
// The Agent chat page has no agent behind it: it only shows a labelled example
// answer written from the investigation's data. It stays available in dev
// (`pnpm dev`, `pnpm web:dev`) and in tests, or in a build made with
// VITE_BRANCHDESK_AGENT_DEMO=1. A release `.app` (`vite build`, production
// mode) has no button, action, shortcut or menu item for it, and the bundler
// drops the page itself (both values below are replaced at build time).

/** Whether the build may show the Agent chat example page. */
export function agentDemoEnabled(env: { DEV?: boolean; VITE_BRANCHDESK_AGENT_DEMO?: string }): boolean {
  return env.DEV === true || env.VITE_BRANCHDESK_AGENT_DEMO === "1";
}

export const AGENT_DEMO: boolean =
  import.meta.env.DEV || import.meta.env.VITE_BRANCHDESK_AGENT_DEMO === "1";
