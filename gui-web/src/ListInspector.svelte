<script lang="ts">
  import { humanSize, maybeSize } from "./format";
  import Grip from "./Grip.svelte";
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

<!-- A path wraps after a slash, not in the middle of a name. -->
{#snippet path(text: string)}
  {#each text.split("/") as part, i (i)}{#if i}/<wbr />{/if}{part}{/each}
{/snippet}

{#snippet figure(name: string, bytes: number, kind = "")}
  <div class={kind} class:zero={bytes === 0}>
    <dt>{name}</dt>
    <dd>{humanSize(bytes)}</dd>
  </div>
{/snippet}

<aside class="inspector" aria-label="Details">
  {#if header || detail}<Grip />{/if}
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
    {@const space = detail.space}
    <div class="in s-{detail.safety}">
      <h2>{detail.name}</h2>
      <div class="path">{@render path(detail.path)}</div>
      <span class="chip">{label[detail.safety]}</span>
      {#if detail.note}<p class="note">{detail.note}</p>{/if}
      {#if detail.locked}<p class="note">{detail.locked}</p>{/if}
      {#if detail.mark === "covered"}
        <p class="note">
          A folder above it is marked, so it goes with that one.
        </p>
      {/if}

      <section>
        <h3>Space</h3>
        {#if space.kind === "measured"}
          <dl class="figures">
            {@render figure("Frees now", space.frees_now, "lead")}
            {@render figure("Held by snapshots", space.snapshots)}
            {@render figure("Shared elsewhere, stays", space.shared_outside)}
            {@render figure("Shared inside", space.shared_inside)}
            {@render figure("Saved by cloning", space.saved)}
          </dl>
        {:else if space.kind === "outside"}
          <dl class="figures">
            {@render figure("Frees about", space.disk, "lead")}
          </dl>
          <p>Outside the scan: a plain size, clones not checked.</p>
        {:else}
          <p>Still scanning, {space.files} files so far.</p>
        {/if}
        {#if detail.any_marked}
          <dl class="figures">
            <div class="total">
              <dt>Everything marked frees</dt>
              <dd>{maybeSize(detail.set_frees)}</dd>
            </div>
          </dl>
        {/if}
      </section>

      <section>
        <h3>Comes back</h3>
        <p>{detail.regen}</p>
      </section>

      {#if detail.command !== null}
        <section>
          <h3>Cleaned with</h3>
          <code>{detail.command}</code>
          <p class="via">via {@render path(detail.program ?? "")}</p>
        </section>
      {/if}

      {#if detail.holders.length}
        <section>
          <h3>Shared with</h3>
          <p>These also hold this data. {unmarked} not marked.</p>
          <ul class="holders">
            {#each detail.holders as h (h.path)}
              <li class:marked={h.mark !== "unmarked"}>
                <i aria-hidden="true">{h.mark === "unmarked" ? "○" : "●"}</i>
                <span class="where">{@render path(h.path)}</span>
                <span class="size">{humanSize(h.disk)}</span>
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
        </section>
      {/if}

      <div class="actions">
        <button
          class="btn wide {detail.mark === 'unmarked' ? 'primary' : ''}"
          disabled={detail.locked !== null || detail.mark === "covered"}
          onclick={() => send({ type: "toggle_mark", page, id: detail.id })}
        >
          {detail.mark === "unmarked" ? "Mark for cleanup" : "Unmark"}
        </button>
        <button
          class="btn wide"
          disabled={line?.kind === "row" && !line.can_show}
          onclick={() => send({ type: "show_in_explorer", id: detail.id })}
        >
          Show in Explorer
        </button>
      </div>
    </div>
  {/if}
</aside>
