<script lang="ts">
  const COLOURS = [
    "#f4604d",
    "#f5b83d",
    "#3ecf8e",
    "#41c7e0",
    "#c07cf2",
    "#6d9bff",
  ];
  // Each piece's traits come from its number alone, like the terminal's.
  const pieces = Array.from({ length: 60 }, (_, i) => ({
    left: (i * 61.8) % 100,
    delay: (i * 37) % 3000,
    fall: 2600 + ((i * 53) % 2400),
    colour: COLOURS[i % COLOURS.length],
    sway: ((i % 5) - 2) * 14,
  }));
</script>

<div class="confetti" data-confetti aria-hidden="true">
  {#each pieces as p, i (i)}
    <i
      style:left="{p.left}%"
      style:background={p.colour}
      style:animation-delay="{p.delay}ms"
      style:animation-duration="{p.fall}ms"
      style:--sway="{p.sway}px"
    ></i>
  {/each}
</div>

<style>
  .confetti {
    position: fixed;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
    z-index: 60;
  }
  i {
    position: absolute;
    top: -14px;
    width: 7px;
    height: 12px;
    border-radius: 2px;
    animation: fall linear both;
  }
  /* The last pieces are gone within 8 seconds. */
  @keyframes fall {
    to {
      transform: translate(var(--sway), calc(100vh + 28px)) rotate(540deg);
    }
  }
</style>
