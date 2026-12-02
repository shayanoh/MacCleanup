<script lang="ts">
  import { humanSize, maybeSize } from "./format";
  import type { LineView, ListView, PageName, Send } from "./types";

  let {
    list,
    line,
    page,
    send,
  }: {
    list: ListView;
    /** The line the page has selected, if it is still listed. */
    line: LineView | null;
    page: PageName;
    send: Send;
  } = $props();

  // A selected header wins over details still on their way out.
  let header = $derived(line && line.kind !== "row" ? line : null);
  let detail = $derived(header ? null : list.detail);
  let unmarked = $derived(
    detail?.holders.filter((h) => h.mark === "unmarked").length ?? 0,
  );
  const label = {
    safe: "Safe to remove",
    caution: "Needs your call",
    guard: "Protected",
  };
</script>

<aside class="inspector" aria-label="Details">
  {#if header}
    <div class="in">
      <h2>{header.title}</h2>
      <p>
        {header.kind === "section"
          ? "Marking this marks every folder in this section."
          : "Marking this marks every folder here."}
      </p>
    </div>
  {:else if detail}
    <div class="in s-{detail.safety}">
      <h2>{detail.name}</h2>
      <div class="path">{detail.path}</div>
      <span class="chip">{label[detail.safety]}</span>
      <p>comes back: {detail.regen}</p>
      {#if detail.command !== null}
        <p>cleaned with: <code>{detail.command}</code></p>
        <p class="path">via {detail.program}</p>
      {/if}
      {#if detail.note}<p class="note">{detail.note}</p>{/if}
      {#if detail.space.kind === "measured"}
        <p>
          frees now {humanSize(detail.space.frees_now)}, held by snapshots
          {humanSize(detail.space.snapshots)}
        </p>
        <p>
          shared with other places {humanSize(detail.space.shared_outside)} (stays)
        </p>
        <p>
          shared inside {humanSize(detail.space.shared_inside)}, cloning inside
          saves {humanSize(detail.space.saved)}
        </p>
      {:else if detail.space.kind === "outside"}
        <p>
          outside the scan: deleting it frees about
          {humanSize(detail.space.disk)} (plain size, clones not checked)
        </p>
      {:else}
        <p>still scanning, {detail.space.files} files so far</p>
      {/if}
      {#if detail.any_marked}
        <p>
          <b>with everything you marked: frees {maybeSize(detail.set_frees)}</b>
        </p>
      {/if}
      {#if detail.holders.length}
        <p><b>also holds this data ({unmarked} not marked)</b></p>
        <ul class="holders">
          {#each detail.holders as h (h.path)}
            <li>
              <span>{h.mark === "unmarked" ? "○" : "●"} {h.path}</span>
              <span>{humanSize(h.disk)}</span>
            </li>
          {/each}
        </ul>
        {#if detail.can_relate}
          <button
            class="btn wide"
            onclick={() => send({ type: "mark_related", id: detail.id })}
          >
            Mark related
          </button>
        {/if}
      {/if}
      {#if detail.locked}<p class="note">{detail.locked}</p>{/if}
      {#if detail.mark === "covered"}
        <p class="note">
          A folder above it is marked, so it goes with that one.
        </p>
      {/if}
      <button
        class="btn wide {detail.mark === 'unmarked' ? 'primary' : ''}"
        disabled={detail.locked !== null || detail.mark === "covered"}
        onclick={() => send({ type: "toggle_mark", page, id: detail.id })}
      >
        {detail.mark === "unmarked" ? "Mark for cleanup" : "Unmark"}
      </button>
      <button
        class="btn wide"
        onclick={() => send({ type: "show_in_explorer", id: detail.id })}
      >
        Show in Explorer
      </button>
    </div>
  {/if}
</aside>
