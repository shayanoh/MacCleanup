import { Channel, invoke } from "@tauri-apps/api/core";
import type { Transport } from "./transport";
import type { Snapshot } from "./types";

export const tauriTransport: Transport = {
  subscribe(cb) {
    const channel = new Channel<Snapshot>();
    channel.onmessage = cb;
    void invoke("start_snapshots", { onSnapshot: channel });
    // The app's thread ends when the window goes away.
    return () => {
      channel.onmessage = () => {};
    };
  },
  async send(command) {
    try {
      await invoke("command", { cmd: command });
    } catch (reason) {
      throw new Error(String(reason));
    }
  },
};
