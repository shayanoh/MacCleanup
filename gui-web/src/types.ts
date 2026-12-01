// Mirrors `src/bridge` in the Rust crate (serde shapes). Change both together.

export type MarkView = "unmarked" | "marked" | "covered";

export interface RowView {
  id: string;
  name: string;
  is_dir: boolean;
  size: number;
  disk: number;
  frees: number | null;
  mtime: number;
  mark: MarkView;
  queued: boolean;
}

export interface ExplorerView {
  path: string;
  can_go_up: boolean;
  scanning: boolean;
  total_rows: number;
  rows: RowView[];
}

export interface DialogView {
  id: number;
  kind: string;
  needs_y: boolean;
  items: number;
  commands: number;
}

export interface Snapshot {
  seq: number;
  screen: "explorer";
  free_now: number;
  notice: string | null;
  dialog: DialogView | null;
  explorer: ExplorerView;
}

export type Command =
  | { type: "open_folder"; id: string }
  | { type: "up" }
  | { type: "toggle_mark"; page: string; id: string }
  | { type: "commands_shown"; dialog: number }
  | { type: "to_irreversible"; dialog: number }
  | { type: "confirm"; dialog: number; explicit: boolean };
