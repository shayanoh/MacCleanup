<script lang="ts">
  import { onMount } from "svelte";
  import Explorer from "./Explorer.svelte";
  import type { Transport } from "./transport";
  import type { Snapshot } from "./types";

  let { transport }: { transport: Transport } = $props();
  let snapshot = $state<Snapshot | null>(null);

  onMount(() => transport.subscribe((s) => (snapshot = s)));
</script>

<main>
  {#if snapshot}
    <Explorer {snapshot} {transport} />
  {:else}
    <p>Starting…</p>
  {/if}
</main>
