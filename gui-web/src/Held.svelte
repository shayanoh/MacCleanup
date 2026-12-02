<script lang="ts">
  import { date, humanSize } from "./format";
  import type { Send, Snapshot } from "./types";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();
  let held = $derived(snapshot.held);
</script>

<section class="main">
  <div class="top">
    <div class="crumbs"><span class="path">To Be Deleted</span></div>
    <div class="tools">
      <button
        class="btn danger"
        disabled={!held.items.length}
        onclick={() => send({ type: "ask_empty_all" })}
      >
        Empty “To Be Deleted”…
      </button>
    </div>
  </div>
  <div class="scroll">
    <div class="stats">
      <span>
        <b>{humanSize(held.disk)}</b>kept until you delete it for good
      </span>
    </div>
    {#each held.items as item (item.id)}
      <div class="held-item">
        <div>
          {item.name}
          <small>from {item.original}, moved {date(item.deleted_at)}</small>
        </div>
        <span>{humanSize(item.disk)}</span>
        <button
          class="btn"
          onclick={() => send({ type: "restore", id: item.id })}
        >
          Restore
        </button>
        <button
          class="btn danger"
          onclick={() => send({ type: "ask_delete_forever", id: item.id })}
        >
          Delete for good…
        </button>
      </div>
    {:else}
      <p class="empty">
        Nothing is waiting. What you move out of a folder lands here.
      </p>
    {/each}
  </div>
</section>
