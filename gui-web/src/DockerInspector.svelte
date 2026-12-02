<script lang="ts">
  import Grip from "./Grip.svelte";
  import type { DockerDetailView, Send } from "./types";

  let { detail, send }: { detail: DockerDetailView | null; send: Send } =
    $props();

  const label = {
    safe: "Safe to remove",
    caution: "Needs your call",
    guard: "Protected",
  };
  let ids = $derived(detail?.lines.filter((l) => l.tone === "id") ?? []);
  let said = $derived(detail?.lines.filter((l) => l.tone !== "id") ?? []);
</script>

<aside class="inspector" aria-label="Details">
  {#if detail}
    <Grip />
    <div class="in s-{detail.safety}">
      <h2>{detail.title}</h2>
      {#each ids as l, i (i)}<div class="path">{l.text}</div>{/each}
      <span class="chip">{label[detail.safety]}</span>
      <div class="detail-lines">
        {#each said as l, i (i)}
          {#if l.tone === "heading"}
            <h3>{l.text}</h3>
          {:else if l.tone !== "blank"}
            <p class={l.tone}>{l.text}</p>
          {/if}
        {/each}
      </div>
      <div class="actions">
        {#if detail.marked || (detail.markable && !detail.refused)}
          <button
            class="btn wide {detail.marked ? '' : 'primary'}"
            onclick={() =>
              send({ type: "toggle_mark", page: "docker", id: detail.id })}
          >
            {detail.marked ? "Unmark" : "Mark for cleanup"}
          </button>
        {/if}
        {#if detail.needed !== null}
          <button
            class="btn wide"
            onclick={() =>
              send({
                type: "mark_needed",
                id: detail.id,
                marked: !detail.needed,
              })}
          >
            {detail.needed ? "Unmark them" : "Mark the containers it needs"}
          </button>
        {/if}
        {#if detail.can_look}
          <button
            class="btn wide"
            onclick={() => send({ type: "look_inside", id: detail.id })}
          >
            Look inside
          </button>
        {/if}
      </div>
    </div>
  {/if}
</aside>
