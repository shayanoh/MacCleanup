<script lang="ts">
  import Confetti from "./Confetti.svelte";
  import { humanSize } from "./format";
  import { motionOff } from "./motion";

  /** What the session has truly freed, counted up and celebrated. */
  let { freed, animate }: { freed: number; animate: boolean } = $props();
  const COUNT = 1500;
  let still = $derived(motionOff(animate));
  let part = $state(0);
  $effect(() => {
    if (still) return;
    const start = performance.now();
    let frame = requestAnimationFrame(function step(now) {
      part = Math.min(1, Math.max(0, now - start) / COUNT);
      if (part < 1) frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  });
  let shown = $derived(still ? freed : freed * (1 - (1 - part) ** 3));
</script>

{#if freed > 0}
  <p class="freed">
    <b>Congratulations!</b> You have freed {humanSize(shown)} this session.
  </p>
  {#if !still}<Confetti />{/if}
{:else}
  <p class="freed">
    <b>Nothing freed yet.</b> macOS may release the space a moment later. Time Machine
    snapshots can also hold on to it.
  </p>
{/if}
