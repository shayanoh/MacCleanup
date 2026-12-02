<script lang="ts">
  const MIN = 300;
  const MAX = 560;
  const KEY = "details-width";
  const clamp = (n: number) => Math.round(Math.min(MAX, Math.max(MIN, n)));

  let width = $state(clamp(Number(localStorage.getItem(KEY)) || 360));
  let from: { x: number; width: number } | null = null;

  $effect(() => {
    document.documentElement.style.setProperty("--details", `${width}px`);
  });

  function set(n: number) {
    width = clamp(n);
    localStorage.setItem(KEY, String(width));
  }
  function down(event: PointerEvent) {
    from = { x: event.clientX, width };
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    document.documentElement.dataset.resizing = "";
    event.preventDefault();
  }
  function move(event: PointerEvent) {
    if (from) set(from.width + from.x - event.clientX);
  }
  function up() {
    from = null;
    delete document.documentElement.dataset.resizing;
  }
  function key(event: KeyboardEvent) {
    if (event.key === "ArrowLeft") set(width + 20);
    else if (event.key === "ArrowRight") set(width - 20);
    else return;
    event.preventDefault();
  }
</script>

<!-- A focusable separator is the ARIA pattern for a resize handle. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="grip"
  role="separator"
  aria-label="Resize details"
  aria-orientation="vertical"
  aria-valuemin={MIN}
  aria-valuemax={MAX}
  aria-valuenow={width}
  tabindex="0"
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onlostpointercapture={up}
  onkeydown={key}
></div>
