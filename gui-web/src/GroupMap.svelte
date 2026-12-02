<script lang="ts">
  import { humanSize, maybeSize } from "./format";
  import { squarify } from "./squarify";
  import type { GraphGroupView } from "./types";

  let {
    groups,
    kind,
    selected,
    hovered,
    onhover,
    onpick,
  }: {
    groups: GraphGroupView[];
    kind: "treemap" | "bars";
    selected: string | null;
    hovered: string | null;
    onhover: (id: string | null) => void;
    onpick: (id: string) => void;
  } = $props();

  let width = $state(0);
  let height = $state(0);

  const PAD = 6;
  const GAP = 2;

  let tiles = $derived(
    squarify(
      [...groups]
        .sort((a, b) => b.weight - a.weight)
        .map((group) => ({ group, v: group.weight })),
      PAD,
      PAD,
      width - PAD * 2,
      height - PAD * 2,
    ).filter((t) => t.w >= 12 && t.h >= 12),
  );
  let max = $derived(Math.max(1, ...groups.map((g) => g.weight)));
  const chosen = (g: GraphGroupView) => g.selected || selected === g.id;
  const told = (g: GraphGroupView) =>
    `${g.label}: ${humanSize(g.disk)} on disk, deleting it frees ${maybeSize(g.frees)}`;
</script>

<!-- The list below is the keyboard way to the same groups. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
{#if kind === "treemap"}
  <div
    class="map in groups"
    role="group"
    aria-label="Group sizes"
    bind:clientWidth={width}
    bind:clientHeight={height}
  >
    {#each tiles as t (t.group.id)}
      <div
        class="tile {t.group.safety}"
        class:marked={t.group.marked}
        class:sel={chosen(t.group)}
        class:hov={hovered === t.group.id}
        class:small={t.w < 130 || t.h < 62}
        class:tiny={t.w < 74 || t.h < 40}
        data-name={t.group.label}
        title={told(t.group)}
        style:left="{t.x + GAP}px"
        style:top="{t.y + GAP}px"
        style:width="{Math.max(t.w - GAP * 2, 0)}px"
        style:height="{Math.max(t.h - GAP * 2, 0)}px"
        onclick={() => onpick(t.group.id)}
        onmouseenter={() => onhover(t.group.id)}
        onmouseleave={() => onhover(null)}
      >
        <div class="n">{t.group.label}</div>
        <div class="s">{humanSize(t.group.disk)}</div>
        <span class="check">✓</span>
      </div>
    {/each}
  </div>
{:else}
  <div class="map bars">
    {#each groups.slice(0, 40) as g (g.id)}
      <div
        class="bar-row"
        class:sel={chosen(g)}
        class:hov={hovered === g.id}
        data-name={g.label}
        title={told(g)}
        onclick={() => onpick(g.id)}
        onmouseenter={() => onhover(g.id)}
        onmouseleave={() => onhover(null)}
      >
        <span class="label">{g.label}</span>
        <div class="track">
          <div
            class="fill s-{g.safety}"
            style:width="{(g.weight / max) * 100}%"
          ></div>
        </div>
        <span class="num">{humanSize(g.disk)}</span>
      </div>
    {/each}
  </div>
{/if}
