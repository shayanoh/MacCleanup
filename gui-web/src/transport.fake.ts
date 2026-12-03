import type { Transport } from "./transport";
import type { Command, RowView, Snapshot } from "./types";

/** What a browser test (or the dev loop) drives the page with. */
export interface FakeControl {
  push(snapshot: Snapshot): void;
  sent: Command[];
  /** The next command is refused with this reason. */
  failNext(reason: string): void;
}

declare global {
  interface Window {
    __fake?: FakeControl;
  }
}

const row = (
  id: string,
  name: string,
  disk: number,
  extra: Partial<RowView> = {},
): RowView => ({
  id,
  key: name,
  name,
  is_dir: true,
  size: disk,
  disk,
  frees: disk,
  mtime: 1_700_000_000,
  mark: "unmarked",
  queued: false,
  safety: "caution",
  kids: [],
  ...extra,
});

export const sample: Snapshot = {
  seq: 1,
  screen: "explorer",
  animate: true,
  free_now: 120_000_000_000,
  notice: null,
  dialog: null,
  status: {
    scanning: false,
    files: 0,
    tools: null,
    apps: null,
    building: null,
    fda_missing: false,
    root_note: null,
  },
  explorer: {
    sort: "disk",
    reversed: false,
    filter: "",
    path: "/Users/demo",
    can_go_up: false,
    scanning: false,
    total_rows: 4,
    rows: [
      row("1:0", "Developer", 60_000_000_000, {
        kids: [
          { name: "aurora", disk: 30_000_000_000, safety: "caution" },
          { name: "target", disk: 20_000_000_000, safety: "safe" },
        ],
      }),
      row("1:1", "Library", 25_000_000_000, { safety: "guard" }),
      row("1:2", ".cargo", 12_000_000_000, { safety: "safe" }),
      row("1:3", "notes.txt", 4096, { is_dir: false, size: 1200 }),
    ],
    focus: null,
    back: null,
    detail: null,
  },
  list: null,
  docker: null,
  browse: null,
  home: null,
  time_machine: null,
  tray: {
    marked: 0,
    frees: 0,
    up_to: 0,
    docker: 0,
    docker_frees: null,
    trim: null,
    snapshots: 0,
    snapshot_gain: null,
    snapshot_note: null,
  },
  gauge: {
    total: 494_000_000_000,
    free_now: 120_000_000_000,
    free_start: 120_000_000_000,
    pending: 8_000_000_000,
  },
  held: { items: [], disk: 0 },
};

export function fakeTransport(): Transport {
  let listener: ((s: Snapshot) => void) | null = null;
  let failure: string | null = null;
  const control: FakeControl = {
    sent: [],
    push: (s) => listener?.(s),
    failNext: (reason) => {
      failure = reason;
    },
  };
  window.__fake = control;
  return {
    subscribe(cb) {
      listener = cb;
      cb(sample);
      return () => {
        listener = null;
      };
    },
    async send(command) {
      control.sent.push(command);
      if (failure !== null) {
        const reason = failure;
        failure = null;
        throw new Error(reason);
      }
    },
  };
}
