import { Channel, invoke } from "@tauri-apps/api/core";
import type { Transport } from "./transport";
import type { Snapshot } from "./types";

// Each command runs as a task of its own in the app, so they are sent one
// after the other. A confirm does not hold the others back: it can sit behind
// the native question for as long as the person likes.
let last: Promise<unknown> = Promise.resolve();

export const tauriTransport: Transport = {
  subscribe(cb) {
    const channel = new Channel<Snapshot>();
    channel.onmessage = cb;
    void invoke("start_snapshots", { onSnapshot: channel });
    // The app's thread ends when another page subscribes.
    return () => {
      channel.onmessage = () => {};
    };
  },
  async send(command) {
    const run = last.then(() => invoke("command", { cmd: command }));
    if (command.type !== "confirm") last = run.catch(() => {});
    try {
      await run;
    } catch (reason) {
      throw new Error(String(reason));
    }
  },
};
