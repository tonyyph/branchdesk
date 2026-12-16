/** Pages opened from the top bar; they stand in for the investigation view until a view is picked. */
export type Panel = "guide" | "settings" | "notifications" | "agent";

/** A status-bar message kept for the Notifications page (this launch only, never stored). */
export interface NoticeEntry {
  id: number;
  text: string;
  at: number;
}
