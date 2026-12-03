// The app's own shortcuts. None of them marks, confirms or deletes anything.

import type { Command, PageName, Snapshot } from "./types";

/**
 * What a key press asks for: a command, the filter box, or nothing. `pages`
 * is the sidebar from the top: `Cmd` and a digit is a place in it.
 */
export function shortcut(
  event: KeyboardEvent,
  snapshot: Snapshot,
  pages: PageName[],
): Command | "filter" | null {
  if (!event.metaKey || event.ctrlKey || event.altKey || snapshot.dialog)
    return null;
  const key = event.key.toLowerCase();
  if (key === "r") {
    if (snapshot.screen === "tobedeleted") return null;
    // Only where a folder is shown is there something smaller than all.
    const folder = snapshot.screen === "explorer" || !!snapshot.browse;
    return { type: "rescan", all: event.shiftKey || !folder };
  }
  if (event.shiftKey) return null;
  if (key === "f") return "filter";
  if (key === "d") return snapshot.tray.marked ? { type: "open_review" } : null;
  const page = /^[1-9]$/.test(key) ? pages[Number(key) - 1] : undefined;
  return page ? { type: "show", page } : null;
}
