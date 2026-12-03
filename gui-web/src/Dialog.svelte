<script lang="ts">
  import { tick } from "svelte";
  import { count, humanSize, maybeSize } from "./format";
  import Freed from "./Freed.svelte";
  import type { Command, DialogView, Send } from "./types";

  let {
    dialog,
    send,
    animate,
  }: { dialog: DialogView; send: Send; animate: boolean } = $props();

  let sheet = $state<HTMLElement>();
  let body = $state<HTMLElement>();
  /** A confirm is on its way, maybe behind a native question. */
  let waiting = $state(false);
  let reported = "";

  let id = $derived(dialog.id);
  // A new dialog: nothing in it has focus, so Return and Space do nothing.
  $effect(() => {
    void id;
    waiting = false;
    sheet?.focus();
  });

  let review = $derived(
    dialog.kind === "review" || dialog.kind === "irreversible" ? dialog : null,
  );
  /** Commands that were not on screen yet cannot be confirmed. */
  let unseen = $derived(
    !!review && review.commands.length > 0 && !review.commands_shown,
  );

  /** Docker would refuse part of it: nothing to confirm until it is fixed. */
  let blocked = $derived(!!review && review.problems.length > 0);

  // Tell the app once the last command has been on screen.
  async function look() {
    await tick();
    if (!review || !unseen || !body) return;
    if (body.scrollTop + body.clientHeight < body.scrollHeight - 4) return;
    const key = `${dialog.id}:${review.commands.map((c) => c.force).join()}`;
    if (key === reported) return;
    reported = key;
    await send({ type: "commands_shown", dialog: dialog.id });
  }
  $effect(() => {
    // Look again whenever the dialog's content changes, and on resizes.
    JSON.stringify(dialog);
    void look();
    if (!body) return;
    const watch = new ResizeObserver(() => void look());
    watch.observe(body);
    return () => watch.disconnect();
  });

  async function confirm() {
    waiting = true;
    try {
      await send({ type: "confirm", dialog: dialog.id });
    } finally {
      waiting = false;
    }
  }
  const act = (command: Command) => () => void send(command);
  async function showHeld() {
    await send({ type: "cancel" });
    await send({ type: "show", page: "tobedeleted" });
  }

  function key(event: KeyboardEvent) {
    if (event.key !== "Escape" || waiting) return;
    event.preventDefault();
    if (dialog.kind === "finish" || dialog.kind === "notice") void confirm();
    else if (dialog.kind !== "deleting") void send({ type: "cancel" });
  }

  // A force toggle changes the command lines, so they must be seen again.
  const force = () => {
    reported = "";
    void send({ type: "toggle_force" });
  };
</script>

<svelte:window onkeydown={key} />

<div class="scrim open">
  <div
    class="sheet"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    bind:this={sheet}
  >
    {#if review}
      <header>
        <h2>
          {review.kind === "review"
            ? "Review before anything moves"
            : "Delete for good?"}
        </h2>
        <p class="sub">
          {review.kind === "review"
            ? "Everything marked is listed here. Nothing happens until you confirm."
            : "This erases everything listed right away. It cannot be undone."}
        </p>
      </header>
      <div class="body" bind:this={body} onscroll={look}>
        <div class="recap">
          {#if !review.docker?.only && !review.snapshots?.only}
            <div class="gain">
              <b>+{maybeSize(review.frees)}</b><small>
                free after cleaning
              </small>
            </div>
            <div><b>{humanSize(review.disk)}</b><small>on disk</small></div>
            <div>
              <b>{review.items.length + review.more}</b>
              <small>
                {review.items.length + review.more === 1
                  ? "folder or file"
                  : "folders and files"}
              </small>
            </div>
          {/if}
          {#if review.docker?.items}
            <div class:gain={review.docker.only}>
              <b>{maybeSize(review.docker.frees)}</b>
              <small>freed inside Docker</small>
            </div>
            <div>
              <b>{review.docker.items}</b>
              <small>
                {review.docker.items === 1 ? "Docker item" : "Docker items"}
              </small>
            </div>
          {:else if review.docker?.only}
            <div class="gain">
              <b>≤ {humanSize(review.docker.trim ?? 0)}</b>
              <small>back to the Mac, at most</small>
            </div>
          {/if}
          {#if review.snapshots}
            {@const s = review.snapshots}
            <div>
              <b>{s.items}</b>
              <small>
                {s.items === 1 ? "snapshot" : "snapshots"} to delete
              </small>
            </div>
            {#if s.measured}
              <div class:gain={s.only}>
                <b>{s.measured}</b><small>measured, added up</small>
              </div>
            {/if}
          {/if}
        </div>
        {#each review.problems as problem, i (i)}
          <p class="warnline">{problem}</p>
        {/each}
        {#if review.items.length}<div class="h">To move</div>{/if}
        {#each review.items as item, i (i)}
          <div class="li">
            <span>
              {item.path}{item.needs_admin ? " (asks for your password)" : ""}
            </span>
            <span>{humanSize(item.disk)}</span>
          </div>
        {/each}
        {#if review.more}<p class="sub">
            and {count(review.more, "more item")}
          </p>{/if}
        {#if review.commands.length}
          <div class="h">Commands to run, in this order</div>
          {#each review.commands as c, i (i)}
            <div class="cmdbox">
              <code>{c.line}</code>
              <p>
                {c.tool}: {c.figure ?? `frees up to ${humanSize(c.up_to)}`}, via {c.program}
              </p>
              {#if c.warn}<p class="warnline">{c.warn}</p>{/if}
            </div>
          {/each}
          <p class="sub">Commands cannot be undone.</p>
        {/if}
      </div>
      <footer>
        <span class="hint" role="status">
          {waiting
            ? "Waiting for your answer"
            : blocked
              ? "Cancel, then mark the containers it needs"
              : unseen
                ? "Scroll to the last command to continue"
                : ""}
        </span>
        {#if review.kind === "review"}
          {#if review.commands.some((c) => c.can_force)}
            <button class="btn" disabled={waiting} onclick={force}>
              {review.commands.some((c) => c.force)
                ? "Without --force"
                : "Use --force"}
            </button>
          {/if}
          <button
            class="btn danger"
            disabled={blocked || unseen || waiting}
            onclick={act({ type: "to_irreversible", dialog: dialog.id })}
          >
            Delete for good…
          </button>
        {/if}
        <button
          class="btn"
          disabled={waiting}
          onclick={act({ type: "cancel" })}
        >
          Cancel
        </button>
        <button
          class="btn {review.kind === 'review' ? 'primary' : 'danger'}"
          disabled={blocked || unseen || waiting}
          onclick={confirm}
        >
          {review.kind === "irreversible"
            ? "Delete for good"
            : review.items.length
              ? "Move to “To Be Deleted”"
              : "Run commands"}
        </button>
      </footer>
    {:else if dialog.kind === "deleting"}
      <header>
        <h2>
          {dialog.phase === "moving"
            ? "Moving to “To Be Deleted”"
            : dialog.phase === "deleting"
              ? "Deleting for good"
              : "Running commands"}
        </h2>
        <p class="sub">
          {dialog.running === null
            ? `${dialog.done} of ${dialog.total}`
            : `command ${Math.min(dialog.done + 1, Math.max(1, dialog.total))} of ${Math.max(1, dialog.total)}, running for ${dialog.running}`}
        </p>
      </header>
      <div class="body">
        <div
          class="bar"
          role="progressbar"
          aria-valuenow={dialog.done}
          aria-valuemin="0"
          aria-valuemax={dialog.total}
        >
          <div
            class="would"
            style:width="{dialog.of
              ? Math.min(100, (dialog.disk / dialog.of) * 100)
              : (dialog.done / Math.max(1, dialog.total)) * 100}%"
          ></div>
        </div>
        <p class="sub">{dialog.current}</p>
        {#if dialog.last_line}<div class="cmdbox">
            <code>{dialog.last_line}</code>
          </div>{/if}
        {#if dialog.hint}
          <p class="warnline">{dialog.hint}</p>
          <p class="warnline">
            Close it, or cancel here and retry with --force afterwards.
          </p>
        {/if}
      </div>
      <footer>
        <span class="hint">
          {dialog.cancelling ? "Cancelling…" : "Working"}
        </span>
        <button
          class="btn"
          disabled={dialog.phase !== "command" || dialog.cancelling}
          onclick={act({ type: "cancel" })}
        >
          Cancel
        </button>
      </footer>
    {:else if dialog.kind === "finish"}
      {@const only =
        !dialog.emptied && !dialog.moved && dialog.commands.length > 0}
      <header>
        <h2>
          {only
            ? "Commands finished"
            : dialog.emptied
              ? `Deleted ${humanSize(dialog.emptied)}`
              : `Moved ${humanSize(dialog.moved)}`}
        </h2>
        <p class="sub">
          {only
            ? `${dialog.commands.filter((c) => c.ok).length} of ${dialog.commands.length} succeeded`
            : dialog.emptied
              ? "Gone for good."
              : "It is in “To Be Deleted”. Nothing is erased yet."}
        </p>
      </header>
      <div class="body">
        <Freed freed={dialog.freed} {animate} />
        <div class="recap">
          <div>
            <b>{humanSize(dialog.free_before)}</b><small>free before</small>
          </div>
          <div class="gain">
            <b>{humanSize(dialog.free_after)}</b><small>free now</small>
          </div>
        </div>
        <!-- Its room stays when the words go. -->
        <div class="settling" role="status">
          {#if dialog.settling}
            <i class="spinner" aria-hidden="true"></i>space is being released,
            updating
          {/if}
        </div>
        {#if dialog.vm_disk}
          <p class="sub">
            Docker.raw on this Mac: {humanSize(dialog.vm_disk[0])} before, {humanSize(
              dialog.vm_disk[1],
            )} after
          </p>
        {/if}
        {#if dialog.failures}
          <p class="warnline">
            {count(dialog.failures, "item")} could not be moved. {dialog.first_failure ??
              ""}
          </p>
        {/if}
        {#each dialog.commands as c, i (i)}
          <div class="cmdbox">
            <code>{c.line}</code>
            <p>
              {c.ok ? "Done" : c.cancelled ? "Cancelled" : "Failed"}. {c.note}
            </p>
            {#if c.hint}<p class="warnline">{c.hint}</p>{/if}
          </div>
        {/each}
      </div>
      <footer>
        <span class="hint"></span>
        {#if dialog.can_retry}
          <button class="btn" onclick={act({ type: "retry_forced" })}>
            Retry with --force…
          </button>
        {/if}
        <button class="btn primary" disabled={waiting} onclick={confirm}>
          Done
        </button>
      </footer>
    {:else if dialog.kind === "confirm_forever"}
      <header>
        <h2>Delete for good?</h2>
        <p class="sub">
          {dialog.name ?? count(dialog.count, "item")}, {humanSize(dialog.disk)} on
          disk. It cannot be undone.
        </p>
      </header>
      <footer>
        <span class="hint" role="status">
          {waiting ? "Waiting for your answer" : ""}
        </span>
        <button
          class="btn"
          disabled={waiting}
          onclick={act({ type: "cancel" })}
        >
          Cancel
        </button>
        <button class="btn danger" disabled={waiting} onclick={confirm}>
          Delete for good
        </button>
      </footer>
    {:else if dialog.kind === "quit_warning"}
      <header>
        <h2>Items are still waiting</h2>
        <p class="sub">
          {count(dialog.count, "item")}, {humanSize(dialog.disk)}, in “To Be
          Deleted” still take up space. They stay there if you quit.
        </p>
      </header>
      <footer>
        <span class="hint" role="status">
          {waiting ? "Waiting for your answer" : ""}
        </span>
        <button
          class="btn"
          disabled={waiting}
          onclick={act({ type: "cancel" })}
        >
          Stay
        </button>
        <button class="btn primary" disabled={waiting} onclick={showHeld}>
          Show “To Be Deleted”
        </button>
        <button class="btn" disabled={waiting} onclick={confirm}>
          Quit anyway
        </button>
      </footer>
    {:else if dialog.kind === "manual"}
      <header>
        <h2>Run these yourself</h2>
        <p class="sub">{dialog.reason}</p>
      </header>
      <div class="body">
        {#each dialog.lines as line, i (i)}
          <div class="cmdbox"><code>{line}</code></div>
        {/each}
      </div>
      <footer>
        <span class="hint">{dialog.copied ? "Copied" : ""}</span>
        <button class="btn" onclick={act({ type: "cancel" })}>Cancel</button>
        <button class="btn" onclick={act({ type: "manual_copy" })}>Copy</button>
        <button class="btn primary" onclick={act({ type: "manual_ran" })}>
          I ran the commands
        </button>
      </footer>
    {:else if dialog.kind === "notice"}
      <header>
        <h2>Note</h2>
        <p class="sub">{dialog.text}</p>
      </header>
      <footer>
        <span class="hint"></span>
        <button class="btn primary" disabled={waiting} onclick={confirm}>
          OK
        </button>
      </footer>
    {/if}
  </div>
</div>
