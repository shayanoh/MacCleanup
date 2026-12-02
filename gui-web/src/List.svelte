<script module lang="ts">
  /** Where each list and tab was left: a page is destroyed when another one is
   * shown, and this outlives it. */
  const places = new Map<string, { selected: string | null; scroll: number }>();
</script>

<script lang="ts">
  import { tick, untrack } from "svelte";
  import { count, date, humanSize, maybeSize, pageTitles } from "./format";
  import GroupMap from "./GroupMap.svelte";
  import Icon from "./Icon.svelte";
  import ListInspector from "./ListInspector.svelte";
  import Marked from "./Marked.svelte";
  import Tray from "./Tray.svelte";
  import Warnings from "./Warnings.svelte";
  import type { LineView, ListView, Send, Snapshot, SortKey } from "./types";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();

  type Section = Extract<LineView, { kind: "section" }>;
  type Group = Extract<LineView, { kind: "group" }>;
  type Row = Extract<LineView, { kind: "row" }>;
  type Block =
    | { id: string; section: Section }
    | { id: string; group: Group | null; rows: Row[] };

  // `App` shows this component only while the snapshot carries a list.
  let list = $derived(snapshot.list as ListView);
  let status = $derived(snapshot.status);

  /** The lines as cards: a band, or a group with its rows. */
  let blocks = $derived.by(() => {
    const out: Block[] = [];
    for (const line of list.lines) {
      const last = out[out.length - 1];
      if (line.kind === "section") out.push({ id: line.id, section: line });
      else if (line.kind === "group")
        out.push({ id: line.id, group: line, rows: [] });
      else if (last && "rows" in last) last.rows.push(line);
      else out.push({ id: line.id, group: null, rows: [line] });
    }
    return out;
  });

  /** Items of the groups under each section band. */
  let sectionItems = $derived.by(() => {
    const out = new Map<string, number>();
    let band = "";
    for (const line of list.lines) {
      if (line.kind === "section") band = line.id;
      else if (line.kind === "group")
        out.set(band, (out.get(band) ?? 0) + line.items);
    }
    return out;
  });

  // Selection is the page's own; the details are whatever the bridge sends.
  let selected = $state<string | null>(null);
  let pointed = $state<string | null>(null);
  type Graph = "treemap" | "bars" | "off";
  const graphs: [Graph, string][] = [
    ["treemap", "Treemap"],
    ["bars", "Bars"],
    ["off", "Hide"],
  ];
  const stored = localStorage.getItem("list-graph");
  let graph = $state<Graph>(
    graphs.find(([k]) => k === stored)?.[0] ?? "treemap",
  );
  function draw(kind: Graph) {
    graph = kind;
    localStorage.setItem("list-graph", kind);
  }
  let chosen = $derived(list.lines.find((x) => x.id === selected) ?? null);
  let filter = $state("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  let table = $state<HTMLElement>();
  let scroller = $state<HTMLElement>();
  // Another page or tab: its selection and scroll as they were left. Derived,
  // so that only that runs this: every snapshot replaces the object itself.
  let spot = $derived(`${snapshot.screen}:${list.tab ?? ""}`);
  $effect(() => {
    const at = spot;
    untrack(() => {
      clearTimeout(clicking);
      const was = places.get(at);
      selected = was?.selected ?? null;
      // The bridge keeps one inspected line a page: the other tab may have
      // moved it.
      const id = selected;
      if (id && list.detail?.id !== id && list.lines.some((x) => x.id === id))
        void send({ type: "inspect", id });
      // The scroll was measured at the final width: the details column must
      // not still be sliding in, or the browser shifts the list under it.
      const root = document.documentElement.dataset;
      if (was) root.restoring = "";
      void tick().then(() => {
        if (scroller) scroller.scrollTop = was?.scroll ?? 0;
        requestAnimationFrame(() => delete root.restoring);
      });
    });
  });
  function keep(patch: { selected?: string | null; scroll?: number }) {
    const was = places.get(spot) ?? { selected: null, scroll: 0 };
    places.set(spot, { ...was, ...patch });
  }
  function choose(id: string | null) {
    selected = id;
    keep({ selected: id });
  }
  // Another page: its own filter.
  let screen = $derived(snapshot.screen);
  $effect(() => {
    void screen;
    untrack(() => {
      clearTimeout(timer);
      filter = list.filter;
    });
  });

  function typed() {
    clearTimeout(timer);
    timer = setTimeout(() => send({ type: "set_filter", text: filter }), 150);
  }

  const markable = (line: LineView) =>
    line.kind !== "row" || (line.locked === null && line.mark !== "covered");
  const mark = (line: LineView) => {
    if (markable(line))
      void send({ type: "toggle_mark", page: snapshot.screen, id: line.id });
  };
  const fold = (g: Group) =>
    void send({ type: "set_fold", id: g.id, open: !g.open });
  const foldAll = (open: boolean) => void send({ type: "fold_all", open });
  function show(r: Row) {
    clearTimeout(clicking);
    void send({ type: "show_in_explorer", id: r.id });
  }
  function select(line: LineView) {
    clearTimeout(clicking);
    choose(selected === line.id ? null : line.id);
    void send({ type: "inspect", id: selected });
  }
  /** A box of the graph selects its header; the list stays where it is. */
  function pick(id: string) {
    clearTimeout(clicking);
    choose(id);
    void send({ type: "inspect", id });
  }
  // As in the Explorer: an item that can be double clicked waits to see that
  // no second click follows.
  // shortcut: the macOS default; a slower system setting is not read.
  const DOUBLE_CLICK = 500;
  let clicking: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(clicking));
  function click(line: LineView, event: MouseEvent) {
    if (event.metaKey) return mark(line);
    clearTimeout(clicking);
    if (line.kind !== "row" || !line.can_show) return select(line);
    if (event.detail > 1) return;
    clicking = setTimeout(() => select(line), DOUBLE_CLICK);
  }
  /** The name and its chevron go there at the first click. */
  function enter(r: Row, event: MouseEvent) {
    if (event.metaKey) return mark(r);
    if (event.detail <= 1) show(r);
  }
  /** A control inside a line acts alone: the line is not clicked too. */
  function only(event: MouseEvent, act: () => void) {
    event.preventDefault();
    event.stopPropagation();
    act();
  }

  function key(event: KeyboardEvent, line: LineView) {
    if (event.target !== event.currentTarget) return;
    const step = (by: number) => {
      const all = Array.from(
        table?.querySelectorAll<HTMLElement>("[data-line]") ?? [],
      );
      all[all.indexOf(event.currentTarget as HTMLElement) + by]?.focus();
    };
    if (event.key === "ArrowDown") step(1);
    else if (event.key === "ArrowUp") step(-1);
    else if (event.key === " ") mark(line);
    else if (event.key === "i") select(line);
    else if (event.key === "Enter" && line.kind === "group") fold(line);
    else if (event.key === "Enter" && line.kind === "row" && line.can_show)
      show(line);
    else return;
    event.preventDefault();
  }

  // Uninstall's date is the app's last use, 0 for never, as in the terminal.
  let opened = $derived(snapshot.screen === "uninstall");
  let columns = $derived<[SortKey, string][]>([
    ["name", "Name"],
    ["size", "Size"],
    ["disk", "On disk"],
    ["frees", "Frees"],
    ["modified", opened ? "Opened" : "Modified"],
  ]);
  const when = (mtime: number) =>
    opened && mtime <= 0 ? "never" : date(mtime);
  function ariaSort(k: SortKey) {
    if (list.sort !== k) return undefined;
    return (k === "name") !== list.reversed ? "ascending" : "descending";
  }
  let works = $derived(
    [status.apps, status.tools, status.building].filter((w) => w !== null),
  );
</script>

<section class="main">
  <div class="top">
    <div class="crumbs">
      <span class="path">{pageTitles[snapshot.screen]}</span>
    </div>
    <div class="tools">
      <button class="btn" onclick={() => send({ type: "rescan", all: true })}>
        Rescan
      </button>
      <button class="btn" onclick={() => foldAll(false)}>Fold all</button>
      <button class="btn" onclick={() => foldAll(true)}>Unfold all</button>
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
    <Warnings {status} />
    {#if status.scanning || works.length}
      <div class="progress" role="status" aria-label="Progress">
        {#if status.scanning}<span>Scanning… {status.files} files</span>{/if}
        {#each works as w, i (i)}
          <span>
            {w.phase}
            {#if w.total}
              {w.done}/{w.total}
              <progress max={w.total} value={w.done}></progress>
            {:else}
              <progress></progress>
            {/if}
          </span>
        {/each}
      </div>
    {/if}
    {#if list.tabs.length}
      <div class="tabs" role="tablist" aria-label="Parts">
        {#each list.tabs as t (t.key)}
          <button
            role="tab"
            aria-selected={list.tab === t.key}
            onclick={() => send({ type: "set_tab", tab: t.key })}
          >
            <b>{t.title}</b>
            <small>{count(t.items, "item")} · {humanSize(t.disk)}</small>
            {#if t.marked}<span class="gain">{t.marked} marked</span>{/if}
          </button>
        {/each}
      </div>
    {/if}
    <div class="stats">
      <span><b>{count(list.items, "item")}</b></span>
      <span><b>{humanSize(list.size)}</b>of files</span>
      <span><b>{humanSize(list.disk)}</b>on disk</span>
      {#if list.filter}<span>{list.shown} shown of {list.items}</span>{/if}
    </div>

    {#if list.graph.length && graph !== "off"}
      <div class="graph">
        <GroupMap
          groups={list.graph}
          kind={graph}
          {selected}
          hovered={pointed}
          onhover={(id) => (pointed = id)}
          onpick={pick}
        />
      </div>
    {/if}
  </div>

  <div class="list" role="table" aria-label="List" bind:this={table}>
    <div class="headbar">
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
        <span></span>
      </div>
    </div>
    <div
      class="scroll"
      bind:this={scroller}
      onscroll={(e) => keep({ scroll: e.currentTarget.scrollTop })}
    >
      {#each blocks as block (block.id)}
        {#if "section" in block}
          {@const s = block.section}
          {@const items = sectionItems.get(s.id) ?? 0}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="row band"
            class:sel={selected === s.id}
            role="row"
            tabindex="0"
            data-line
            data-name={s.title}
            onclick={(e) => click(s, e)}
            onkeydown={(e) => key(e, s)}
          >
            <input
              class="chk"
              type="checkbox"
              tabindex="-1"
              aria-label={`Mark ${s.title}`}
              checked={s.marked > 0 && s.marked >= items}
              indeterminate={s.marked > 0 && s.marked < items}
              onclick={(e) => only(e, () => mark(s))}
            />
            <div class="said" role="cell">
              <b>{s.title}</b>
              <span>{humanSize(s.disk)} on disk</span>
              {#if s.marked}
                <span class="gain">
                  {s.marked} marked, frees {maybeSize(s.frees)}
                </span>
              {/if}
              {#if s.waiting}
                <span>home folder still scanning: Frees fills in…</span>
              {/if}
            </div>
          </div>
        {:else}
          <div class="card">
            {#if block.group}
              {@const g = block.group}
              <div
                class="row ghead"
                class:sel={selected === g.id}
                class:hov={pointed === g.id}
                class:dim={g.apple || g.running}
                role="row"
                tabindex="0"
                data-line
                data-id={g.id}
                data-name={g.title}
                onclick={(e) => click(g, e)}
                onkeydown={(e) => key(e, g)}
                onmouseenter={() => (pointed = g.id)}
                onmouseleave={() => (pointed = null)}
              >
                <input
                  class="chk"
                  type="checkbox"
                  tabindex="-1"
                  aria-label={`Mark ${g.title}`}
                  checked={g.marked > 0 && g.marked >= g.items}
                  indeterminate={g.marked > 0 && g.marked < g.items}
                  onclick={(e) => only(e, () => mark(g))}
                />
                <div class="name" role="cell">
                  <div class="line">
                    <button
                      class="fold"
                      tabindex="-1"
                      aria-label={`${g.open ? "Fold" : "Unfold"} ${g.title}`}
                      aria-expanded={g.open}
                      onclick={(e) => only(e, () => fold(g))}
                    >
                      <Icon name="open" />
                    </button>
                    <span class="t">
                      <Marked text={g.title} hits={g.hits} />
                    </span>
                    {#if g.apple}<span class="tag">Apple's own</span>{/if}
                    {#if g.running}<span class="tag">running</span>{/if}
                  </div>
                  <div class="why">
                    {g.subtitle}{g.marked
                      ? ` · ${g.marked}/${g.items} marked`
                      : ""}
                  </div>
                </div>
                <span class="num" role="cell">{humanSize(g.size)}</span>
                <span class="num strong" role="cell">{humanSize(g.disk)}</span>
                <span class="num" role="cell">{maybeSize(g.frees)}</span>
                <span class="num" role="cell">{when(g.mtime)}</span>
                <span></span>
              </div>
            {/if}
            {#each block.rows as r (r.id)}
              <div
                class="row item"
                class:sel={selected === r.id}
                class:dim={r.locked !== null}
                role="row"
                tabindex="0"
                data-line
                data-name={r.name}
                onclick={(e) => click(r, e)}
                ondblclick={() => r.can_show && show(r)}
                onkeydown={(e) => key(e, r)}
              >
                <input
                  class="chk"
                  type="checkbox"
                  tabindex="-1"
                  aria-label={`Mark ${r.name}`}
                  checked={r.mark !== "unmarked"}
                  disabled={!markable(r)}
                  onclick={(e) => only(e, () => mark(r))}
                  ondblclick={(e) => e.stopPropagation()}
                />
                <div class="name s-{r.safety}" role="cell">
                  <div class="line">
                    <i class="dot"></i>
                    <Icon
                      name={r.command !== null
                        ? "command"
                        : r.is_dir
                          ? "folder"
                          : "file"}
                    />
                    {#if r.can_show}
                      <button
                        class="go"
                        tabindex="-1"
                        title="Show in Explorer"
                        aria-label={r.name}
                        onclick={(e) => only(e, () => enter(r, e))}
                        ondblclick={(e) => e.stopPropagation()}
                      >
                        <span class="t">
                          <Marked text={r.name} hits={r.hits} />
                        </span>
                        <Icon name="open" />
                      </button>
                    {:else}
                      <span class="t">
                        <Marked text={r.name} hits={r.hits} />
                      </span>
                    {/if}
                    {#if r.kept}<span class="kept">kept</span>{/if}
                    {#if r.locked}
                      <span class="tag">
                        {r.locked === "apple" ? "Apple's" : "running"}
                      </span>
                    {/if}
                    {#if r.scanning !== null}
                      <span class="tag">scanning, {r.scanning} files</span>
                    {/if}
                  </div>
                  <div class="why">{r.regen}</div>
                  {#if r.command !== null}
                    <div class="cmd"><em>Runs</em>{r.command}</div>
                  {/if}
                  <div class="share">
                    <i style:width="{r.share * 100}%"></i>
                  </div>
                </div>
                <span class="num" role="cell">{humanSize(r.size)}</span>
                <span class="num strong" role="cell">
                  {r.queued ? "queued" : humanSize(r.disk)}
                </span>
                <span class="num" role="cell">
                  {r.command !== null ? "≤" : ""}{maybeSize(r.frees)}
                </span>
                <span class="num" role="cell">{when(r.mtime)}</span>
                <button
                  class="info"
                  tabindex="-1"
                  aria-label={`Details of ${r.name}`}
                  aria-pressed={selected === r.id}
                  title="Show or hide details"
                  onclick={(e) => only(e, () => select(r))}
                  ondblclick={(e) => e.stopPropagation()}
                >
                  <Icon name="info" />
                </button>
              </div>
            {/each}
          </div>
        {/if}
      {/each}
      {#if list.empty}<p class="empty">{list.empty}</p>{/if}
      {#if list.more > 0}
        <p class="empty">{list.more} more not shown. Filter to find them.</p>
      {/if}
    </div>
  </div>
  <Tray {snapshot} {send} />
</section>

<ListInspector {list} line={chosen} page={snapshot.screen} {send} />
