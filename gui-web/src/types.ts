// Mirrors `src/bridge` in the Rust crate (serde shapes). Change both together.

export type MarkView = "unmarked" | "marked" | "covered";
export type Safety = "safe" | "caution" | "guard";
export type SortKey = "name" | "size" | "disk" | "frees" | "modified";
export type PageName = "explorer" | "tobedeleted";

export interface KidView {
  name: string;
  disk: number;
  safety: Safety;
}

export interface RowView {
  id: string;
  /** Stable across relists and unique in the listing; for selection. */
  key: string;
  name: string;
  is_dir: boolean;
  size: number;
  disk: number;
  frees: number | null;
  mtime: number;
  mark: MarkView;
  queued: boolean;
  safety: Safety;
  kids: KidView[];
}

export interface ExplorerView {
  sort: SortKey;
  reversed: boolean;
  filter: string;
  path: string;
  can_go_up: boolean;
  scanning: boolean;
  total_rows: number;
  rows: RowView[];
}

export interface ReviewView {
  items: {
    path: string;
    size: number;
    disk: number;
    safety: Safety;
    needs_admin: boolean;
  }[];
  more: number;
  commands: {
    tool: string;
    line: string;
    program: string;
    up_to: number;
    warn: string | null;
    can_force: boolean;
    force: boolean;
  }[];
  size: number;
  disk: number;
  frees: number | null;
  free_now: number;
  problems: string[];
  commands_shown: boolean;
}

export type DialogBody =
  | ({ kind: "review" } & ReviewView)
  | ({ kind: "irreversible" } & ReviewView)
  | {
      kind: "confirm_forever";
      name: string | null;
      count: number;
      disk: number;
    }
  | {
      kind: "deleting";
      phase: "moving" | "deleting" | "command";
      done: number;
      total: number;
      disk: number;
      of: number;
      current: string;
      last_line: string | null;
      cancelling: boolean;
    }
  | {
      kind: "finish";
      moved: number;
      emptied: number;
      free_before: number;
      free_after: number;
      failures: number;
      first_failure: string | null;
      commands: {
        line: string;
        ok: boolean;
        cancelled: boolean;
        note: string;
      }[];
      can_retry: boolean;
    }
  | { kind: "notice"; text: string }
  | { kind: "manual"; reason: string; lines: string[]; copied: boolean }
  | { kind: "quit_warning"; count: number; disk: number };

export type DialogView = { id: number; needs_y: boolean } & DialogBody;

export interface HeldItemView {
  id: string;
  name: string;
  original: string;
  size: number;
  disk: number;
  deleted_at: number;
}

export interface Snapshot {
  seq: number;
  screen: PageName;
  animate: boolean;
  free_now: number;
  notice: string | null;
  dialog: DialogView | null;
  explorer: ExplorerView;
  tray: { marked: number; frees: number | null };
  gauge: {
    total: number;
    free_now: number;
    free_start: number;
    pending: number;
  };
  held: { items: HeldItemView[]; disk: number };
}

export type Command =
  | { type: "open_folder"; id: string }
  | { type: "up" }
  | { type: "toggle_mark"; page: "explorer"; id: string }
  | { type: "commands_shown"; dialog: number }
  | { type: "to_irreversible"; dialog: number }
  | { type: "confirm"; dialog: number }
  | { type: "open_review" }
  | { type: "cancel" }
  | { type: "toggle_force" }
  | { type: "retry_forced" }
  | { type: "manual_copy" }
  | { type: "manual_ran" }
  | { type: "quit" }
  | { type: "set_sort"; by: SortKey }
  | { type: "set_filter"; text: string }
  | { type: "show"; page: PageName }
  | { type: "restore"; id: string }
  | { type: "ask_delete_forever"; id: string }
  | { type: "ask_empty_all" };

export type Send = (command: Command) => Promise<void>;
