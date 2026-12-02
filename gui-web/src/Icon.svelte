<script lang="ts">
  import { ICONS, type IconName } from "./icons";

  let { name }: { name: IconName } = $props();
</script>

<svg class="icon" viewBox="0 0 16 16" aria-hidden="true">
  <path d={ICONS[name]} />
</svg>
