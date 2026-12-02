<script lang="ts">
  import { parts } from "./format";

  /** Text from the session with the letters the filter matched. */
  let { text, hits }: { text: string; hits: number[] } = $props();
</script>

{#each parts(text, hits) as p, i (i)}<svelte:element
    this={p.hit ? "mark" : "span"}
  >
    {p.text}
  </svelte:element>{/each}
