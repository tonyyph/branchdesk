// Line icons from Lucide (lucide.dev, ISC licence), bundled with the app —
// never loaded from a CDN. Decorative: the label next to each one names the
// action, so they are hidden from VoiceOver.
import {
  Activity,
  Bell,
  Bot,
  Settings,
  Command,
  Database,
  FileInput,
  FileDown,
  Folder,
  FolderOpen,
  GitBranch,
  GitCompareArrows,
  Globe,
  ListChecks,
  Monitor,
  Moon,
  NotebookPen,
  Pencil,
  Plus,
  Rows3,
  Search,
  SquarePen,
  Sun,
  type LucideIcon,
  PanelLeftOpen,
  PanelLeftClose
} from "lucide-react";

const ICONS = {
  compare: GitCompareArrows,
  runs: Rows3,
  notes: NotebookPen,
  git: GitBranch,
  live: Activity,
  http: Globe,
  db: Database,
  retest: ListChecks,
  export: FileDown,
  command: Command,
  search: Search,
  folder: Folder,
  "folder-open": FolderOpen,
  plus: Plus,
  pen: Pencil,
  "new-investigation": SquarePen,
  import: FileInput,
  system: Monitor,
  light: Sun,
  dark: Moon,
  "panel-left-open": PanelLeftOpen,
  "panel-left-close": PanelLeftClose,
  settings: Settings,
  notifications: Bell,
  agent: Bot
} satisfies Record<string, LucideIcon>;

export type IconName = keyof typeof ICONS;

export function Icon({
  name,
  className,
  size = 16
}: {
  name: IconName;
  className?: string;
  size?: number;
}) {
  const Glyph = ICONS[name];
  return (
    <Glyph
      className={className}
      size={size}
      strokeWidth={1.75}
      aria-hidden="true"
      focusable="false"
    />
  );
}

/** Welcome mark: two runs share one line, then part ways at the first
 *  difference. Drawn once when the page opens (no motion if reduced). */
export function BranchMark() {
  return (
    <svg
      className="branch-mark"
      width="168"
      height="72"
      viewBox="0 0 168 72"
      fill="none"
      aria-hidden="true"
      focusable="false"
    >
      <path className="branch-mark-trunk" d="M8 36H76" />
      <path className="branch-mark-good" d="M76 36C96 36 100 18 120 18H160" />
      <path className="branch-mark-bad" d="M76 36C96 36 100 54 120 54H160" />
      <circle className="branch-mark-fork" cx="76" cy="36" r="5" />
      <circle className="branch-mark-end good" cx="160" cy="18" r="3.5" />
      <circle className="branch-mark-end bad" cx="160" cy="54" r="3.5" />
    </svg>
  );
}
