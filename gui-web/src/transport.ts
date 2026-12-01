import type { Command, Snapshot } from "./types";

/** The only way the page talks to the app: snapshots in, commands out. */
export interface Transport {
  /** Calls `cb` with every new snapshot; returns a function that stops it. */
  subscribe(cb: (snapshot: Snapshot) => void): () => void;
  /** Rejects with the app's reason when a command is refused. */
  send(command: Command): Promise<void>;
}
