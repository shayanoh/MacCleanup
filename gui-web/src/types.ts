// Mirrors `src/bridge` in the Rust crate (serde shapes). Change both together.

export type MarkView = "unmarked" | "marked" | "covered";
export type Safety = "safe" | "caution" | "guard";
export type SortKey =
  | "name"
  | "size"
  | "disk"
  | "frees"
  | "modified"
  // Docker's columns
  | "last_used"
  | "created";
export type PageName =
  | "home"
  | "time_machine"
  | "explorer"
  | "tobedeleted"
  | "caches"
  | "runtimes"
  | "uninstall"
  | "leftovers"
  | "docker";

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
  /** A row another page asked to select; apply once per `seq`. */
  focus: { key: string; seq: number } | null;
  back: PageName | null;
  /** Where the space of the inspected row would go, while it is listed. */
  detail: ExplorerDetail | null;
}

export interface ExplorerDetail {
  /** The row's `key`. */
  key: string;
  frees_now: number;
  snapshots: number;
  shared_outside: number;
  shared_inside: number;
  saved: number;
  /** False while the folder is still being scanned. */
  complete: boolean;
}

export interface HomeView {
  /** The whole volume; 0 when unknown. */
  total: number;
  free: number;
  /** The scan root's part of the used space. */
  yours: number;
  yours_label: string;
  /** The part of `yours` that local snapshots also hold. */
  also: number;
  other: number;
  scanning: boolean;
  files: number;
  bytes: number;
  disk: number;
  /** Folders the scan could not read. */
  denied: number;
  folders: {
    id: string;
    name: string;
    size: number;
    disk: number;
    /** Of the biggest folder's on-disk size, 0 to 1. */
    share: number;
  }[];
  reminders: { page: PageName; text: string }[];
}

export interface TimeMachineView {
  /** Empty while the list is unread or could not be read. */
  headline: string;
  also: string | null;
  work: WorkView | null;
  free_now: number;
  free_start: number;
  settling: boolean;
  count: number;
  marked: number;
  rows: {
    id: string;
    when: string;
    kind: string;
    markable: boolean;
    marked: boolean;
    state:
      | "blank"
      | "not_measured"
      | "queued"
      | "waiting"
      | "measuring"
      | "measured";
    text: string;
  }[];
  empty: string | null;
  failed: boolean;
}

export interface ReviewView {
  /** Only when the review deletes snapshots. */
  snapshots: {
    items: number;
    measured: string | null;
    note: string;
    only: boolean;
  } | null;
  /** Only when the review holds Docker commands. */
  docker: {
    frees: number | null;
    items: number;
    trim: number | null;
    only: boolean;
  } | null;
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
    /** Said instead of "frees up to": what a snapshot holds, if measured. */
    figure: string | null;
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
      /** How long the running command has run. */
      running: string | null;
      /** Why it may be waiting. */
      hint: string | null;
      cancelling: boolean;
    }
  | {
      kind: "finish";
      moved: number;
      emptied: number;
      /** Truly freed this session. */
      freed: number;
      free_before: number;
      free_after: number;
      /** Free space is still watched after a delete; `free_after` follows. */
      settling: boolean;
      failures: number;
      first_failure: string | null;
      commands: {
        line: string;
        ok: boolean;
        cancelled: boolean;
        note: string;
        /** Said under a command that failed on a lock. */
        hint: string | null;
      }[];
      can_retry: boolean;
      /** `Docker.raw` on the Mac before and after Docker commands. */
      vm_disk: [number, number] | null;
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

export interface WorkView {
  phase: string;
  done: number;
  total: number;
}

export interface StatusView {
  scanning: boolean;
  files: number;
  tools: WorkView | null;
  apps: WorkView | null;
  building: WorkView | null;
  fda_missing: boolean;
  root_note: string | null;
}

export interface TabView {
  key: string;
  title: string;
  items: number;
  disk: number;
  marked: number;
}

export interface ListView {
  tabs: TabView[];
  tab: string | null;
  sort: SortKey;
  reversed: boolean;
  filter: string;
  items: number;
  size: number;
  disk: number;
  shown: number;
  lines: LineView[];
  more: number;
  empty: string | null;
  detail: DetailView | null;
  graph: GraphGroupView[];
}

export interface GraphGroupView {
  id: string;
  label: string;
  size: number;
  disk: number;
  frees: number | null;
  weight: number;
  safety: Safety;
  marked: boolean;
  selected: boolean;
}

export interface DetailView {
  id: string;
  name: string;
  path: string;
  safety: Safety;
  regen: string;
  note: string | null;
  command: string | null;
  program: string | null;
  mark: MarkView;
  locked: string | null;
  space: SpaceViewOut;
  set_frees: number | null;
  any_marked: boolean;
  holders: { path: string; disk: number; mark: MarkView }[];
  can_relate: boolean;
}

export type SpaceViewOut =
  | {
      kind: "measured";
      frees_now: number;
      snapshots: number;
      shared_outside: number;
      shared_inside: number;
      saved: number;
    }
  | { kind: "outside"; disk: number }
  | { kind: "scanning"; files: number };

export type LineView =
  | {
      kind: "section";
      id: string;
      section: string;
      title: string;
      disk: number;
      marked: number;
      frees: number | null;
      waiting: boolean;
    }
  | {
      kind: "group";
      id: string;
      title: string;
      subtitle: string;
      hits: number[];
      open: boolean;
      items: number;
      marked: number;
      size: number;
      disk: number;
      frees: number | null;
      mtime: number;
      apple: boolean;
      running: boolean;
    }
  | {
      kind: "row";
      id: string;
      name: string;
      hits: number[];
      safety: Safety;
      is_dir: boolean;
      can_show: boolean;
      command: string | null;
      regen: string;
      mark: MarkView;
      locked: "running" | "apple" | null;
      kept: boolean;
      queued: boolean;
      scanning: number | null;
      size: number;
      disk: number;
      frees: number | null;
      mtime: number;
      share: number;
    };

export interface DockerPageView {
  status: {
    reading: WorkView | null;
    error: string | null;
    warning: string | null;
    totals: {
      images: number;
      volumes: number;
      cache: number;
      in_use: number;
    } | null;
  };
  strip: {
    id: string;
    text: string;
    up_to: number;
    marked: boolean;
    auto: boolean;
  } | null;
  tabs: {
    key: string;
    title: string;
    items: number;
    size: number;
    marked: number;
  }[];
  tab: string;
  band: {
    id: string;
    title: string;
    count: number;
    size: number;
    marked: number;
    frees: number | null;
  } | null;
  lines: DockerLineView[];
  more: number;
  empty: string | null;
  sort: SortKey;
  reversed: boolean;
  filter: string;
  graph: GraphGroupView[];
  detail: DockerDetailView | null;
}

export interface DockerLineView {
  id: string;
  depth: number;
  kind: "image" | "layer" | "container" | "volume" | "cache";
  name: string;
  hits: number[];
  tags: string[];
  safety: Safety;
  open: boolean | null;
  markable: boolean;
  marked: boolean;
  refused: boolean;
  size: number | null;
  frees:
    { kind: "none" | "shared" } | { kind: "exact" | "at_most"; bytes: number };
  last_used: string;
  proxy: boolean;
  created: string;
  share: number | null;
  can_look: boolean;
}

export interface DockerDetailView {
  id: string;
  title: string;
  safety: Safety;
  lines: {
    tone:
      | "heading"
      | "id"
      | "text"
      | "dim"
      | "warn"
      | "good"
      | "bad"
      | "marked"
      | "blank";
    text: string;
  }[];
  markable: boolean;
  marked: boolean;
  refused: boolean;
  can_look: boolean;
  needed: boolean | null;
}

export interface BrowseView {
  label: string;
  /** The top first; the last is the folder shown. */
  crumbs: { id: string; name: string }[];
  loading: boolean;
  error: string | null;
  entries: {
    id: string;
    name: string;
    hits: number[];
    is_dir: boolean;
    size: number;
    mtime: number;
    share: number;
  }[];
  more: number;
  total: number;
  items: number;
  sort: SortKey;
  reversed: boolean;
  filter: string;
  empty: string | null;
}

export interface Snapshot {
  seq: number;
  screen: PageName;
  animate: boolean;
  free_now: number;
  notice: string | null;
  dialog: DialogView | null;
  status: StatusView;
  explorer: ExplorerView;
  /** Only on one of the four list pages. */
  list: ListView | null;
  /** Only on the Docker page. */
  docker: DockerPageView | null;
  /** The Docker page's file browser, in place of `docker` while open. */
  browse: BrowseView | null;
  /** Only on Home. */
  home: HomeView | null;
  /** Only on the Time Machine page. */
  time_machine: TimeMachineView | null;
  tray: {
    marked: number;
    frees: number | null;
    up_to: number;
    /** Marked Docker removals, and what they free inside Docker (never part
     * of `frees`). */
    docker: number;
    docker_frees: number | null;
    /** The VM-disk trim is marked: the most it can give back to the Mac. */
    trim: number | null;
    /** Marked snapshots; their figure (a floor, in words) is never part of
     * `frees`. */
    snapshots: number;
    snapshot_gain: string | null;
    snapshot_note: string | null;
  };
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
  | { type: "toggle_mark"; page: PageName; id: string }
  | { type: "set_fold"; id: string; open: boolean }
  | { type: "fold_all"; open: boolean }
  | { type: "rescan"; all: boolean }
  | { type: "set_tab"; tab: string }
  | { type: "inspect"; id: string | null }
  | { type: "mark_related"; id: string }
  | { type: "show_in_explorer"; id: string }
  | { type: "open_home_folder"; id: string }
  | { type: "mark_snapshots"; marked: boolean }
  | { type: "measure"; id: string | null }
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
  | { type: "ask_empty_all" }
  | { type: "mark_needed"; id: string; marked: boolean }
  | { type: "look_inside"; id: string }
  | { type: "browse_to"; id: string }
  | { type: "browse_back" };

export type Send = (command: Command) => Promise<void>;
