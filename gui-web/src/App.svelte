<script lang="ts">
  import { onMount } from "svelte";
  import Browse from "./Browse.svelte";
  import Dialog from "./Dialog.svelte";
  import Docker from "./Docker.svelte";
  import Explorer from "./Explorer.svelte";
  import { humanSize, maybeSize } from "./format";
  import Held from "./Held.svelte";
  import Home from "./Home.svelte";
  import Icon from "./Icon.svelte";
  import List from "./List.svelte";
  import type { IconName } from "./icons";
  import { shortcut } from "./keys";
  import { share } from "./share";
  import { applyTheme, getTheme, setTheme, type Theme } from "./theme";
  import TimeMachine from "./TimeMachine.svelte";
  import type { Transport } from "./transport";
  import type { Command, PageName, Snapshot } from "./types";

  let { transport }: { transport: Transport } = $props();
  // Raw: a snapshot is replaced, never edited, and proxying thousands of rows
  // ten times a second kept clicks waiting.
  let snapshot = $state.raw<Snapshot | null>(null);
  let error = $state<string | null>(null);
  let theme = $state<Theme>(getTheme());
  applyTheme(getTheme());

  onMount(() => transport.subscribe((s) => (snapshot = share(snapshot, s))));

  async function send(command: Command) {
    error = null;
    try {
      await transport.send(command);
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    }
  }

  function pick(next: Theme) {
    theme = next;
    setTheme(next);
  }

  $effect(() => {
    document.documentElement.dataset.animate =
      snapshot?.animate === false ? "off" : "on";
  });

  // In the order of the terminal's menu (`app::SIDEBAR`).
  const nav: [string, [string, IconName, PageName][]][] = [
    [
      "Browse",
      [
        ["Home", "home", "home"],
        ["Explorer", "explorer", "explorer"],
      ],
    ],
    [
      "Clean up",
      [
        ["Leftovers", "leftovers", "leftovers"],
        ["Uninstall", "uninstall", "uninstall"],
        ["Caches & Projects", "caches", "caches"],
        ["Docker", "docker", "docker"],
        ["Time Machine", "time", "time_machine"],
        ["Runtimes", "runtimes", "runtimes"],
      ],
    ],
    ["Kept for now", [["To Be Deleted", "held", "tobedeleted"]]],
  ];

  const pages = nav.flatMap(([, items]) => items.map(([, , page]) => page));
  function key(event: KeyboardEvent) {
    const wanted = snapshot && shortcut(event, snapshot, pages);
    if (!wanted) return;
    event.preventDefault();
    if (wanted === "filter")
      document.querySelector<HTMLInputElement>('input[type="search"]')?.focus();
    else void send(wanted);
  }

  let gauge = $derived(snapshot?.gauge);
  let waiting = $derived(snapshot?.held.items.length ?? 0);
  let tray = $derived(snapshot?.tray);
  /** What snapshots free is never the Mac's figure: "+0 B" would read as
   * nothing to gain. */
  let snapsOnly = $derived(!!tray?.marked && tray.marked === tray.snapshots);
  const percent = (part: number) =>
    gauge?.total ? Math.max(0, Math.min(100, (part / gauge.total) * 100)) : 0;
</script>

<svelte:window onkeydown={key} />

{#if snapshot && gauge && tray}
  <div class="app" inert={!!snapshot.dialog}>
    <aside class="side">
      <div class="drag"></div>
      <div class="brand"><i></i>MacCleanup</div>
      <nav class="nav" aria-label="Pages">
        {#each nav as [group, items] (group)}
          <div class="group">{group}</div>
          {#each items as [title, icon, page] (title)}
            <button
              aria-current={page === snapshot.screen ? "page" : undefined}
              onclick={() => send({ type: "show", page })}
            >
              <Icon name={icon} />{title}
              {#if page === "tobedeleted" && gauge.pending > 0}
                <span class="badge" title="Waiting to be deleted">
                  {waiting ? `${waiting} · ` : ""}{humanSize(gauge.pending)}
                </span>
              {/if}
            </button>
          {/each}
        {/each}
      </nav>
      <div class="gauge" aria-label="Free space">
        <div class="big">
          <span>{humanSize(gauge.free_now)}</span><small>free</small>
        </div>
        <div class="start">{humanSize(gauge.free_start)} free at start</div>
        <div class="sub">
          of {humanSize(gauge.total)}, {humanSize(gauge.pending)} waiting in “To Be
          Deleted”
        </div>
        <div class="bar" role="img" aria-label="Disk use">
          <div
            class="used"
            style:width="{percent(
              gauge.total - gauge.free_now - gauge.pending,
            )}%"
          ></div>
          <div class="held" style:width="{percent(gauge.pending)}%"></div>
          <div
            class="would"
            style:width="{percent(tray.marked ? (tray.frees ?? 0) : 0)}%"
          ></div>
        </div>
        <div class="legend">
          <span>
            {snapsOnly
              ? "Snapshots marked"
              : tray.marked
                ? "If cleaned"
                : "Nothing marked"}
          </span>
          <b>{tray.marked && !snapsOnly ? `+${maybeSize(tray.frees)}` : ""}</b>
        </div>
      </div>
      <div class="theme" role="group" aria-label="Appearance">
        <button aria-pressed={theme === "night"} onclick={() => pick("night")}>
          Night
        </button>
        <button aria-pressed={theme === "day"} onclick={() => pick("day")}>
          Day
        </button>
      </div>
    </aside>

    {#if snapshot.screen === "explorer"}
      <Explorer {snapshot} {send} />
    {:else if snapshot.home}
      <Home {snapshot} {send} />
    {:else if snapshot.time_machine}
      <TimeMachine {snapshot} {send} />
    {:else if snapshot.list}
      <List {snapshot} {send} />
    {:else if snapshot.browse}
      <Browse {snapshot} {send} />
    {:else if snapshot.docker}
      <Docker {snapshot} {send} />
    {:else}
      <Held {snapshot} {send} />
    {/if}
  </div>

  {#if snapshot.dialog}
    <Dialog dialog={snapshot.dialog} {send} animate={snapshot.animate} />
  {/if}
  {#if error}
    <div class="toast on" role="alert">{error}</div>
  {:else if snapshot.notice}
    <div class="toast on" role="status">{snapshot.notice}</div>
  {/if}
{:else}
  <p class="empty">Starting…</p>
{/if}
