<script lang="ts">
  import { count, humanSize, pageTitles } from "./format";
  import Reading from "./Reading.svelte";
  import Tray from "./Tray.svelte";
  import type { Send, Snapshot, TimeMachineView } from "./types";
  import Warnings from "./Warnings.svelte";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();
  // `App` shows this component only while the snapshot carries the page.
  let tm = $derived(snapshot.time_machine as TimeMachineView);
  type Row = TimeMachineView["rows"][number];
  let times = $derived(tm.rows.filter((r) => r.markable));
  let system = $derived(tm.rows.filter((r) => !r.markable));
  let all = $derived(tm.count > 0 && tm.marked >= tm.count);

  let table = $state<HTMLElement>();
  const mark = (id: string) =>
    void send({ type: "toggle_mark", page: "time_machine", id });
  const markAll = () => void send({ type: "mark_snapshots", marked: !all });
  const measure = (id: string | null) => void send({ type: "measure", id });

  /** The rest of a double click must not undo the first. */
  const click = (id: string) => (event: MouseEvent) => {
    if (event.detail <= 1) mark(id);
  };
  /** A control inside a line acts alone: the line is not clicked too. */
  function only(event: MouseEvent, act: () => void) {
    event.preventDefault();
    event.stopPropagation();
    if (event.detail <= 1) act();
  }
  function key(event: KeyboardEvent, r: Row) {
    if (event.target !== event.currentTarget) return;
    const step = (by: number) => {
      const lines = Array.from(
        table?.querySelectorAll<HTMLElement>("[data-line]") ?? [],
      );
      lines[lines.indexOf(event.currentTarget as HTMLElement) + by]?.focus();
    };
    if (event.key === "ArrowDown") step(1);
    else if (event.key === "ArrowUp") step(-1);
    else if (event.key === " " || event.key === "Enter") mark(r.id);
    else return;
    event.preventDefault();
  }
</script>

<section class="main">
  <div class="top">
    <div class="crumbs">
      <span class="path">{pageTitles.time_machine}</span>
    </div>
    <div class="tools">
      <button class="btn" disabled={!!tm.empty} onclick={() => measure(null)}>
        Measure all
      </button>
      <button class="btn" onclick={() => send({ type: "rescan", all: true })}>
        Rescan
      </button>
    </div>
  </div>

  <div class="pinned">
    <Warnings status={snapshot.status} />
    <!-- Both always there: neither a measurement nor the scan moves the list. -->
    <div class="headline">{tm.headline}</div>
    <div class="alsoline">{tm.also ?? ""}</div>
    <div class="stats steady">
      <span><b>{humanSize(tm.free_now)}</b>free now</span>
      <span><b>{humanSize(tm.free_start)}</b>at start</span>
      <Reading work={tm.work} dots={!tm.work?.phase.startsWith("measuring")} />
    </div>
  </div>

  <div class="list snaps" role="table" aria-label="Snapshots" bind:this={table}>
    <div class="headbar">
      <div class="row head" role="row">
        <span></span>
        <span role="columnheader">Snapshot</span>
        <span role="columnheader">Frees (about)</span>
        <span role="columnheader">Kind</span>
      </div>
    </div>
    <div class="scroll">
      {#if tm.empty}
        <p class="whole" class:bad={tm.failed}>{tm.empty}</p>
      {:else}
        {#if tm.count}
          <div class="row band" role="row">
            <input
              class="chk"
              type="checkbox"
              aria-label="Mark every Time Machine snapshot"
              checked={all}
              indeterminate={tm.marked > 0 && !all}
              onclick={(e) => only(e, markAll)}
            />
            <div class="said" role="cell">
              <b>TIME MACHINE</b>
              <span>{count(tm.count, "snapshot")}</span>
              {#if tm.marked}<span class="gain">{tm.marked} marked</span>{/if}
            </div>
          </div>
        {/if}
        <div class="card">
          {#each times as r (r.id)}
            <div
              class="row item"
              role="row"
              tabindex="0"
              data-line
              data-name={r.when}
              onclick={click(r.id)}
              onkeydown={(e) => key(e, r)}
            >
              <input
                class="chk"
                type="checkbox"
                tabindex="-1"
                aria-label={`Mark ${r.when}`}
                checked={r.marked}
                onclick={(e) => only(e, () => mark(r.id))}
              />
              <div class="name s-caution" role="cell">
                <div class="line">
                  <i class="dot"></i><span class="t">{r.when}</span>
                </div>
              </div>
              <span class="num" role="cell">
                <span class="cell">
                  {#if r.state === "not_measured"}
                    <button
                      class="btn"
                      onclick={(e) => only(e, () => measure(r.id))}
                    >
                      Measure
                    </button>
                  {:else if r.state === "measured" || r.state === "blank"}
                    {r.text}
                  {:else}
                    {#if r.state === "measuring"}
                      <i class="spinner" aria-hidden="true"></i>
                    {/if}
                    <span class="busy">{r.text}</span>
                  {/if}
                </span>
              </span>
              <span class="num" role="cell">{r.kind}</span>
            </div>
          {/each}
          {#each system as r (r.id)}
            <div class="row system" role="row" data-name={r.when}>
              <span></span>
              <div class="name" role="cell">
                <div class="line">
                  <i class="dot"></i><span class="t">{r.when}</span>
                </div>
              </div>
              <span class="num" role="cell">
                <span class="cell">{r.text}</span>
              </span>
              <span class="num" role="cell">{r.kind}</span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </div>
  <Tray {snapshot} {send} />
</section>
