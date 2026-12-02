<script lang="ts">
  import { count } from "./format";
  import type { StatusView } from "./types";

  /** `denied`: folders the scan could not read, where a page counts them. */
  let { status, denied = 0 }: { status: StatusView; denied?: number } =
    $props();
  let unread = $derived(
    denied > 0
      ? `${count(denied, "folder")} could not be read`
      : "some folders cannot be read",
  );
</script>

{#if status.fda_missing}
  <p class="warnbar">
    Full Disk Access is missing: {unread}. Grant it to MacCleanup in System
    Settings, Privacy &amp; Security, then open the app again.
  </p>
{:else if denied > 0}
  <p class="warnbar">{unread}.</p>
{/if}
{#if status.root_note}
  <p class="warnbar">{status.root_note}</p>
{/if}
