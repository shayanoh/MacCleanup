<script lang="ts">
  import { onMount } from "svelte";
  import { humanSize, maybeSize } from "./format";
  import { squarify } from "./squarify";
  import type { RowView } from "./types";

  let {
    rows,
    gliding,
    moving,
    selected,
    hovered,
    onhover,
    onclick,
    onopen,
    plain = false,
  }: {
    rows: RowView[];
    /** Sizes are still coming in: boxes glide to them. */
    gliding: boolean;
    /** A change of folder is being played: nothing may cover it. */
    moving: boolean;
    selected: string | null;
    hovered: string | null;
    onhover: (key: string | null) => void;
    onclick: (row: RowView, event: MouseEvent) => void;
    onopen: (row: RowView) => void;
    /** Only names and sizes: nothing here is on the Mac's disk to be freed. */
    plain?: boolean;
  } = $props();

  let width = $state(0);
  let height = $state(0);
  let settled = $state(false);
  let tip = $state<{ row: RowView; x: number; y: number } | null>(null);

  const PAD = 6;
  const GAP = 2;
  const KID_TOP = 46;

  let tiles = $derived(
    squarify(
      [...rows]
        .sort((a, b) => b.disk - a.disk)
        .map((row) => ({ row, v: row.disk })),
      PAD,
      PAD,
      width - PAD * 2,
      height - PAD * 2,
      // A sliver draws as a stray edge; the list still has the row.
    ).filter((t) => t.w >= 12 && t.h >= 12),
  );

  function kids(row: RowView, w: number, h: number) {
    if (!row.kids.length || w <= 200 || h <= 130) return [];
    return squarify(
      row.kids.map((k) => ({ ...k, v: k.disk })),
      8,
      KID_TOP,
      w - 16,
      h - KID_TOP - 8,
    );
  }

  // The tiles settle in once, when the map first appears.
  onMount(() => {
    requestAnimationFrame(() => requestAnimationFrame(() => (settled = true)));
  });

  function leave() {
    tip = null;
    onhover(null);
  }
</script>

<div
  class="map"
  class:in={settled}
  class:gliding
  role="group"
  aria-label="Folder sizes"
  bind:clientWidth={width}
  bind:clientHeight={height}
>
  {#each tiles as t, i (t.row.key)}
    {@const w = t.w - GAP * 2}
    {@const h = t.h - GAP * 2}
    <!-- The list below is the keyboard way to the same rows. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="tile {t.row.safety}"
      class:marked={t.row.mark !== "unmarked"}
      class:sel={selected === t.row.key}
      class:hov={hovered === t.row.key}
      class:small={t.w < 130 || t.h < 62}
      class:tiny={t.w < 74 || t.h < 40}
      data-name={t.row.name}
      style:left="{t.x + GAP}px"
      style:top="{t.y + GAP}px"
      style:width="{Math.max(w, 0)}px"
      style:height="{Math.max(h, 0)}px"
      style:--i={i}
      onclick={(e) => onclick(t.row, e)}
      ondblclick={() => onopen(t.row)}
      onmouseenter={() => onhover(t.row.key)}
      onmousemove={(e) => (tip = { row: t.row, x: e.clientX, y: e.clientY })}
      onmouseleave={leave}
    >
      <div class="n">{t.row.name}</div>
      <div class="s">{humanSize(t.row.disk)}</div>
      <span class="check">✓</span>
      {#each kids(t.row, w, h) as k, n (n)}
        <div
          class="kid {k.safety}"
          data-kid={k.name}
          class:tiny={k.w < 90 || k.h < 34}
          style:left="{k.x + GAP}px"
          style:top="{k.y + GAP}px"
          style:width="{Math.max(k.w - GAP * 2, 0)}px"
          style:height="{Math.max(k.h - GAP * 2, 0)}px"
        >
          <span>{k.name}</span>
        </div>
      {/each}
    </div>
  {/each}
</div>

<!-- A box that went away under the pointer says nothing more. -->
{#if !moving && tip && rows.some((r) => r.key === tip?.row.key)}
  <div
    class="tip on"
    style:left="{Math.min(tip.x + 14, window.innerWidth - 280)}px"
    style:top="{tip.y + 16}px"
  >
    <b>{tip.row.name}</b>
    {#if plain}
      <span>{humanSize(tip.row.size)}</span>
    {:else}
      <span>
        {humanSize(tip.row.size)} of files, {humanSize(tip.row.disk)} on disk
      </span>
      <br />
      <span>
        {tip.row.safety === "guard"
          ? "Cannot be removed"
          : `Deleting it frees ${maybeSize(tip.row.frees)}`}
      </span>
    {/if}
  </div>
{/if}
