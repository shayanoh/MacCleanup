<script lang="ts">
  import type { StatusView } from "./types";

  let { status }: { status: StatusView } = $props();
</script>

{#if status.fda_missing}
  <p class="warnbar">
    Full Disk Access is missing: some folders cannot be read. Grant it to
    MacCleanup in System Settings, Privacy &amp; Security, then open the app
    again.
  </p>
{/if}
{#if status.root_note}
  <p class="warnbar">{status.root_note}</p>
{/if}
