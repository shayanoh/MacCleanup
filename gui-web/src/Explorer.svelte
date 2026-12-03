<script lang="ts">
  import { tick, untrack } from "svelte";
  import { count, date, humanSize, maybeSize, pageTitles } from "./format";
  import Grip from "./Grip.svelte";
  import Icon from "./Icon.svelte";
  import SpaceFigures from "./SpaceFigures.svelte";
  import { motionOff } from "./motion";
  import { move, player } from "./navigate";
  import Tray from "./Tray.svelte";
  import Treemap from "./Treemap.svelte";
  import Warnings from "./Warnings.svelte";
  import type { RowView, Send, Snapshot, SortKey } from "./types";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();

  // Selection and hover are the page's own. By key: ids change when the
  // listing does, and two names can look the same.
  let selected = $state<string | null>(null);
  let pointed = $state<string | null>(null);
  type Graph = "treemap" | "bars" | "off";
  const graphs: [Graph, string][] = [
    ["treemap", "Treemap"],
    ["bars", "Bars"],
    ["off", "Hide"],
  ];
  let graph = $state<Graph>(
    graphs.find(([k]) => k === localStorage.getItem("explorer-graph"))?.[0] ??
      "treemap",
  );
  function draw(kind: Graph) {
    graph = kind;
    localStorage.setItem("explorer-graph", kind);
  }

  let view = $derived(snapshot.explorer);
  let rows = $derived(view.rows);
  let current = $derived(rows.find((r) => r.key === selected) ?? null);
  let total = $derived(rows.reduce((s, r) => s + r.disk, 0));
  let frees = $derived(
    rows.some((r) => r.frees === null)
      ? null
      : rows.reduce((s, r) => s + (r.frees ?? 0), 0),
  );
  let size = $derived(rows.reduce((s, r) => s + r.size, 0));
  let max = $derived(Math.max(1, ...rows.map((r) => r.disk)));
  let detail = $derived(
    view.detail && view.detail.key === current?.key ? view.detail : null,
  );
  // The app works out a row's space only when told which one is looked at.
  let asked: string | null = null;
  $effect(() => {
    const id = current?.id ?? null;
    if (id === asked) return;
    asked = id;
    void send({ type: "inspect", id });
  });
  const barTitle = (r: RowView) =>
    `${r.name}\n${humanSize(r.size)}, ${humanSize(r.disk)} on disk, ${total ? Math.round((r.disk / total) * 100) : 0}% of this folder`;

  let path = $derived(view.path);

  let mapStage = $state<HTMLElement>();
  let listStage = $state<HTMLElement>();
  let shown = "";
  // Led here from a list: the second click of a double click made there may
  // still be on its way.
  let arrived = untrack(() => view.back) ? performance.now() : -Infinity;
  let moving = $state(false);
  // While a change of folder plays, nothing under the pointer lights up.
  let hovered = $derived(moving ? null : pointed);
  // Before the page redraws for another folder, copy what is there now.
  $effect.pre(() => {
    const next = path;
    untrack(() => {
      const step = shown && next !== shown ? move(shown, next) : null;
      if (shown && next !== shown) arrived = performance.now();
      shown = next;
      if (step && !motionOff(snapshot.animate))
        void animate(mapStage, listStage, step);
    });
  });

  const animate = player((on) => (moving = on));

  let filter = $state("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Another folder: its own selection and filter.
  $effect(() => {
    void path;
    selected = null;
    pointed = null;
    clearTimeout(timer);
    clearTimeout(clicking);
    filter = "";
  });

  // A row another page asked for: selected once, then the user's again. This
  // comes after the effect above, which clears the selection of a new folder.
  let focused = 0;
  $effect(() => {
    const focus = view.focus;
    if (!focus || focus.seq === focused) return;
    focused = focus.seq;
    selected = focus.key;
    void tick().then(() =>
      listStage?.querySelector(".row.sel")?.scrollIntoView({ block: "center" }),
    );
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
    clearTimeout(clicking);
    if (!row.is_dir) return;
    clearTimeout(timer);
    void send({ type: "open_folder", id: row.id });
  };
  const up = () => {
    clearTimeout(clicking);
    clearTimeout(timer);
    void send({ type: "up" });
  };
  const select = (row: RowView) =>
    (selected = selected === row.key ? null : row.key);

  // A folder can be double clicked, so a single click on one waits to see that
  // no second click follows: the details would flash otherwise.
  // shortcut: the macOS default; a slower system setting is not read.
  const DOUBLE_CLICK = 500;
  let clicking: ReturnType<typeof setTimeout> | undefined;
  function click(row: RowView, event: MouseEvent) {
    if (event.metaKey) return mark(row);
    clearTimeout(clicking);
    if (event.detail > 1) return;
    if (!row.is_dir) return select(row);
    clicking = setTimeout(() => select(row), DOUBLE_CLICK);
  }
  function doubleClick(row: RowView) {
    // The second click of the one that brought us here is not a new one.
    if (performance.now() - arrived > DOUBLE_CLICK) open(row);
  }
  /** The name and its chevron open the folder at the first click. */
  function enter(row: RowView, event: MouseEvent) {
    event.stopPropagation();
    if (event.metaKey) return mark(row);
    if (event.detail <= 1) open(row);
  }
  function details(row: RowView, event: MouseEvent) {
    event.stopPropagation();
    clearTimeout(clicking);
    select(row);
  }
  const stop = (event: Event) => event.stopPropagation();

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
    else if (event.key === "i") select(row);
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
    {#if view.back}
      {@const back = view.back}
      <button
        class="btn primary"
        onclick={() => send({ type: "show", page: back })}
      >
        ← Back to {pageTitles[back]}
      </button>
    {/if}
    <div class="crumbs">
      <button class="btn up" disabled={!view.can_go_up} onclick={up}>
        <Icon name="up" />Up
      </button>
      <span class="path">{view.path}</span>
      {#if view.scanning}
        <!-- Here, not with the totals: nothing below moves when it goes. -->
        <small class="scanning">Scanning… {snapshot.status.files} files</small>
      {/if}
    </div>
    <div class="tools">
      <button class="btn" onclick={() => send({ type: "rescan", all: false })}>
        Rescan
      </button>
      <button class="btn" onclick={() => send({ type: "rescan", all: true })}>
        Rescan all
      </button>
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
        {#each graphs as [kind, title] (kind)}
          <button aria-pressed={graph === kind} onclick={() => draw(kind)}>
            {title}
          </button>
        {/each}
      </div>
    </div>
  </div>

  <div class="pinned">
    <Warnings status={snapshot.status} />
    <div class="stats folder">
      <span><b>{count(view.total_rows, "item")}</b></span>
      <span><b>{humanSize(size)}</b>of files</span>
      <span title="On disk in this folder">
        <b>{humanSize(total)}</b>on disk
      </span>
      <span title="What would be freed if all of it went">
        <b>{maybeSize(frees)}</b>would be freed
      </span>
    </div>

    {#if graph !== "off"}
      <div class="stage" bind:this={mapStage}>
        {#if graph === "treemap"}
          <Treemap
            {rows}
            gliding={view.scanning}
            {moving}
            {selected}
            {hovered}
            onhover={(n) => (pointed = n)}
            onclick={click}
            onopen={doubleClick}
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
                title={barTitle(r)}
                onclick={(e) => click(r, e)}
                ondblclick={() => doubleClick(r)}
                onmouseenter={() => (pointed = r.key)}
                onmouseleave={() => (pointed = null)}
              >
                <span class="label">{r.name}</span>
                <div class="track">
                  <div
                    class="fill s-{r.safety}"
                    style:width="{(r.disk / max) * 100}%"
                  ></div>
                </div>
                <span class="num">{humanSize(r.disk)}</span>
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <div class="legend-row">
        <span>
          <i class="s-safe" style="background: var(--safe)"></i>Safe to remove
        </span>
        <span><i style="background: var(--caution)"></i>Needs your call</span>
        <span><i style="background: var(--guard)"></i>Protected</span>
        <span><i style="background: var(--marked)"></i>Marked</span>
      </div>
    {/if}
  </div>

  <div class="list explorer" role="table" aria-label="Folder contents">
    <div class="headbar">
      <div class="row head" role="row">
        {#if view.can_go_up}
          <button
            class="upper"
            aria-label="Go up a folder"
            title="Go up a folder"
            onclick={up}
          >
            <Icon name="up" />
          </button>
        {:else}
          <span></span>
        {/if}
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
        <span></span>
      </div>
    </div>
    <div class="scroll">
      <div class="stage" bind:this={listStage}>
        <div class="table" role="rowgroup">
          {#each rows as r (r.key)}
            <div
              class="row"
              class:sel={selected === r.key}
              class:hov={hovered === r.key}
              role="row"
              tabindex="0"
              data-name={r.name}
              onclick={(e) => click(r, e)}
              ondblclick={() => doubleClick(r)}
              onkeydown={(e) => key(e, r)}
              onmouseenter={() => (pointed = r.key)}
              onmouseleave={() => (pointed = null)}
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
                  <i class="dot"></i>
                  {#if r.is_dir}
                    <button
                      class="go"
                      tabindex="-1"
                      title="Open this folder"
                      onclick={(e) => enter(r, e)}
                      ondblclick={stop}
                    >
                      <span class="t">{r.name}</span><Icon name="open" />
                    </button>
                  {:else}
                    <span class="t">{r.name}</span>
                  {/if}
                </div>
                <div class="share">
                  <i style:width="{(r.disk / max) * 100}%"></i>
                </div>
              </div>
              <span class="num" role="cell">{humanSize(r.size)}</span>
              <span class="num strong" role="cell">
                {r.queued ? "queued" : humanSize(r.disk)}
              </span>
              <span class="num" role="cell">
                {r.safety === "guard" ? "0 B" : maybeSize(r.frees)}
              </span>
              <span class="num" role="cell">{date(r.mtime)}</span>
              <button
                class="info"
                aria-label={`Details of ${r.name}`}
                aria-pressed={selected === r.key}
                title="Show or hide details"
                onclick={(e) => details(r, e)}
                ondblclick={stop}
              >
                <Icon name="info" />
              </button>
            </div>
          {:else}
            <p class="empty">
              {view.filter
                ? "Nothing matches the filter."
                : "This folder is empty."}
            </p>
          {/each}
        </div>
      </div>
      {#if view.total_rows > rows.length}
        <p class="empty">
          {view.total_rows - rows.length} more not shown. Filter to find them.
        </p>
      {/if}
    </div>
  </div>
  <Tray {snapshot} {send} />
</section>

<aside class="inspector" aria-label="Details">
  {#if current}
    <Grip />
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
      {#if detail && current.safety !== "guard"}
        <section>
          <h3>Space</h3>
          <SpaceFigures space={detail} />
          {#if !detail.complete}
            <p>Still scanning: these figures are still growing.</p>
          {/if}
        </section>
      {/if}
      {#if current.mark === "covered"}
        <p class="note">
          A folder above it is marked, so it goes with that one.
        </p>
      {/if}
      {#if current.is_dir}
        <button class="btn wide" onclick={() => open(current)}>
          Open folder
        </button>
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
