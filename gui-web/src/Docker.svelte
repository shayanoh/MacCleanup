<script module lang="ts">
  /** Where each tab was left; the page is destroyed when another is shown (or
   * while looking inside), and this outlives it. */
  const places = new Map<string, { selected: string | null; scroll: number }>();
</script>

<script lang="ts">
  import { tick, untrack } from "svelte";
  import DockerInspector from "./DockerInspector.svelte";
  import { count, humanSize, maybeSize, pageTitles } from "./format";
  import GroupMap from "./GroupMap.svelte";
  import Icon from "./Icon.svelte";
  import Marked from "./Marked.svelte";
  import Tray from "./Tray.svelte";
  import Warnings from "./Warnings.svelte";
  import type {
    DockerLineView,
    DockerPageView,
    Send,
    Snapshot,
    SortKey,
  } from "./types";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();

  // `App` shows this component only while the snapshot carries the page.
  let docker = $derived(snapshot.docker as DockerPageView);
  let shownStatus = $derived(docker.status);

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

  let filter = $state(
    untrack(() => (snapshot.docker as DockerPageView).filter),
  );
  let timer: ReturnType<typeof setTimeout> | undefined;
  let waiting = false;
  function typed() {
    clearTimeout(timer);
    waiting = true;
    timer = setTimeout(sendFilter, 150);
  }
  function sendFilter() {
    clearTimeout(timer);
    waiting = false;
    void send({ type: "set_filter", text: filter });
  }
  // Left unsent, it would land on whatever is shown next.
  $effect(() => () => clearTimeout(timer));

  let table = $state<HTMLElement>();
  let scroller = $state<HTMLElement>();
  let tab = $derived(docker.tab);
  $effect(() => {
    const at = tab;
    untrack(() => {
      clearTimeout(clicking);
      const was = places.get(at);
      selected = was?.selected ?? null;
      // The bridge keeps one inspected line: another tab may have moved it.
      const id = selected;
      if (id && docker.detail?.id !== id && listed(id))
        void send({ type: "inspect", id });
      // As on the list pages: no column slide while the scroll is put back.
      const root = document.documentElement.dataset;
      if (was) root.restoring = "";
      void tick().then(() => {
        if (scroller) scroller.scrollTop = was?.scroll ?? 0;
        requestAnimationFrame(() => delete root.restoring);
      });
    });
  });
  const listed = (id: string) =>
    docker.strip?.id === id || docker.lines.some((x) => x.id === id);
  function keep(patch: { selected?: string | null; scroll?: number }) {
    const was = places.get(tab) ?? { selected: null, scroll: 0 };
    places.set(tab, { ...was, ...patch });
  }
  function choose(id: string | null) {
    selected = id;
    keep({ selected: id });
  }

  const mark = (id: string) =>
    void send({ type: "toggle_mark", page: "docker", id });
  const fold = (l: DockerLineView) =>
    void send({ type: "set_fold", id: l.id, open: !l.open });
  const foldAll = (open: boolean) => void send({ type: "fold_all", open });
  function look(id: string) {
    clearTimeout(clicking);
    if (waiting) sendFilter();
    void send({ type: "look_inside", id });
  }
  function select(id: string) {
    clearTimeout(clicking);
    choose(selected === id ? null : id);
    void send({ type: "inspect", id: selected });
  }
  /** A box of the graph selects its line; the list stays where it is. */
  function pick(id: string) {
    clearTimeout(clicking);
    choose(id);
    void send({ type: "inspect", id });
  }
  // As on the list pages: a line that can be double clicked waits to see that
  // no second click follows.
  // shortcut: the macOS default; a slower system setting is not read.
  const DOUBLE_CLICK = 500;
  let clicking: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(clicking));
  function click(l: DockerLineView, event: MouseEvent) {
    if (event.metaKey) return mark(l.id);
    clearTimeout(clicking);
    if (!l.can_look) return select(l.id);
    if (event.detail > 1) return;
    clicking = setTimeout(() => select(l.id), DOUBLE_CLICK);
  }
  /** The name and its chevron go in at the first click. */
  function enter(l: DockerLineView, event: MouseEvent) {
    if (event.metaKey) return mark(l.id);
    if (event.detail <= 1) look(l.id);
  }
  /** A control inside a line acts alone: the line is not clicked too. */
  function only(event: MouseEvent, act: () => void) {
    event.preventDefault();
    event.stopPropagation();
    act();
  }

  /** The keys every line shares; `true` if one was used. */
  function common(event: KeyboardEvent, id: string) {
    if (event.target !== event.currentTarget) return true;
    const step = (by: number) => {
      const all = Array.from(
        table?.querySelectorAll<HTMLElement>("[data-line]") ?? [],
      );
      all[all.indexOf(event.currentTarget as HTMLElement) + by]?.focus();
    };
    if (event.key === "ArrowDown") step(1);
    else if (event.key === "ArrowUp") step(-1);
    else if (event.key === " ") mark(id);
    else if (event.key === "i") select(id);
    else return false;
    event.preventDefault();
    return true;
  }
  function key(event: KeyboardEvent, l: DockerLineView) {
    if (common(event, l.id)) return;
    if (event.key === "Enter" && l.can_look) look(l.id);
    else if (event.key === "Enter" && l.open !== null) fold(l);
    else if (event.key === "ArrowRight" && l.open === false) fold(l);
    else if (event.key === "ArrowLeft" && l.open === true) fold(l);
    else return;
    event.preventDefault();
  }

  const columns: [SortKey, string][] = [
    ["name", "Name"],
    ["size", "Size"],
    ["frees", "Frees"],
    ["last_used", "Last used"],
    ["created", "Created"],
  ];
  function ariaSort(k: SortKey) {
    if (docker.sort !== k) return undefined;
    return (k === "name") !== docker.reversed ? "ascending" : "descending";
  }
  function frees(f: DockerLineView["frees"]) {
    if (!("bytes" in f)) return f.kind === "none" ? "-" : "shared";
    return `${f.kind === "at_most" ? "≤" : ""}${humanSize(f.bytes)}`;
  }
  const icon = (l: DockerLineView) =>
    l.kind === "volume"
      ? "folder"
      : l.kind === "image" || l.kind === "container"
        ? "docker"
        : "file";
</script>

<section class="main">
  <div class="top">
    <div class="crumbs"><span class="path">{pageTitles.docker}</span></div>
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
    <Warnings status={snapshot.status} />
    {#if shownStatus.error}<p class="warnbar">{shownStatus.error}</p>{/if}
    {#if shownStatus.warning}<p class="warnbar">{shownStatus.warning}</p>{/if}
    {#if shownStatus.reading}
      {@const w = shownStatus.reading}
      <div class="progress" role="status" aria-label="Progress">
        <span>
          {w.phase}
          {#if w.total}
            {w.done}/{w.total}
            <progress max={w.total} value={w.done}></progress>
          {:else}
            <progress></progress>
          {/if}
        </span>
      </div>
    {/if}
    {#if docker.strip}
      {@const s = docker.strip}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div
        class="vmstrip"
        class:sel={selected === s.id}
        role="row"
        aria-label="VM disk"
        tabindex="0"
        onclick={() => select(s.id)}
        onkeydown={(e) => {
          if (common(e, s.id) || e.key !== "Enter") return;
          select(s.id);
        }}
      >
        <input
          class="chk"
          type="checkbox"
          tabindex="-1"
          aria-label="Mark Shrink VM disk"
          checked={s.marked}
          onclick={(e) => only(e, () => mark(s.id))}
        />
        <div>
          <b>Shrink VM disk</b>
          <div class="why">
            {s.text}
            {#if s.marked && s.auto}
              <div class="auto">Marked with your removals</div>
            {/if}
          </div>
        </div>
        <span class="num">≤ {humanSize(s.up_to)}</span>
        <button
          class="info"
          tabindex="-1"
          aria-label="Details of Shrink VM disk"
          aria-pressed={selected === s.id}
          title="Show or hide details"
          onclick={(e) => only(e, () => select(s.id))}
        >
          <Icon name="info" />
        </button>
      </div>
    {/if}
    {#if docker.tabs.length}
      <div class="tabs" role="tablist" aria-label="Parts">
        {#each docker.tabs as t (t.key)}
          <button
            role="tab"
            aria-selected={docker.tab === t.key}
            onclick={() => send({ type: "set_tab", tab: t.key })}
          >
            <b>{t.title}</b>
            <small>{count(t.items, "item")} · {humanSize(t.size)}</small>
            {#if t.marked}<span class="gain">{t.marked} marked</span>{/if}
          </button>
        {/each}
      </div>
    {/if}
    {#if shownStatus.totals}
      {@const t = shownStatus.totals}
      <div class="stats">
        <span><b>{count(t.images, "image")}</b></span>
        <span><b>{count(t.volumes, "volume")}</b></span>
        <span><b>{count(t.cache, "cache record")}</b></span>
        <span><b>{humanSize(t.in_use)}</b>in use inside Docker</span>
      </div>
    {/if}
    {#if docker.graph.length && graph !== "off"}
      <div class="graph">
        <GroupMap
          groups={docker.graph}
          kind={graph}
          {selected}
          hovered={pointed}
          onhover={(id) => (pointed = id)}
          onpick={pick}
        />
      </div>
    {/if}
  </div>

  <div class="list docker" role="table" aria-label="Docker" bind:this={table}>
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
      {#if docker.band}
        {@const b = docker.band}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="row band"
          class:sel={selected === b.id}
          role="row"
          tabindex="0"
          data-line
          data-name={b.title}
          onclick={() => select(b.id)}
          onkeydown={(e) => common(e, b.id)}
        >
          <input
            class="chk"
            type="checkbox"
            tabindex="-1"
            aria-label={`Mark ${b.title}`}
            checked={b.marked > 0 && b.marked >= b.count}
            indeterminate={b.marked > 0 && b.marked < b.count}
            onclick={(e) => only(e, () => mark(b.id))}
          />
          <div class="said" role="cell">
            <b>{b.title}</b>
            <span>{count(b.count, "item")} · {humanSize(b.size)}</span>
            {#if b.marked}
              <span class="gain">
                {b.marked} marked, frees {maybeSize(b.frees)}
              </span>
            {/if}
          </div>
        </div>
      {/if}
      {#if docker.lines.length}
        <div class="card">
          {#each docker.lines as l (l.id)}
            <div
              class="row item"
              class:layer={l.kind === "layer"}
              class:sel={selected === l.id}
              class:hov={pointed === l.id}
              class:dim={l.refused}
              role="row"
              tabindex="0"
              data-line
              data-name={l.name}
              onclick={(e) => click(l, e)}
              ondblclick={() => l.can_look && look(l.id)}
              onkeydown={(e) => key(e, l)}
              onmouseenter={() => (pointed = l.id)}
              onmouseleave={() => (pointed = null)}
            >
              {#if l.kind === "layer"}
                <span></span>
              {:else}
                <input
                  class="chk"
                  type="checkbox"
                  tabindex="-1"
                  aria-label={`Mark ${l.name}`}
                  checked={l.marked}
                  onclick={(e) => only(e, () => mark(l.id))}
                  ondblclick={(e) => e.stopPropagation()}
                />
              {/if}
              <div
                class="name s-{l.safety}"
                role="cell"
                style:--depth={Math.max(0, l.depth - 1)}
              >
                <div class="line">
                  {#if l.open !== null}
                    <button
                      class="fold"
                      tabindex="-1"
                      aria-label={`${l.open ? "Fold" : "Unfold"} ${l.name}`}
                      aria-expanded={l.open}
                      onclick={(e) => only(e, () => fold(l))}
                      ondblclick={(e) => e.stopPropagation()}
                    >
                      <Icon name="open" />
                    </button>
                  {:else if l.kind !== "layer"}
                    <span class="nofold"></span>
                  {/if}
                  {#if l.kind !== "layer"}<i class="dot"></i>{/if}
                  <Icon name={icon(l)} />
                  {#if l.can_look}
                    <button
                      class="go"
                      tabindex="-1"
                      title="Look inside"
                      aria-label={l.name}
                      onclick={(e) => only(e, () => enter(l, e))}
                      ondblclick={(e) => e.stopPropagation()}
                    >
                      <span class="t">
                        <Marked text={l.name} hits={l.hits} />
                      </span>
                      <Icon name="open" />
                    </button>
                  {:else}
                    <span class="t">
                      <Marked text={l.name} hits={l.hits} />
                    </span>
                  {/if}
                  {#each l.tags as tag (tag)}<span class="tag">
                      {tag}
                    </span>{/each}
                </div>
                {#if l.share !== null}
                  <div class="share">
                    <i style:width="{l.share * 100}%"></i>
                  </div>
                {/if}
              </div>
              <span class="num strong" role="cell">
                {l.size === null ? "-" : humanSize(l.size)}
              </span>
              <span class="num" role="cell">{frees(l.frees)}</span>
              <span class="num" role="cell">
                {l.proxy ? "~" : ""}{l.last_used}
              </span>
              <span class="num" role="cell">{l.created}</span>
              <button
                class="info"
                tabindex="-1"
                aria-label={`Details of ${l.name}`}
                aria-pressed={selected === l.id}
                title="Show or hide details"
                onclick={(e) => only(e, () => select(l.id))}
                ondblclick={(e) => e.stopPropagation()}
              >
                <Icon name="info" />
              </button>
            </div>
          {/each}
        </div>
      {/if}
      {#if docker.empty}<p class="empty">{docker.empty}</p>{/if}
      {#if docker.more > 0}
        <p class="empty">{docker.more} more not shown. Filter to find them.</p>
      {/if}
    </div>
  </div>
  <Tray {snapshot} {send} />
</section>

<DockerInspector detail={docker.detail} {send} {look} />
