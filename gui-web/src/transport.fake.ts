import type { Transport } from "./transport";
import type { Command, Snapshot } from "./types";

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

export const sample: Snapshot = {
  seq: 1,
  screen: "explorer",
  free_now: 120_000_000_000,
  notice: null,
  dialog: null,
  explorer: {
    path: "/Users/demo",
    can_go_up: false,
    scanning: false,
    total_rows: 2,
    rows: [
      {
        id: "1:0",
        name: "docs",
        is_dir: true,
        size: 5_000_000,
        disk: 6_000_000,
        frees: 6_000_000,
        mtime: 1_700_000_000,
        mark: "unmarked",
        queued: false,
      },
      {
        id: "1:1",
        name: "notes.txt",
        is_dir: false,
        size: 1200,
        disk: 4096,
        frees: 4096,
        mtime: 1_700_000_100,
        mark: "unmarked",
        queued: false,
      },
    ],
  },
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
