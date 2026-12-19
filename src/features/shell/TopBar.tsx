import { CommandButton } from "./CommandButton";
import type { Action } from "./commands";
import { DynamicMenu } from "../motion/DynamicMenu";
import { VIEWS } from "../investigations/InvestigationNav";
import type { NavBadge } from "../investigations/InvestigationNav";
import type { View } from "../session/session";
import type { ThemeSetting } from "../settings/theme";
import { AGENT_DEMO } from "../panels/flags";
import type { Panel } from "../panels/panels";
import { Icon, type IconName } from "../../ui/icons";

const THEMES: { value: ThemeSetting; label: string }[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" }
];

/** Top bar buttons for the pages that are not part of an investigation. */
export const PANEL_BUTTONS: [Panel, string, IconName][] = [
  ["guide", "Guide", "guide"],
  ["settings", "Settings", "settings"],
  ["notifications", "Notifications", "notifications"],
  ...(AGENT_DEMO ? ([["agent", "Agent chat", "agent"]] as [Panel, string, IconName][]) : [])
];

export interface TopBarProps {
  sidebarHidden: boolean;
  onToggleSidebar(): void;
  /** Show the "Go to" menu (the sidebar is hidden and there is something to go to). */
  showGoTo: boolean;
  panel: Panel | null;
  view: View;
  navBadges: Partial<Record<View, NavBadge>>;
  onView(v: View): void;
  unread: number;
  onOpenPanel(p: Panel): void;
  paletteOpen: boolean;
  actions: Action[];
  onOpenPalette(): void;
  onClosePalette(): void;
  theme: ThemeSetting;
  onTheme(t: ThemeSetting): void;
}

/** The window's top bar: sidebar toggle, pages, the ⌘K button and the appearance switch. */
export function TopBar({
  sidebarHidden,
  onToggleSidebar,
  showGoTo,
  panel,
  view,
  navBadges,
  onView,
  unread,
  onOpenPanel,
  paletteOpen,
  actions,
  onOpenPalette,
  onClosePalette,
  theme,
  onTheme
}: TopBarProps) {
  return (
    <header className="topbar" data-tauri-drag-region>
      <div className="topbar-start" data-tauri-drag-region>
        <button
          type="button"
          className="topbar-btn"
          aria-label={sidebarHidden ? "Show sidebar" : "Hide sidebar"}
          aria-expanded={!sidebarHidden}
          aria-controls="sidebar"
          title={`${sidebarHidden ? "Show" : "Hide"} sidebar (⌘\\)`}
          onClick={onToggleSidebar}
        >
          <Icon
            name={sidebarHidden ? "panel-left-open" : "panel-left-close"}
          />
        </button>
        {showGoTo && (
          <DynamicMenu
            label="Go to"
            title={
              panel
                ? (PANEL_BUTTONS.find(([p]) => p === panel)?.[1] ?? "Pages")
                : (VIEWS.find((v) => v.value === view)?.label ?? "Pages")
            }
            items={VIEWS.map((v) => ({
              id: v.value,
              label: v.label,
              icon: <Icon name={v.value} />,
              badge: navBadges[v.value]?.text,
              description: navBadges[v.value]?.label,
              current: !panel && view === v.value
            }))}
            onPick={(id) => onView(id as View)}
          />
        )}
        <span className="topbar-sep" aria-hidden="true" />
        <div className="topbar-actions" role="group" aria-label="Pages">
          {PANEL_BUTTONS.map(([p, label, icon]) => (
            <button
              key={p}
              type="button"
              className="topbar-btn"
              aria-label={
                p === "notifications" && unread > 0
                  ? `${label}, ${unread} new`
                  : label
              }
              aria-pressed={panel === p}
              title={p === "settings" ? `${label} (⌘,)` : label}
              onClick={() => onOpenPanel(p)}
            >
              <Icon name={icon} />
              {p === "notifications" && unread > 0 && (
                <span className="topbar-badge" aria-hidden="true">
                  {unread > 9 ? "9+" : unread}
                </span>
              )}
            </button>
          ))}
        </div>
      </div>
      <CommandButton
        open={paletteOpen}
        actions={actions}
        onOpen={onOpenPalette}
        onClose={onClosePalette}
      />
      <fieldset className="theme-pick">
        <legend className="visually-hidden">Appearance</legend>
        <div className="theme-switch">
          {THEMES.map((t) => (
            <label key={t.value} title={t.label}>
              <input
                type="radio"
                name="theme"
                value={t.value}
                checked={theme === t.value}
                onChange={() => onTheme(t.value)}
              />
              <Icon name={t.value} />
              <span className="theme-switch-label">{t.label}</span>
            </label>
          ))}
        </div>
      </fieldset>
    </header>
  );
}
