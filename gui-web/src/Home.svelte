<script lang="ts">
  import { count, humanSize } from "./format";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import type { PageName, Send, Snapshot } from "./types";
  import Warnings from "./Warnings.svelte";

  let { snapshot, send }: { snapshot: Snapshot; send: Send } = $props();
  let home = $derived(snapshot.home!);

  /** Percent of the volume, never outside the bar. */
  const width = (bytes: number) =>
    `${home.total ? Math.max(0, Math.min(100, (bytes / home.total) * 100)) : 0}%`;
  const compact = new Intl.NumberFormat("en", {
    notation: "compact",
    maximumFractionDigits: 1,
  });
  const icons: Partial<Record<PageName, IconName>> = {
    time_machine: "time",
    docker: "docker",
    tobedeleted: "held",
  };
  const titles: Partial<Record<PageName, string>> = {
    time_machine: "Time Machine",
    docker: "Docker",
    tobedeleted: "To Be Deleted",
  };

  // One click opens; the rest of a double click must not act again.
  const open = (id: string) => (event: MouseEvent) => {
    if (event.detail <= 1) void send({ type: "open_home_folder", id });
  };
  const go = (page: PageName) => (event: MouseEvent) => {
    if (event.detail <= 1) void send({ type: "show", page });
  };
</script>

<section class="main">
  <div class="top">
    <div class="crumbs"><span class="path">Home</span></div>
    <div class="tools">
      <button class="btn" onclick={() => send({ type: "rescan", all: true })}>
        Rescan
      </button>
    </div>
  </div>
  <div class="scroll">
    <Warnings status={snapshot.status} denied={home.denied} />
    <div class="home-free">
      {humanSize(home.free)}<small>
        {home.total
          ? `free of ${humanSize(home.total)} · ${humanSize(Math.max(0, home.total - home.free))} used`
          : "free"}
      </small>
    </div>
    {#if home.total}
      <div class="disk" role="img" aria-label="How the disk is used">
        <i class="slice-yours" style:width={width(home.yours - home.also)}></i>
        <i class="slice-also" style:width={width(home.also)}></i>
        <i class="slice-other" style:width={width(home.other)}></i>
      </div>
    {/if}
    <div class="keys">
      <span>
        <i class="slice-yours"></i>{home.yours_label}
        <b>{humanSize(home.yours)}</b>
      </span>
      {#if home.also > 0}
        <span>
          <i class="slice-also"></i>of it also in snapshots
          <b>{humanSize(home.also)}</b>
        </span>
      {/if}
      <span>
        <i class="slice-other"></i>everything else{home.scanning
          ? " (not all counted yet)"
          : ""}
        <b>{humanSize(home.other)}</b>
      </span>
      <span><i class="slice-free"></i>free <b>{humanSize(home.free)}</b></span>
    </div>
    <div class="scanline" role="status" aria-label="Scan">
      {#if home.scanning}
        <i class="spinner" aria-hidden="true"></i>
      {:else}
        <span class="ok" aria-hidden="true">✓</span>
      {/if}
      {home.scanning ? "Scanning" : "Scan complete"} · {compact.format(
        home.files,
      )} files · {humanSize(home.bytes)} ({humanSize(home.disk)} on disk)
    </div>
    <h2 class="home-section">Biggest folders</h2>
    <div class="table folders">
      <div class="row head">
        <span></span><span>Name</span><span class="num">Size</span>
        <span class="num">On disk</span><span></span>
      </div>
      {#each home.folders as f (f.id)}
        <button class="row" onclick={open(f.id)}>
          <Icon name="folder" />
          <span class="name">
            <span class="line"><span class="t">{f.name}</span></span>
            <span class="share">
              <i style:width="{Math.max(0, Math.min(100, f.share * 100))}%"></i>
            </span>
          </span>
          <span class="num">{humanSize(f.size)}</span>
          <span class="num strong">{humanSize(f.disk)}</span>
          <Icon name="open" />
        </button>
      {:else}
        <p class="empty">{home.scanning ? "(scanning…)" : "(no folders)"}</p>
      {/each}
    </div>
    {#if home.reminders.length}
      <div class="remind">
        {#each home.reminders as r (r.page)}
          <button onclick={go(r.page)}>
            <Icon name={icons[r.page] ?? "info"} />
            <span>{r.text}</span>
            <span class="to">{titles[r.page]}</span>
            <Icon name="open" />
          </button>
        {/each}
      </div>
    {/if}
  </div>
</section>
