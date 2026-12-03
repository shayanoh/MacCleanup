<script lang="ts">
  import { humanSize } from "./format";

  /** Where deleting something would take its space. */
  let {
    space,
  }: {
    space: {
      frees_now: number;
      snapshots: number;
      shared_outside: number;
      shared_inside: number;
      saved: number;
    };
  } = $props();
</script>

{#snippet figure(name: string, bytes: number, kind = "")}
  <div class={kind} class:zero={bytes === 0}>
    <dt>{name}</dt>
    <dd>{humanSize(bytes)}</dd>
  </div>
{/snippet}

<dl class="figures">
  {@render figure("Frees now", space.frees_now, "lead")}
  {@render figure("Held by snapshots", space.snapshots)}
  {@render figure("Shared elsewhere, stays", space.shared_outside)}
  {@render figure("Shared inside", space.shared_inside)}
  {@render figure("Saved by cloning", space.saved)}
</dl>
