<script lang="ts">
  import { count, date, humanSize, maybeSize } from "./format";
  import Treemap from "./Treemap.svelte";
  import type { RowView, Send, Snapshot, SortKey } from "./types";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();

  // Selection and hover are the page's own. By key: ids change when the
  // listing does, and two names can look the same.
  let selected = $state<string | null>(null);
  let hovered = $state<string | null>(null);
  let graph = $state<"treemap" | "bars">("treemap");

  let view = $derived(snapshot.explorer);
  let tray = $derived(snapshot.tray);
  let rows = $derived(view.rows);
  let current = $derived(rows.find((r) => r.key === selected) ?? null);
  let total = $derived(rows.reduce((s, r) => s + r.disk, 0));
  let frees = $derived(
    rows.some((r) => r.frees === null)
      ? null
      : rows.reduce((s, r) => s + (r.frees ?? 0), 0),
  );
  let max = $derived(Math.max(1, ...rows.map((r) => r.disk)));

  let path = $derived(view.path);
  let filter = $state("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Another folder: its own selection and filter.
  $effect(() => {
    void path;
    selected = null;
    hovered = null;
    clearTimeout(timer);
    filter = "";
  });

  function typed() {
    clearTimeout(timer);
    timer = setTimeout(() => send({ type: "set_filter", text: filter }), 150);
  }

  const mark = (row: RowView) => {
    if (row.safety !== "guard" && row.mark !== "covered")
      void send({ type: "toggle_mark", page: "explorer", id: row.id });
  };
  // A filter still waiting to be sent belongs to the folder being left.
  const open = (row: RowView) => {
    if (!row.is_dir) return;
    clearTimeout(timer);
    void send({ type: "open_folder", id: row.id });
  };
  const up = () => {
    clearTimeout(timer);
    void send({ type: "up" });
  };
  const select = (row: RowView) =>
    (selected = selected === row.key ? null : row.key);

  function clickRow(event: MouseEvent, row: RowView) {
    if (event.metaKey) mark(row);
    else select(row);
  }

  function key(event: KeyboardEvent, row: RowView) {
    if (event.target !== event.currentTarget) return;
    const el = event.currentTarget as HTMLElement;
    const move = (other: Element | null) => {
      if (other instanceof HTMLElement && other.tabIndex === 0) other.focus();
    };
    if (event.key === "ArrowDown") move(el.nextElementSibling);
    else if (event.key === "ArrowUp") move(el.previousElementSibling);
    else if (event.key === " ") mark(row);
    else if (event.key === "Enter") open(row);
    else if (event.key === "Backspace" && view.can_go_up) up();
    else return;
    event.preventDefault();
  }

  const columns: [SortKey, string][] = [
    ["name", "Name"],
    ["size", "Size"],
    ["disk", "On disk"],
    ["frees", "Frees"],
    ["modified", "Modified"],
  ];
  function ariaSort(k: SortKey) {
    if (view.sort !== k) return undefined;
    return (k === "name") !== view.reversed ? "ascending" : "descending";
  }
  const label = {
    safe: "Safe to remove",
    caution: "Needs your call",
    guard: "Protected",
  };
</script>

<section class="main">
  <div class="top">
    <div class="crumbs">
      <button disabled={!view.can_go_up} onclick={up}>
        Up
      </button>
      <span class="path">{view.path}</span>
    </div>
    <div class="tools">
      <label class="search">
        ⌕<input
          type="search"
          placeholder="Filter"
          aria-label="Filter"
          maxlength="200"
          bind:value={filter}
          oninput={typed}
        />
      </label>
      <div class="seg" role="group" aria-label="Graph">
        <button aria-pressed={graph === "treemap"} onclick={() => (graph = "treemap")}>
          Treemap
        </button>
        <button aria-pressed={graph === "bars"} onclick={() => (graph = "bars")}>
          Bars
        </button>
      </div>
    </div>
  </div>

  <div class="scroll">
    <div class="stats">
      <span><b>{humanSize(total)}</b>on disk in this folder</span>
      <span><b>{maybeSize(frees)}</b>would be freed if all of it went</span>
      {#if view.scanning}<span>Scanning…</span>{/if}
    </div>

    {#if graph === "treemap"}
      <Treemap
        {rows}
        {selected}
        {hovered}
        onhover={(n) => (hovered = n)}
        onselect={select}
        onopen={open}
      />
    {:else}
      <div class="map bars">
        {#each rows.slice(0, 40) as r (r.key)}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div
            class="bar-row"
            class:sel={selected === r.key}
            class:hov={hovered === r.key}
            data-name={r.name}
            onclick={() => select(r)}
            onmouseenter={() => (hovered = r.key)}
            onmouseleave={() => (hovered = null)}
          >
            <span class="label">{r.name}</span>
            <div class="track">
              <div class="fill s-{r.safety}" style:width="{(r.disk / max) * 100}%"></div>
            </div>
            <span class="num">{humanSize(r.disk)}</span>
          </div>
        {/each}
      </div>
    {/if}

    <div class="legend-row">
      <span><i class="s-safe" style="background: var(--safe)"></i>Safe to remove</span>
      <span><i style="background: var(--caution)"></i>Needs your call</span>
      <span><i style="background: var(--guard)"></i>Protected</span>
      <span><i style="background: var(--marked)"></i>Marked</span>
    </div>

    <div class="table" role="table" aria-label="Folder contents">
      <div class="row head" role="row">
        <span></span>
        {#each columns as [k, title] (k)}
          <button
            class={k === "name" ? "left" : ""}
            role="columnheader"
            aria-sort={ariaSort(k)}
            onclick={() => send({ type: "set_sort", by: k })}
          >
            {title}
          </button>
        {/each}
      </div>
      {#each rows as r (r.key)}
        <div
          class="row"
          class:sel={selected === r.key}
          class:hov={hovered === r.key}
          role="row"
          tabindex="0"
          data-name={r.name}
          onclick={(e) => clickRow(e, r)}
          ondblclick={() => open(r)}
          onkeydown={(e) => key(e, r)}
          onmouseenter={() => (hovered = r.key)}
          onmouseleave={() => (hovered = null)}
        >
          <input
            class="chk"
            type="checkbox"
            tabindex="-1"
            aria-label={`Mark ${r.name}`}
            checked={r.mark !== "unmarked"}
            disabled={r.safety === "guard" || r.mark === "covered"}
            onclick={(e) => {
              // The box shows the session's answer, not the click.
              e.preventDefault();
              e.stopPropagation();
              mark(r);
            }}
          />
          <div class="name s-{r.safety}" role="cell">
            <div class="line">
              <i class="dot"></i><span class="t">{r.name}</span>
              {#if r.is_dir}<span class="chev">›</span>{/if}
            </div>
            <div class="share"><i style:width="{(r.disk / max) * 100}%"></i></div>
          </div>
          <span class="num" role="cell">{humanSize(r.size)}</span>
          <span class="num strong" role="cell">
            {r.queued ? "queued" : humanSize(r.disk)}
          </span>
          <span class="num" role="cell">
            {r.safety === "guard" ? "0 B" : maybeSize(r.frees)}
          </span>
          <span class="num" role="cell">{date(r.mtime)}</span>
        </div>
      {:else}
        <p class="empty">
          {view.filter ? "Nothing matches the filter." : "This folder is empty."}
        </p>
      {/each}
    </div>
    {#if view.total_rows > rows.length}
      <p class="empty">
        {view.total_rows - rows.length} more not shown. Filter to find them.
      </p>
    {/if}
  </div>
  <div class="tray" class:on={tray.marked > 0} role="region" aria-label="Selection">
    {#if tray.marked > 0}
      <div class="eq">
        <span class="gain">+{maybeSize(tray.frees)}</span>
        <span class="from">
          {tray.frees === null
            ? "working it out"
            : `${humanSize(snapshot.free_now)} free becomes ${humanSize(snapshot.free_now + tray.frees)}`}
        </span>
      </div>
      <span class="what">{count(tray.marked, "item")} marked</span>
      <button class="btn primary" onclick={() => send({ type: "open_review" })}>
        Review
      </button>
    {/if}
  </div>
</section>

<aside class="inspector" aria-label="Details">
  {#if current}
    <div class="in s-{current.safety}">
      <h2>{current.name}</h2>
      <div class="path">{view.path}/{current.name}</div>
      <span class="chip">{label[current.safety]}</span>
      <div class="facts">
        <div><b>{humanSize(current.size)}</b><small>Size</small></div>
        <div><b>{humanSize(current.disk)}</b><small>On disk</small></div>
        <div>
          <b>{current.safety === "guard" ? "0 B" : maybeSize(current.frees)}</b>
          <small>Frees</small>
        </div>
      </div>
      {#if current.mark === "covered"}
        <p class="note">A folder above it is marked, so it goes with that one.</p>
      {/if}
      {#if current.is_dir}
        <button class="btn wide" onclick={() => open(current)}>Open folder</button>
      {/if}
      {#if current.safety === "guard"}
        <button class="btn wide" disabled>Protected</button>
      {:else}
        <button
          class="btn wide {current.mark === 'unmarked' ? 'primary' : ''}"
          disabled={current.mark === "covered"}
          onclick={() => mark(current)}
        >
          {current.mark === "unmarked" ? "Mark for cleanup" : "Unmark"}
        </button>
      {/if}
    </div>
  {/if}
</aside>
