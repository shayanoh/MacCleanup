<script lang="ts">
  import type { WorkView } from "./types";

  /** What is being read, at the end of a totals line: it takes no height of
   * its own, so nothing moves. */
  let { work, dots = true }: { work: WorkView | null; dots?: boolean } =
    $props();

  // A quick read shows nothing at all rather than a flicker.
  const SOON = 200;
  // A boolean of its own: each snapshot brings a new `work`, and only its
  // coming and going may restart the wait.
  let busy = $derived(work !== null);
  let late = $state(false);
  $effect(() => {
    if (!busy) return;
    const timer = setTimeout(() => (late = true), SOON);
    return () => {
      clearTimeout(timer);
      late = false;
    };
  });
</script>

{#if late && work}
  <div class="reading" role="status" aria-label="Progress">
    <i class="spinner" aria-hidden="true"></i>
    <span>
      {work.phase}{work.total ? ` ${work.done}/${work.total}` : dots ? "…" : ""}
    </span>
    {#if work.total}<progress max={work.total} value={work.done}
      ></progress>{/if}
  </div>
{/if}
