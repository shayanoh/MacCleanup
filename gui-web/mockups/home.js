// Clickable Home and Time Machine mockup. Data is made up; nothing here
// reads the disk or runs tmutil.
"use strict";

const ICONS = {
  home: "M3 8.5 8 4l5 4.5V13H3z",
  folder:
    "M2 5.5A1.5 1.5 0 0 1 3.5 4H6l1.5 1.5h5A1.5 1.5 0 0 1 14 7v4.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5z",
  leftovers: "M3 4h10M6 4V3h4v1M4.5 4l.6 8.5h5.8L11.5 4",
  uninstall: "M3 3h4v4H3zM9 3h4v4H9zM3 9h4v4H3zM9.5 9.5l3 3M12.5 9.5l-3 3",
  caches: "M8 3 2.5 6 8 9l5.5-3zM2.5 9 8 12l5.5-3",
  runtimes: "M5 5h6v6H5zM7 3v2M9 3v2M7 11v2M9 11v2M3 7h2M3 9h2M11 7h2M11 9h2",
  docker:
    "M2.5 6.5h11v5a1.5 1.5 0 0 1-1.5 1.5H4a1.5 1.5 0 0 1-1.5-1.5zM4 6.5V4.5h2.5v2M6.5 4.5H9v2",
  time: "M8 3.5a4.5 4.5 0 1 1-4.2 3M3 3.5v3h3M8 6v2.5l1.5 1",
  held: "M2.5 4h11v2.5h-11zM3.5 6.5V12h9V6.5M6.5 9h3",
  open: "M6 3.5 10.5 8 6 12.5",
};
const icon = (name) =>
  `<svg class="icon" viewBox="0 0 16 16"><path d="${ICONS[name]}"/></svg>`;

const STATES = {
  home: "Home: scan complete",
  "home-scanning": "Home: scanning",
  "home-warning": "Home: no Full Disk Access",
  "home-quiet": "Home: no reminders",
  "tm-idle": "Time Machine: nothing measured",
  "tm-measuring": "Time Machine: measuring, queued",
  "tm-marked": "Time Machine: measured, marked",
  "tm-mixed": "Time Machine: folders marked too",
  "tm-review": "Time Machine: review",
  "tm-finish": "Time Machine: finish, settling",
  "tm-reading": "Time Machine: reading",
  "tm-empty": "Time Machine: no snapshots",
  "tm-error": "Time Machine: tmutil failed",
};

const FOLDERS = [
  ["Library", "70.2 GB", "61.4 GB", 100],
  ["Developer", "52.0 GB", "48.7 GB", 79],
  ["programming", "41.8 GB", "33.1 GB", 54],
  ["Movies", "28.4 GB", "28.4 GB", 46],
  ["Downloads", "12.9 GB", "12.6 GB", 21],
];

const D1 = "2026-12-01 09:00:12";
const D2 = "2026-12-02 09:00:40";
const D3 = "2026-12-03 09:00:03";
const SYSTEM = "com.apple.os.update-3D4C8E1F9A";

let state = STATES[location.hash.slice(1)] ? location.hash.slice(1) : "home";
let marks = new Set();
let tick = 0;
let measured = {};
let queue = [];
let running = null;
let deleted = [];

document.documentElement.dataset.theme =
  new URLSearchParams(location.search).get("theme") === "day"
    ? "light"
    : "dark";

// `keep` carries the marks and measurements from a button on the page; the
// state picker starts fresh.
function enter(next, keep = false) {
  const had = keep ? [...marks] : [];
  const known = keep ? measured : {};
  state = next;
  location.hash = next;
  tick = 0;
  marks = new Set();
  measured = {};
  queue = [];
  running = null;
  if (next === "tm-measuring") {
    running = D1;
    queue = [D2];
  }
  deleted = [];
  if (["tm-marked", "tm-mixed", "tm-review", "tm-finish"].includes(next)) {
    measured = had.length ? known : { [D1]: [730, 1200], [D2]: [2400, 2700] };
    marks = new Set(had.length ? had : [D1, D3]);
  }
  if (next === "tm-finish") {
    deleted = [...marks];
    marks = new Set();
  }
  render();
}

const gb = (mb) =>
  mb >= 1000 ? `${(mb / 1000).toFixed(1)} GB` : `${mb} MB`;
const range = ([lo, hi]) => (lo === hi ? gb(lo) : `${gb(lo)} - ${gb(hi)}`);
const sum = (dates) =>
  dates.reduce(
    (a, d) => [a[0] + measured[d][0], a[1] + measured[d][1]],
    [0, 0],
  );

function side() {
  const page = state.startsWith("tm") ? "Time Machine" : "Home";
  const groups = [
    [
      "Browse",
      [
        ["home", "Home"],
        ["folder", "Explorer"],
      ],
    ],
    [
      "Clean up",
      [
        ["leftovers", "Leftovers"],
        ["uninstall", "Uninstall"],
        ["caches", "Caches & Projects"],
        ["runtimes", "Runtimes"],
        ["docker", "Docker"],
        ["time", "Time Machine"],
      ],
    ],
    ["Kept for now", [["held", "To Be Deleted"]]],
  ];
  return `<aside class="side"><div class="drag"></div><div class="brand"><i></i>MacCleanup</div>
  <nav class="nav">${groups.map(([g, items]) => `<div class="group">${g}</div>${items.map(([i, t]) => `<button data-nav="${t}" ${t === page ? 'aria-current="page"' : ""}>${icon(i)}${t}</button>`).join("")}`).join("")}</nav>
  <div class="gauge"><div class="big"><span>120 GB</span><small>free</small></div><div class="sub">of 994 GB, 4.2 GB waiting in “To Be Deleted”</div>
  <div class="bar"><div class="used" style="width:88%"></div><div class="held" style="width:1%"></div></div></div>
  <div class="theme"><button data-theme="night">Night</button><button data-theme="day">Day</button></div></aside>`;
}

const picker = () =>
  `<select class="states" id="states" aria-label="Mockup state">${Object.entries(
    STATES,
  )
    .map(
      ([k, t]) =>
        `<option value="${k}" ${k === state ? "selected" : ""}>${t}</option>`,
    )
    .join("")}</select>`;

const topbar = (title, tools) =>
  `<div class="top"><div class="crumbs"><span class="path">${title}</span></div><div class="tools">${tools}</div></div>`;

function home() {
  const scanning = state === "home-scanning";
  const warn = state === "home-warning";
  const quiet = state === "home-quiet";
  const grown = scanning ? Math.min(1, 0.45 + tick * 0.02) : 1;
  // Percent of the disk.
  const also = scanning ? 2.1 * grown : 3.8;
  const yours = scanning ? 41 * grown : 41;
  const other = 88 - yours;
  const key = (cls, words, value) =>
    `<span><i class="${cls}"></i>${words}<b>${value}</b></span>`;
  const files = scanning ? (grown * 2.1).toFixed(1) : "2.1";
  const reminders = [
    ["time", "38 GB of your files are also in snapshots", "Time Machine"],
    ["docker", "Docker's disk takes 64 GB on this Mac", "Docker"],
    [
      "held",
      "To Be Deleted holds 4.2 GB, empty it to free the space",
      "To Be Deleted",
    ],
  ];
  return `<div class="app">${side()}<section class="main">
    ${topbar("Home", '<button class="btn" data-toast="Rescans everything">Rescan</button>')}
    <div class="scroll">
      ${warn ? '<p class="warnbar">Full Disk Access is missing: 214 folders could not be read. Grant it to MacCleanup in System Settings, Privacy &amp; Security, then open the app again.</p>' : ""}
      <div class="free">120 GB<small>free of 994 GB · 874 GB used</small></div>
      <div class="disk" role="img" aria-label="Disk use">
        <i class="yours" style="width:${yours - also}%"></i><i class="also" style="width:${also}%"></i><i class="other" style="width:${other}%"></i><i class="freeslice" style="width:12%"></i></div>
      <div class="keys">
        ${key("yours", "your folder", scanning ? `${Math.round(yours * 9.94)} GB` : "410 GB")}
        ${key("also", "of it also in snapshots", scanning ? `${Math.round(also * 9.94)} GB` : "38 GB")}
        ${key("other", scanning ? "everything else (not all counted yet)" : "everything else", scanning ? `${Math.round(other * 9.94)} GB` : "464 GB")}
        ${key("freeslice", "free", "120 GB")}</div>
      <div class="scanline">${scanning ? '<i class="spinner"></i>Scanning' : '<span class="ok">✓</span>Scan complete'} · ${files}M files · ${scanning ? `${Math.round(grown * 430)} GB (${Math.round(grown * 410)} GB on disk)` : "430 GB (410 GB on disk)"}</div>
      <div class="section">Biggest folders</div>
      <div class="table folders">
        <div class="row head"><span></span><span>Name</span><span class="num">Size</span><span class="num">On disk</span><span></span></div>
        ${FOLDERS.map(([n, s, d, share]) => `<button class="row" data-toast="Opens the Explorer inside ${n}, with “← Back to Home”" style="width:100%;text-align:left;background:none;border-width:1px 0 0">${icon("folder")}<span class="name"><span class="line"><span class="t">${n}</span></span><span class="share"><i style="display:block;width:${share * grown}%"></i></span></span><span class="num">${s}</span><span class="num strong">${d}</span>${icon("open")}</button>`).join("")}
      </div>
      ${quiet ? "" : `<div class="remind">${reminders.map(([i, t, to]) => `<button data-nav="${to}">${icon(i)}<span>${t}</span><span class="to">${to}</span>${icon("open")}</button>`).join("")}</div>`}
    </div></section></div>`;
}

function cellOf(date) {
  if (running === date) {
    const files = tick * 9;
    const text = tick < 3 ? "mounting…" : `${files}k files, ${gb(tick * 90)}`;
    return `<span class="cell"><i class="spinner"></i><span class="busy">${text}</span></span>`;
  }
  if (queue.includes(date))
    return '<span class="cell"><span class="busy">queued</span></span>';
  if (measured[date]) return `<span class="cell">${range(measured[date])}</span>`;
  return `<span class="cell"><button class="btn" data-measure="${date}">Measure</button></span>`;
}

function snapshotRow(date) {
  return `<div class="row item" role="row" data-mark="${date}">
    <input class="chk" type="checkbox" aria-label="Mark ${date}" data-mark="${date}" ${marks.has(date) ? "checked" : ""}>
    <div class="name s-caution"><div class="line"><i class="dot"></i><span class="t">${date}</span></div></div>
    <span class="num">${cellOf(date)}</span><span class="num">Time Machine</span></div>`;
}

const left = () => [D1, D2, D3].filter((d) => !deleted.includes(d));

function headline() {
  const all = left().length;
  if (!all) return "no Time Machine snapshot";
  const done = left().filter((d) => measured[d]);
  if (!done.length)
    return `${all} snapshot${all === 1 ? "" : "s"} · what deleting them frees is not measured yet`;
  if (all === 1) return `1 snapshot · deleting it frees about ${range(sum(done))}`;
  return `measured ${done.length} of ${all}: about ${range(sum(done))} added up; deleting them can free more (data two share is in neither)`;
}

function marked() {
  const known = [...marks].filter((d) => measured[d]);
  const n = marks.size;
  const s = known.length ? sum(known) : null;
  const rest = n - known.length;
  const words =
    `${n} snapshot${n === 1 ? "" : "s"} marked · ` +
    (s
      ? `measured ${range(s)} added up${rest ? `, ${rest} not measured` : ""}`
      : "not measured");
  return { n, s, words };
}

function tray() {
  if (!marks.size) return "";
  const { s, words } = marked();
  const mixed = state === "tm-mixed";
  const [gain, from, cls] = mixed
    ? ["+3.1 GB", "120 GB free becomes 123 GB", ""]
    : [
        s ? `≥ ${gb(s[0])}` : "not measured",
        "at least, by deleting the marked snapshots",
        s ? "" : "words",
      ];
  return `<div class="tray on"><div class="eq"><span class="gain ${cls}">${gain}</span><span class="from keep">${from}</span></div>
    <span class="what keep">${mixed ? `2 folders · ${words}` : words}</span>
    <button class="btn primary" data-go="tm-review">Review</button></div>`;
}

function timeMachine() {
  const bare = ["tm-reading", "tm-empty", "tm-error"].includes(state);
  const reading =
    state === "tm-reading"
      ? "Reading the snapshots"
      : running
        ? `measuring ${running === D1 ? 1 : 2} of 2 · 0:${String(Math.floor(tick / 2)).padStart(2, "0")}`
        : "";
  const said = {
    "tm-reading": ["", "Reading the snapshots..."],
    "tm-empty": [
      "no Time Machine snapshot",
      "No local snapshots. macOS makes them hourly while Time Machine is on.",
    ],
    "tm-error": [
      "",
      "tmutil could not list the snapshots: operation not permitted",
    ],
  }[state];
  const dates = left();
  const all = dates.length > 0 && dates.every((d) => marks.has(d));
  return `<div class="app">${side()}<section class="main">
    ${topbar("Time Machine", `<button class="btn" data-measure="all" ${bare ? "disabled" : ""}>Measure all</button><button class="btn" data-go="tm-reading">Rescan</button>`)}
    <div class="pinned">
      <div class="headline">${bare ? said[0] : headline()}</div>
      <div class="alsoline">${bare ? "" : "38 GB of your files are also in snapshots: deleting those files frees nothing until the snapshots are gone"}</div>
      <div class="stats steady"><span><b>120 GB</b>free now</span><span><b>118 GB</b>at start</span>
        ${reading ? `<div class="reading" role="status"><i class="spinner"></i><span>${reading}</span></div>` : ""}</div>
    </div>
    <div class="list snaps" role="table" aria-label="Snapshots">
      <div class="headbar"><div class="row head" role="row"><span></span><span>Snapshot</span><span>Frees (about)</span><span>Kind</span></div></div>
      <div class="scroll">
        ${
          bare
            ? `<p class="whole ${state === "tm-error" ? "bad" : ""}">${said[1]}</p>`
            : `<div class="row band" role="row"><input class="chk" type="checkbox" aria-label="Mark every Time Machine snapshot" data-all ${all ? "checked" : ""}>
          <div class="said"><b>TIME MACHINE</b><span>${dates.length} snapshot${dates.length === 1 ? "" : "s"}</span>${marks.size ? `<span class="gain">${marks.size} marked</span>` : ""}</div></div>
        <div class="card">${dates.map(snapshotRow).join("")}
          <div class="row system" role="row"><span></span><div class="name"><div class="line"><i class="dot"></i><span class="t">${SYSTEM}</span></div></div><span class="num"><span class="cell">-</span></span><span class="num">system, kept</span></div></div>`
        }
      </div></div>
    ${tray()}</section></div>
    ${state === "tm-review" ? review() : ""}${state === "tm-finish" ? finish() : ""}`;
}

const command = (d) =>
  `/usr/bin/tmutil deletelocalsnapshots ${d.replace(" ", "-").replaceAll(":", "")}`;

function review() {
  const { n, s } = marked();
  const cmds = [D1, D2, D3]
    .filter((d) => marks.has(d))
    .map((d) => {
      const figure = measured[d]
        ? `holds about ${gb(measured[d][1])} of its own`
        : "size not measured";
      return `<div class="cmdbox"><code>${command(d)}</code><p>Time Machine: ${figure}, via /usr/bin/tmutil</p></div>`;
    });
  return `<div class="scrim open"><div class="sheet" role="dialog" aria-label="Review"><header><h2>Review before anything moves</h2><p class="sub">Everything marked is listed here. Nothing happens until you confirm.</p></header>
    <div class="body"><div class="recap"><div><b>${n}</b><small>snapshots to delete</small></div>${s ? `<div class="gain"><b>${range(s)}</b><small>measured, added up</small></div>` : ""}</div>
    <div class="h">Commands to run, in this order</div>${cmds.join("")}
    <p class="sub">Commands cannot be undone.</p></div>
    <footer><span class="hint"></span><button class="btn danger" data-toast="Asks once more, then runs the same commands">Delete for good…</button><button class="btn" data-go="tm-marked">Cancel</button><button class="btn primary" data-go="tm-finish">Run commands</button></footer></div></div>`;
}

function finish() {
  const settling = tick < 12;
  const free = (120 + Math.min(tick, 12) * 0.22).toFixed(1);
  const ran = deleted
    .toSorted()
    .map(
      (d) =>
        `<div class="cmdbox"><code>${command(d)}</code><p>Done.</p></div>`,
    );
  return `<div class="scrim open"><div class="sheet" role="dialog" aria-label="Finished"><header><h2>Commands finished</h2><p class="sub">${ran.length} of ${ran.length} succeeded</p></header>
    <div class="body"><div class="recap"><div><b>120.0 GB</b><small>free before</small></div><div class="gain"><b>${free} GB</b><small>free now</small></div></div>
    <div class="settling">${settling ? '<i class="spinner"></i>space is being released, updating' : ""}</div>${ran.join("")}</div>
    <footer><span class="hint"></span><button class="btn primary" data-go="tm-idle">Done</button></footer></div></div>`;
}

function render() {
  const scroll = document.querySelector(".scroll")?.scrollTop ?? 0;
  const open = document.activeElement?.id === "states";
  if (open) return;
  document.getElementById("root").innerHTML =
    (state.startsWith("tm") ? timeMachine() : home()) + picker();
  const now = document.querySelector(".scroll");
  if (now) now.scrollTop = scroll;
}

function toast(text) {
  document.querySelector("body > .toast")?.remove();
  document.body.insertAdjacentHTML(
    "beforeend",
    `<div class="toast on">${text}</div>`,
  );
  setTimeout(() => document.querySelector("body > .toast")?.remove(), 2500);
}

const NAV = { Home: "home", "Time Machine": "tm-idle" };

document.addEventListener("click", (e) => {
  const at = (key) => e.target.closest(`[data-${key}]`);
  let el;
  if ((el = e.target.closest("button[data-theme]")))
    document.documentElement.dataset.theme =
      el.dataset.theme === "day" ? "light" : "dark";
  else if ((el = at("measure"))) {
    const want = el.dataset.measure === "all" ? [D1, D2, D3] : [el.dataset.measure];
    for (const d of want)
      if (!measured[d] && d !== running && !queue.includes(d)) queue.push(d);
    if (running) toast("Queued: it runs after this one");
    render();
  } else if ((el = at("all"))) {
    marks = new Set(el.checked ? [D1, D2, D3] : []);
    render();
  } else if ((el = at("mark"))) {
    const d = el.dataset.mark;
    marks.has(d) ? marks.delete(d) : marks.add(d);
    render();
  } else if ((el = at("go"))) enter(el.dataset.go, true);
  else if ((el = at("nav"))) {
    const next = NAV[el.dataset.nav];
    if (next) enter(next);
    else toast(`Goes to the ${el.dataset.nav} page`);
  } else if ((el = at("toast"))) toast(el.dataset.toast);
});
document.addEventListener("change", (e) => {
  if (e.target.id === "states") {
    e.target.blur();
    enter(e.target.value);
  }
});

// Moving states: the scan, a measurement and settling space.
setInterval(() => {
  const moving =
    state === "home-scanning" || state === "tm-finish" || running || queue.length;
  if (!moving) return;
  tick += 1;
  if (!running && queue.length) {
    running = queue.shift();
    tick = 0;
  }
  if (running && tick > 24) {
    measured[running] = running === D1 ? [730, 1200] : [2400, 2700];
    running = queue.shift() ?? null;
    tick = 0;
  }
  if (state === "home-scanning" && tick > 30) tick = 0;
  render();
}, 500);

enter(state);
