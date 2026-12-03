<script lang="ts">
  import { count, humanSize, maybeSize } from "./format";
  import type { Send, Snapshot } from "./types";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();
  let tray = $derived(snapshot.tray);
  /** Marks that are neither Docker's nor snapshots: their figure is the
   * Mac's, and leads. */
  let mac = $derived(
    tray.marked - tray.docker - (tray.trim === null ? 0 : 1) - tray.snapshots,
  );
  let hasDocker = $derived(tray.docker > 0 || tray.trim !== null);
  let hasSnaps = $derived(tray.snapshots > 0);
  /** Their words stay in a narrow window: without them the figure would read
   * as space on the Mac. */
  let apart = $derived(hasDocker || hasSnaps);
  let figure = $derived.by(() => {
    if (mac > 0 || !apart)
      return {
        gain: `+${maybeSize(tray.frees)}`,
        from:
          tray.frees === null
            ? "working it out"
            : `${humanSize(snapshot.free_now)} free becomes ${humanSize(snapshot.free_now + tray.frees)}`,
      };
    if (tray.docker > 0)
      return {
        gain: maybeSize(tray.docker_frees),
        from: "freed inside Docker",
      };
    if (tray.trim !== null)
      return {
        gain: `≤ ${humanSize(tray.trim)}`,
        from: "back to the Mac, at most",
      };
    return {
      gain: tray.snapshot_gain ?? "not measured",
      from: "at least, by deleting the marked snapshots",
    };
  });
  let what = $derived.by(() => {
    const upTo =
      tray.up_to > 0 ? `, up to ${humanSize(tray.up_to)} by tool commands` : "";
    if (!apart) return `${count(tray.marked, "item")} marked${upTo}`;
    const items = count(tray.docker, "Docker item");
    const trim = tray.trim === null ? "" : "VM disk trim";
    const parts =
      mac > 0
        ? [
            `${count(mac, "item")} marked${upTo}`,
            tray.docker > 0 ? items : "",
            tray.docker > 0
              ? `${maybeSize(tray.docker_frees)} inside Docker`
              : "",
            trim,
          ]
        : tray.docker > 0
          ? [`${items} marked`, trim]
          : [trim && `${trim} marked`];
    return [...parts, tray.snapshot_note].filter(Boolean).join(" · ");
  });
</script>

<div
  class="tray"
  class:snaps={hasSnaps}
  class:on={tray.marked > 0}
  role="region"
  aria-label="Selection"
>
  {#if tray.marked > 0}
    <div class="eq">
      <span class="gain" class:words={figure.gain === "not measured"}>
        {figure.gain}
      </span>
      <span class="from" class:keep={apart}>{figure.from}</span>
    </div>
    <span class="what" class:keep={apart}>{what}</span>
    <button class="btn primary" onclick={() => send({ type: "open_review" })}>
      Review
    </button>
  {/if}
</div>
