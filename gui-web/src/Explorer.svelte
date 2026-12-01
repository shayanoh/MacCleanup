<script lang="ts">
  import { humanSize } from "./format";
  import type { Transport } from "./transport";
  import type { Command, Snapshot } from "./types";

  let { snapshot, transport }: { snapshot: Snapshot; transport: Transport } = $props();
  let error = $state<string | null>(null);

  async function send(command: Command) {
    error = null;
    try {
      await transport.send(command);
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    }
  }
</script>

<section>
  <header>
    <button disabled={!snapshot.explorer.can_go_up} onclick={() => send({ type: "up" })}>
      Up
    </button>
    <span class="path">{snapshot.explorer.path}</span>
    {#if snapshot.explorer.scanning}<span>scanning…</span>{/if}
  </header>

  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if snapshot.notice}<p class="notice">{snapshot.notice}</p>{/if}

  <table>
    <thead>
      <tr><th></th><th>Name</th><th>Size</th><th>On disk</th></tr>
    </thead>
    <tbody>
      {#each snapshot.explorer.rows as row (row.id)}
        <tr>
          <td>
            <input
              type="checkbox"
              aria-label={`mark ${row.name}`}
              checked={row.mark !== "unmarked"}
              onchange={() => send({ type: "toggle_mark", page: "explorer", id: row.id })}
            />
          </td>
          <td>
            {#if row.is_dir}
              <button class="link" onclick={() => send({ type: "open_folder", id: row.id })}>
                {row.name}
              </button>
            {:else}
              {row.name}
            {/if}
          </td>
          <td>{humanSize(row.size)}</td>
          <td>{humanSize(row.disk)}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  {#if snapshot.explorer.total_rows > snapshot.explorer.rows.length}
    <p>{snapshot.explorer.total_rows - snapshot.explorer.rows.length} more not shown</p>
  {/if}
</section>
