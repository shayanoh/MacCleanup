<script lang="ts">
  import { untrack } from "svelte";
  import { count, date, humanSize, pageTitles } from "./format";
  import Icon from "./Icon.svelte";
  import Marked from "./Marked.svelte";
  import Reading from "./Reading.svelte";
  import { move, player } from "./navigate";
  import Treemap from "./Treemap.svelte";
  import type { BrowseView, RowView, Send, Snapshot, SortKey } from "./types";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();

  // `App` shows this component only while the snapshot carries the browser.
  let view = $derived(snapshot.browse as BrowseView);
  let up = $derived(view.crumbs[view.crumbs.length - 2]);

  /** The folder's entries as the treemap takes them: one level, one colour. */
  let rows = $derived<RowView[]>(
    view.entries.map((e) => ({
      id: e.id,
      key: e.id,
      name: e.name,
      is_dir: e.is_dir,
      size: e.size,
      disk: e.size,
      frees: null,
      mtime: e.mtime,
      mark: "unmarked",
      queued: false,
      safety: "caution",
      kids: [],
    })),
  );
  let max = $derived(Math.max(1, ...rows.map((r) => r.disk)));

  let selected = $state<string | null>(null);
  let pointed = $state<string | null>(null);
  type Graph = "treemap" | "bars" | "off";
  const graphs: [Graph, string][] = [
    ["treemap", "Treemap"],
    ["bars", "Bars"],
    ["off", "Hide"],
  ];
  let graph = $state<Graph>(
    graphs.find(([k]) => k === localStorage.getItem("browse-graph"))?.[0] ??
      "treemap",
  );
  function draw(kind: Graph) {
    graph = kind;
    localStorage.setItem("browse-graph", kind);
  }
  let filter = $state(untrack(() => (snapshot.browse as BrowseView).filter));
  let timer: ReturnType<typeof setTimeout> | undefined;
  function typed() {
    clearTimeout(timer);
    timer = setTimeout(() => send({ type: "set_filter", text: filter }), 150);
  }
  // Left unsent, it would land on the Docker page's filter.
  $effect(() => () => clearTimeout(timer));

  // As in the Explorer: the folder shown changes only once it has been read,
  // and the old picture moves out of the way.
  let path = $derived(view.crumbs.map((c) => c.name).join("/"));
  let mapStage = $state<HTMLElement>();
  let listStage = $state<HTMLElement>();
  let moving = $state(false);
  let hovered = $derived(moving ? null : pointed);
  const animate = player((on) => (moving = on));
  let shown = "";
  // shortcut: the macOS default; a slower system setting is not read.
  const DOUBLE_CLICK = 500;
  // The click that opened the browser may have a second one still on its way.
  let arrived = performance.now();
  $effect.pre(() => {
    const next = path;
    untrack(() => {
      if (!shown || next === shown) {
        shown = next;
        return;
      }
      const step = move(shown, next);
      shown = next;
      arrived = performance.now();
      selected = null;
      pointed = null;
      clearTimeout(timer);
      filter = "";
      if (
        step &&
        snapshot.animate &&
        !matchMedia("(prefers-reduced-motion: reduce)").matches
      )
        void animate(mapStage, listStage, step);
    });
  });

  // A filter still waiting to be sent belongs to the folder being left.
  function go(id: string) {
    clearTimeout(timer);
    void send({ type: "browse_to", id });
  }
  const open = (r: RowView) => {
    if (r.is_dir) go(r.key);
  };
  /** A way up acts at the first click only: a listing outlasts a double click,
   * and a second one would be refused or go up twice. */
  function above(id: string, event: MouseEvent) {
    if (event.detail <= 1) go(id);
  }
  function back() {
    clearTimeout(timer);
    void send({ type: "browse_back" });
  }
  function doubleClick(r: RowView) {
    // The second click of the one that opened this folder is not a new one.
    if (performance.now() - arrived > DOUBLE_CLICK) open(r);
  }
  /** The name and its chevron open the folder at the first click. */
  function enter(r: RowView, event: MouseEvent) {
    event.stopPropagation();
    if (event.detail <= 1) open(r);
  }
  function key(event: KeyboardEvent, r: RowView) {
    if (event.target !== event.currentTarget) return;
    const el = event.currentTarget as HTMLElement;
    const step = (other: Element | null) => {
      if (other instanceof HTMLElement && other.tabIndex === 0) other.focus();
    };
    if (event.key === "ArrowDown") step(el.nextElementSibling);
    else if (event.key === "ArrowUp") step(el.previousElementSibling);
    else if (event.key === "Enter") open(r);
    else if (event.key === "Backspace" && up) go(up.id);
    else return;
    event.preventDefault();
  }

  const columns: [SortKey, string][] = [
    ["name", "Name"],
    ["size", "Size"],
    ["modified", "Modified"],
  ];
  function ariaSort(k: SortKey) {
    if (view.sort !== k) return undefined;
    return (k === "name") !== view.reversed ? "ascending" : "descending";
  }
  let byId = $derived(new Map(view.entries.map((e) => [e.id, e])));
</script>

<section class="main">
  <div class="top">
    <button class="btn primary" onclick={back}>
      ← Back to {pageTitles.docker}
    </button>
    <div class="crumbs">
      <button
        class="btn up"
        disabled={!up}
        onclick={(e) => up && above(up.id, e)}
      >
        <Icon name="up" />Up
      </button>
      <button onclick={back}>{pageTitles.docker}</button>
      {#each view.crumbs as c (c.id)}
        <span>›</span>
        <button onclick={(e) => above(c.id, e)}>{c.name}</button>
      {/each}
    </div>
    <div class="tools">
      <button class="btn" onclick={() => send({ type: "rescan", all: false })}>
        Rescan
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
    {#if view.error}<p class="warnbar">{view.error}</p>{/if}
    <div class="stats steady">
      <span><b>{count(view.items, "item")}</b></span>
      <span>
        <b>{humanSize(view.total)}</b>folders counted with everything inside
      </span>
      <Reading
        work={view.loading
          ? { phase: "reading the folder", done: 0, total: 0 }
          : null}
      />
    </div>

    {#if graph !== "off"}
      <div class="stage" bind:this={mapStage}>
        {#if graph === "treemap"}
          <Treemap
            {rows}
            plain
            gliding={false}
            {moving}
            {selected}
            {hovered}
            onhover={(n) => (pointed = n)}
            onclick={(r) => (selected = r.key)}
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
                onclick={() => (selected = r.key)}
                ondblclick={() => doubleClick(r)}
                onmouseenter={() => (pointed = r.key)}
                onmouseleave={() => (pointed = null)}
              >
                <span class="label">{r.name}</span>
                <div class="track">
                  <div
                    class="fill s-caution"
                    style:width="{(r.disk / max) * 100}%"
                  ></div>
                </div>
                <span class="num">{humanSize(r.size)}</span>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
    <p class="readonly">Read-only: nothing here can be changed.</p>
  </div>

  <div class="list browse" role="table" aria-label="Folder contents">
    <div class="headbar">
      <div class="row head" role="row">
        {#if up}
          <button
            class="upper"
            aria-label="Go up a folder"
            title="Go up a folder"
            onclick={(e) => above(up.id, e)}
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
              title={`${r.name}\n${humanSize(r.size)}`}
              onclick={() => (selected = r.key)}
              ondblclick={() => doubleClick(r)}
              onkeydown={(e) => key(e, r)}
              onmouseenter={() => (pointed = r.key)}
              onmouseleave={() => (pointed = null)}
            >
              <span></span>
              <div class="name s-caution" role="cell">
                <div class="line">
                  <Icon name={r.is_dir ? "folder" : "file"} />
                  {#if r.is_dir}
                    <button
                      class="go"
                      tabindex="-1"
                      title="Open this folder"
                      aria-label={r.name}
                      onclick={(e) => enter(r, e)}
                      ondblclick={(e) => e.stopPropagation()}
                    >
                      <span class="t">
                        <Marked
                          text={r.name}
                          hits={byId.get(r.key)?.hits ?? []}
                        />
                      </span>
                      <Icon name="open" />
                    </button>
                  {:else}
                    <span class="t">
                      <Marked
                        text={r.name}
                        hits={byId.get(r.key)?.hits ?? []}
                      />
                    </span>
                  {/if}
                </div>
                <div class="share">
                  <i style:width="{(byId.get(r.key)?.share ?? 0) * 100}%"></i>
                </div>
              </div>
              <span class="num strong" role="cell">{humanSize(r.size)}</span>
              <span class="num" role="cell">{date(r.mtime)}</span>
              <span></span>
            </div>
          {/each}
          {#if view.empty}<p class="empty">{view.empty}</p>{/if}
        </div>
      </div>
      {#if view.more > 0}
        <p class="empty">{view.more} more not shown. Filter to find them.</p>
      {/if}
    </div>
  </div>
</section>
