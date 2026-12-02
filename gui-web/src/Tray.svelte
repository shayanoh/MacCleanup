<script lang="ts">
  import { count, humanSize, maybeSize } from "./format";
  import type { Send, Snapshot } from "./types";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();
  let tray = $derived(snapshot.tray);
</script>

<div
  class="tray"
  class:on={tray.marked > 0}
  role="region"
  aria-label="Selection"
>
  {#if tray.marked > 0}
    <div class="eq">
      <span class="gain">+{maybeSize(tray.frees)}</span>
      <span class="from">
        {tray.frees === null
          ? "working it out"
          : `${humanSize(snapshot.free_now)} free becomes ${humanSize(snapshot.free_now + tray.frees)}`}
      </span>
    </div>
    <span class="what">
      {count(tray.marked, "item")} marked{tray.up_to > 0
        ? `, up to ${humanSize(tray.up_to)} by tool commands`
        : ""}
    </span>
    <button class="btn primary" onclick={() => send({ type: "open_review" })}>
      Review
    </button>
  {/if}
</div>
