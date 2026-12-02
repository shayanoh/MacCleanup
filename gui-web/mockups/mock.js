// Clickable mockups. Data is made up; nothing here touches the disk.
"use strict";

const GB = 1e9;
const DISK = 494;
const state = {
  view: "explorer",
  folder: "home",
  selected: null,
  marks: new Set(),
  sortBy: "disk",
  filter: "",
  graph: "treemap",
  held: 8.2,
  closed: new Set(),
  freeBase: 77.8,
};

const ICONS = {
  home: "M3 8.5 8 4l5 4.5V13H3z",
  explorer:
    "M2 5.5A1.5 1.5 0 0 1 3.5 4H6l1.5 1.5h5A1.5 1.5 0 0 1 14 7v4.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5z",
  leftovers: "M3 4h10M6 4V3h4v1M4.5 4l.6 8.5h5.8L11.5 4",
  uninstall: "M3 3h4v4H3zM9 3h4v4H9zM3 9h4v4H3zM9.5 9.5l3 3M12.5 9.5l-3 3",
  caches: "M8 3 2.5 6 8 9l5.5-3zM2.5 9 8 12l5.5-3",
  runtimes: "M5 5h6v6H5zM7 3v2M9 3v2M7 11v2M9 11v2M3 7h2M3 9h2M11 7h2M11 9h2",
  docker:
    "M2.5 6.5h11v5a1.5 1.5 0 0 1-1.5 1.5H4a1.5 1.5 0 0 1-1.5-1.5zM4 6.5V4.5h2.5v2M6.5 4.5H9v2",
  time: "M8 3.5a4.5 4.5 0 1 1-4.2 3M3 3.5v3h3M8 6v2.5l1.5 1",
  held: "M2.5 4h11v2.5h-11zM3.5 6.5V12h9V6.5M6.5 9h3",
};

const NAV = [
  [
    "Browse",
    [
      ["home", "Home"],
      ["explorer", "Explorer"],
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
  ["Kept for now", [["held", "ToBeDeleted"]]],
];
const MOCKED = new Set(["explorer", "caches"]);
const COUNTS = {
  caches: "54 GB",
  docker: "21 GB",
  time: "12 GB",
  held: "8.2 GB",
};

// ---- data ------------------------------------------------------------

// What a big tile shows inside itself: its sub-folders, by share.
const KIDS = {
  "h:library": [
    ["Caches", 0.38, "safe"],
    ["Application Support", 0.31, "caution"],
    ["Containers", 0.2, "caution"],
    ["Group Containers", 0.11, "caution"],
  ],
  "h:developer": [
    ["tidepool-ios", 0.29, "caution"],
    ["aurora-web", 0.25, "caution"],
    ["ledger-api", 0.2, "caution"],
    ["atlas-maps", 0.13, "caution"],
    ["notes-cli", 0.08, "caution"],
    ["scratch", 0.05, "caution"],
  ],
  "h:movies": [
    ["Projects", 0.6, "caution"],
    ["Exports", 0.4, "caution"],
  ],
};

const FOLDERS = {
  home: {
    title: "demo",
    path: "/Users/demo",
    rows: [
      row(
        "h:library",
        "Library",
        61.4,
        58.9,
        "caution",
        "2 days ago",
        "Application data and caches",
        "Mixed: app settings you want, and caches you do not. Open it to see which is which.",
        false,
        true,
      ),
      row(
        "h:developer",
        "Developer",
        48.7,
        47.2,
        "caution",
        "Today",
        "Your projects",
        "Source code and everything built from it. Open it to find the build output that can go.",
        false,
        true,
      ),
      row(
        "h:movies",
        "Movies",
        22.1,
        22.1,
        "caution",
        "3 weeks ago",
        "Videos",
        "Personal files. Only you can say what to keep.",
        false,
        false,
      ),
      row(
        "h:downloads",
        "Downloads",
        14.8,
        14.8,
        "caution",
        "Yesterday",
        "Downloaded files",
        "Often full of installers you no longer need, but it is your call.",
        false,
        false,
      ),
      row(
        "h:cargo",
        ".cargo",
        9.6,
        9.6,
        "safe",
        "5 days ago",
        "Rust package downloads",
        "Downloaded crates and git checkouts. Cargo fetches them again when a build needs them.",
        true,
        false,
      ),
      row(
        "h:documents",
        "Documents",
        8.2,
        8.2,
        "caution",
        "Last month",
        "Your documents",
        "Personal files. Only you can say what to keep.",
        false,
        false,
      ),
      row(
        "h:docker",
        ".docker",
        7.3,
        0,
        "guard",
        "Today",
        "Docker Desktop data",
        "Protected: removing it would break Docker. Use the Docker page to clean images and volumes.",
        false,
        false,
      ),
      row(
        "h:pictures",
        "Pictures",
        6.9,
        6.9,
        "caution",
        "2 months ago",
        "Photos and libraries",
        "Personal files. Only you can say what to keep.",
        false,
        false,
      ),
      row(
        "h:gradle",
        ".gradle",
        4.1,
        4.1,
        "safe",
        "Last week",
        "Gradle caches",
        "Downloaded dependencies and build caches, rebuilt on demand.",
        true,
        false,
      ),
      row(
        "h:npm",
        ".npm",
        3.1,
        3.1,
        "safe",
        "Today",
        "npm cache",
        "Cleaned best through npm itself: see Caches & Projects.",
        true,
        false,
      ),
      row(
        "h:music",
        "Music",
        2.4,
        2.4,
        "caution",
        "Last year",
        "Music library",
        "Personal files. Only you can say what to keep.",
        false,
        false,
      ),
    ],
  },
  developer: {
    title: "Developer",
    path: "/Users/demo/Developer",
    rows: [
      row(
        "d:tidepool",
        "tidepool-ios",
        14.3,
        14.3,
        "caution",
        "Today",
        "An Xcode project",
        "Contains 9.1 GB of build output (DerivedData) that Xcode rebuilds.",
        false,
        false,
      ),
      row(
        "d:aurora",
        "aurora-web",
        12.6,
        12.6,
        "caution",
        "Today",
        "A web project",
        "Contains node_modules (4.8 GB) that pnpm install restores.",
        false,
        false,
      ),
      row(
        "d:ledger",
        "ledger-api",
        9.8,
        9.8,
        "caution",
        "Yesterday",
        "A Node service",
        "Contains node_modules (3.9 GB) that pnpm install restores.",
        false,
        false,
      ),
      row(
        "d:atlas",
        "atlas-maps",
        6.1,
        6.1,
        "caution",
        "Last week",
        "A Flutter app",
        "Contains build output (1.8 GB) that flutter build restores.",
        false,
        false,
      ),
      row(
        "d:notes",
        "notes-cli",
        3.4,
        3.4,
        "caution",
        "Today",
        "A Rust project",
        "Contains a target folder (3.1 GB) split into disposable and kept parts.",
        false,
        false,
      ),
      row(
        "d:scratch",
        "scratch",
        2.5,
        2.5,
        "caution",
        "2 months ago",
        "Loose experiments",
        "Your own files. Only you can say what to keep.",
        false,
        false,
      ),
    ],
  },
};

function row(id, name, size, frees, safety, mod, kind, what, regen, opens) {
  return {
    id,
    name,
    size,
    disk: size * 1.06,
    frees,
    safety,
    mod,
    kind,
    what,
    regen,
    opens,
    kids: KIDS[id],
  };
}

const CACHES = [
  {
    id: "g:xcode",
    title: "Xcode",
    sub: "Build output and device files, rebuilt when you build or plug in a device",
    items: [
      {
        id: "c:derived",
        name: "DerivedData in tidepool-ios",
        why: "Xcode rebuilds it on the next build",
        size: 9.1,
        frees: 9.1,
        safety: "safe",
      },
      {
        id: "c:devsupport",
        name: "iOS DeviceSupport",
        why: "Symbols copied from devices, copied again when you reconnect one",
        size: 6.4,
        frees: 6.4,
        safety: "safe",
      },
      {
        id: "c:simctl",
        name: "Unavailable simulators",
        why: "Runs xcrun simctl; only simulators your Xcode can no longer start",
        size: 2.2,
        frees: 2.2,
        safety: "safe",
        cmd: "xcrun simctl delete unavailable",
        est: true,
      },
    ],
  },
  {
    id: "g:node",
    title: "Node and pnpm",
    sub: "Dependencies, reinstalled by pnpm install",
    items: [
      {
        id: "c:nm-aurora",
        name: "node_modules in aurora-web",
        why: "pnpm install brings it back",
        size: 4.8,
        frees: 4.8,
        safety: "safe",
      },
      {
        id: "c:nm-ledger",
        name: "node_modules in ledger-api",
        why: "pnpm install brings it back",
        size: 3.9,
        frees: 3.9,
        safety: "safe",
      },
      {
        id: "c:pnpm",
        name: "pnpm store",
        why: "Prunes packages no project uses, through pnpm itself",
        size: 7.7,
        frees: 1.9,
        safety: "safe",
        cmd: "pnpm store prune",
        est: true,
      },
      {
        id: "c:npm",
        name: "npm cache",
        why: "Moved aside as a folder; npm downloads what it needs again",
        size: 3.0,
        frees: 3.0,
        safety: "safe",
      },
    ],
  },
  {
    id: "g:rust",
    title: "Rust",
    sub: "notes-cli/target, split into what can go and what you may run",
    items: [
      {
        id: "c:rs-inter",
        name: "Intermediate build files",
        why: "cargo build recreates them",
        size: 2.7,
        frees: 2.7,
        safety: "safe",
      },
      {
        id: "c:rs-prod",
        name: "Built programs (release, debug)",
        why: "Binaries you may still run, so bulk selection skips them",
        size: 0.4,
        frees: 0.4,
        safety: "caution",
        kept: true,
      },
    ],
  },
];

const ALL_CACHE_ITEMS = Object.fromEntries(
  CACHES.flatMap((g) => g.items).map((i) => [i.id, i]),
);
const ALL_ROWS = Object.fromEntries(
  Object.values(FOLDERS)
    .flatMap((f) => f.rows)
    .map((r) => [r.id, r]),
);

// ---- helpers ---------------------------------------------------------

const $ = (id) => document.getElementById(id);
function h(tag, attrs, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (k === "class") el.className = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (v === true) el.setAttribute(k, "");
    else if (v !== false && v != null) el.setAttribute(k, v);
  }
  for (const kid of kids.flat()) {
    if (kid == null || kid === false) continue;
    el.append(kid.nodeType ? kid : document.createTextNode(kid));
  }
  return el;
}
const fmt = (gb) =>
  (gb >= 100
    ? gb.toFixed(0)
    : gb >= 10
      ? gb.toFixed(1)
      : gb.toFixed(2).replace(/0$/, "")) + " GB";
const fmtShort = (gb) => (gb >= 10 ? gb.toFixed(1) : gb.toFixed(1)) + " GB";
const safetyLabel = {
  safe: "Safe to remove",
  caution: "Needs your call",
  guard: "Protected",
};

function framesOf(id) {
  if (ALL_ROWS[id]) return ALL_ROWS[id].frees;
  if (ALL_CACHE_ITEMS[id]) return ALL_CACHE_ITEMS[id].frees;
  return 0;
}
function nameOf(id) {
  return (ALL_ROWS[id] || ALL_CACHE_ITEMS[id]).name;
}
function sizeOf(id) {
  const x = ALL_ROWS[id] || ALL_CACHE_ITEMS[id];
  return x.size;
}
function marked() {
  return [...state.marks];
}
function totalFrees() {
  return marked().reduce((s, id) => s + framesOf(id), 0);
}

function toast(msg) {
  const t = $("toast");
  t.textContent = msg;
  t.classList.add("on");
  clearTimeout(toast.t);
  toast.t = setTimeout(() => t.classList.remove("on"), 2200);
}

// ---- sidebar and gauge -----------------------------------------------

function renderNav() {
  const nav = $("nav");
  nav.replaceChildren();
  for (const [group, items] of NAV) {
    nav.append(h("div", { class: "group" }, group));
    for (const [key, label] of items) {
      const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      svg.setAttribute("viewBox", "0 0 16 16");
      const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
      p.setAttribute("d", ICONS[key]);
      svg.append(p);
      nav.append(
        h(
          "button",
          {
            class: MOCKED.has(key) ? "" : "soon",
            "aria-current": key === state.view ? "page" : null,
            onclick: () => {
              if (!MOCKED.has(key))
                return toast(label + " is not part of these mockups");
              go(key);
            },
          },
          svg,
          label,
          COUNTS[key] ? h("span", { class: "count" }, COUNTS[key]) : null,
        ),
      );
    }
  }
}

function renderGauge() {
  const gain = totalFrees();
  const free = state.freeBase;
  $("free").textContent = free.toFixed(1);
  $("free-sub").textContent =
    `of ${DISK} GB, ${state.held.toFixed(1)} GB waiting in ToBeDeleted`;
  const pct = (gb) => (gb / DISK) * 100 + "%";
  $("bar-used").style.width = pct(DISK - free - state.held);
  $("bar-held").style.width = pct(state.held);
  $("bar-would").style.width = pct(Math.min(gain, DISK));
  $("legend-l").textContent = marked().length ? "If cleaned" : "Nothing marked";
  $("legend-r").textContent = marked().length ? `+${fmtShort(gain)}` : "";
}

function renderTray() {
  const n = marked().length;
  const cmds = marked().filter((id) => ALL_CACHE_ITEMS[id]?.cmd).length;
  const gain = totalFrees();
  $("tray").classList.toggle("on", n > 0);
  $("tray-gain").textContent = "+" + fmtShort(gain);
  $("tray-from").textContent =
    `${state.freeBase.toFixed(1)} GB free becomes ${(state.freeBase + gain).toFixed(1)} GB`;
  const folders = n - cmds;
  $("tray-what").textContent =
    `${folders} ${folders === 1 ? "folder" : "folders"}` +
    (cmds ? ` and ${cmds} ${cmds === 1 ? "command" : "commands"}` : "");
}

function refresh() {
  renderNav();
  renderGauge();
  renderTray();
  renderView();
}

// ---- views -----------------------------------------------------------

function go(view) {
  state.view = view;
  state.selected = null;
  refresh();
}

function renderView() {
  $("app").classList.toggle(
    "inspecting",
    state.view === "explorer" && !!state.selected,
  );
  if (state.view === "explorer") renderExplorer();
  else renderCaches();
  renderInspector();
}

function toggleMark(id) {
  const x = ALL_ROWS[id];
  if (x && x.safety === "guard")
    return toast(x.name + " is protected and cannot be marked");
  // A mark belongs to the thing, wherever it is listed.
  if (state.marks.has(id)) state.marks.delete(id);
  else state.marks.add(id);
  refresh();
}

function sortRows(rows) {
  const by = state.sortBy;
  const key = {
    name: (r) => r.name.toLowerCase(),
    disk: (r) => -r.disk,
    frees: (r) => -r.frees,
    size: (r) => -r.size,
  }[by];
  return [...rows].sort((a, b) =>
    key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0,
  );
}

function renderExplorer() {
  const f = FOLDERS[state.folder];
  const crumbs = $("crumbs");
  crumbs.replaceChildren(
    h("button", { onclick: () => openFolder("home") }, "demo"),
    ...(state.folder === "home"
      ? []
      : [h("span", {}, "/"), h("button", {}, f.title)]),
  );
  const tools = $("tools");
  tools.replaceChildren(
    h(
      "label",
      { class: "search" },
      "⌕",
      h("input", {
        type: "search",
        placeholder: "Filter",
        "aria-label": "Filter",
        value: state.filter,
        oninput: (e) => {
          state.filter = e.target.value;
          renderExplorerBody();
        },
      }),
    ),
    h(
      "div",
      { class: "seg", role: "group", "aria-label": "Graph" },
      h(
        "button",
        {
          "aria-pressed": state.graph === "treemap",
          onclick: () => ((state.graph = "treemap"), refresh()),
        },
        "Treemap",
      ),
      h(
        "button",
        {
          "aria-pressed": state.graph === "bars",
          onclick: () => ((state.graph = "bars"), refresh()),
        },
        "Bars",
      ),
    ),
    h(
      "button",
      { class: "btn", onclick: () => toast("Rescan started") },
      "Rescan",
    ),
  );
  renderExplorerBody();
}

function visibleRows() {
  const f = FOLDERS[state.folder];
  const q = state.filter.trim().toLowerCase();
  return sortRows(f.rows.filter((r) => !q || r.name.toLowerCase().includes(q)));
}

function openFolder(key) {
  if (!FOLDERS[key]) return toast("That folder is not part of these mockups");
  state.folder = key;
  state.selected = null;
  state.filter = "";
  refresh();
  $("scroll").scrollTop = 0;
}

function renderExplorerBody() {
  const f = FOLDERS[state.folder];
  const rows = visibleRows();
  const total = f.rows.reduce((s, r) => s + r.disk, 0);
  const sc = $("scroll");
  const keep = sc.scrollTop;
  sc.replaceChildren();

  sc.append(
    h(
      "div",
      { class: "stats" },
      h("span", {}, h("b", {}, fmtShort(total)), "on disk in this folder"),
      h(
        "span",
        {},
        h("b", {}, fmtShort(f.rows.reduce((s, r) => s + r.frees, 0))),
        "would be freed if all of it went",
      ),
    ),
  );

  const map = h("div", {
    class: "map",
    id: "map",
    "aria-label": "Folder sizes",
  });
  sc.append(map);
  sc.append(
    h(
      "div",
      { class: "legend-row" },
      ...[
        ["safe", "Safe to remove"],
        ["caution", "Needs your call"],
        ["guard", "Protected"],
      ].map(([k, l]) =>
        h("span", {}, h("i", { style: `background: var(--${k})` }), l),
      ),
      h(
        "span",
        {},
        h("i", {
          style:
            "background: repeating-linear-gradient(135deg, var(--marked) 0 3px, transparent 3px 6px)",
        }),
        "Marked",
      ),
    ),
  );

  const max = Math.max(...f.rows.map((r) => r.disk));
  const head = h(
    "div",
    { class: "row head" },
    h("span"),
    ...[
      ["name", "Name"],
      ["size", "Size"],
      ["disk", "On disk"],
      ["frees", "Frees"],
    ].map(([k, l]) =>
      h(
        "button",
        {
          class: k === "name" ? "left" : "",
          "aria-sort": state.sortBy === k ? "descending" : null,
          onclick: () => ((state.sortBy = k), renderExplorerBody()),
        },
        l,
      ),
    ),
    h("span", { style: "text-align:right" }, "Modified"),
  );
  const table = h("div", { class: "table", role: "table" }, head);
  for (const r of rows) {
    const marked = state.marks.has(r.id);
    table.append(
      h(
        "div",
        {
          class: "row" + (state.selected === r.id ? " sel" : ""),
          "data-id": r.id,
          onmouseenter: () => hover(r.id),
          onmouseleave: () => hover(null),
          onclick: () => select(r.id),
          ondblclick: () =>
            r.opens ? openFolder(r.id.replace("h:", "")) : null,
        },
        h("input", {
          class: "chk",
          type: "checkbox",
          "aria-label": "Mark " + r.name,
          checked: marked,
          disabled: r.safety === "guard",
          onclick: (e) => e.stopPropagation(),
          onchange: () => toggleMark(r.id),
        }),
        h(
          "div",
          { class: "name s-" + r.safety },
          h(
            "div",
            { class: "line" },
            h("i", { class: "dot" }),
            h("span", { class: "t" }, r.name),
            r.opens ? h("span", { class: "chev" }, "›") : null,
          ),
          h(
            "div",
            { class: "share" },
            h("i", { style: `width:${(r.disk / max) * 100}%` }),
          ),
        ),
        h("span", { class: "num" }, fmtShort(r.size)),
        h("span", { class: "num strong" }, fmtShort(r.disk)),
        h(
          "span",
          { class: "num" },
          r.safety === "guard" ? "0 B" : fmtShort(r.frees),
        ),
        h("span", { class: "num" }, r.mod),
      ),
    );
  }
  sc.append(table);
  sc.scrollTop = keep;
  if (state.graph === "treemap") drawTreemap(map, rows);
  else drawBars(map, rows);
}

// The list row and the treemap tile of one folder light up together,
// from either side. The list is not scrolled: a row out of view stays so.
function hover(id) {
  document.querySelectorAll(".hov").forEach((el) => el.classList.remove("hov"));
  if (!id) return;
  document
    .querySelectorAll(`[data-id="${CSS.escape(id)}"]`)
    .forEach((el) => el.classList.add("hov"));
}

function select(id) {
  state.selected = state.selected === id ? null : id;
  renderView();
}

// squarified treemap
function squarify(items, x, y, w, h0) {
  const total = items.reduce((s, i) => s + i.v, 0);
  let rest = items.map((i) => ({ ...i, a: (i.v / total) * w * h0 }));
  const out = [];
  const worst = (areas, s) => {
    const sum = areas.reduce((p, c) => p + c, 0);
    return Math.max(
      (s * s * Math.max(...areas)) / (sum * sum),
      (sum * sum) / (s * s * Math.min(...areas)),
    );
  };
  while (rest.length) {
    const s = Math.min(w, h0);
    let row = [rest[0]];
    let cur = worst([rest[0].a], s);
    let i = 1;
    while (i < rest.length) {
      const next = worst(
        [...row, rest[i]].map((r) => r.a),
        s,
      );
      if (next > cur) break;
      row.push(rest[i]);
      cur = next;
      i++;
    }
    const sum = row.reduce((p, c) => p + c.a, 0);
    if (w >= h0) {
      const cw = sum / h0;
      let cy = y;
      for (const r of row) {
        const rh = r.a / cw;
        out.push({ ...r, x, y: cy, w: cw, h: rh });
        cy += rh;
      }
      x += cw;
      w -= cw;
    } else {
      const rh = sum / w;
      let cx = x;
      for (const r of row) {
        const rw = r.a / rh;
        out.push({ ...r, x: cx, y, w: rw, h: rh });
        cx += rw;
      }
      y += rh;
      h0 -= rh;
    }
    rest = rest.slice(row.length);
  }
  return out;
}

function drawTreemap(map, rows) {
  const W = map.clientWidth;
  const H = map.clientHeight;
  const pad = 6;
  const tiles = squarify(
    [...rows].sort((a, b) => b.disk - a.disk).map((r) => ({ r, v: r.disk })),
    pad,
    pad,
    W - pad * 2,
    H - pad * 2,
  );
  tiles.forEach((t, i) => {
    const g = 2;
    const cls = ["tile", t.r.safety];
    if (state.marks.has(t.r.id)) cls.push("marked");
    if (state.selected === t.r.id) cls.push("sel");
    if (t.w < 130 || t.h < 62) cls.push("small");
    if (t.w < 74 || t.h < 40) cls.push("tiny");
    const el = h(
      "div",
      {
        class: cls.join(" "),
        style: `left:${t.x + g}px;top:${t.y + g}px;width:${t.w - g * 2}px;height:${t.h - g * 2}px;--i:${i}`,
        onclick: () => select(t.r.id),
        ondblclick: () =>
          t.r.opens ? openFolder(t.r.id.replace("h:", "")) : null,
        "data-id": t.r.id,
        onmouseenter: () => hover(t.r.id),
        onmousemove: (e) => tip(e, t.r),
        onmouseleave: () => {
          $("tip").classList.remove("on");
          hover(null);
        },
      },
      h("div", { class: "n" }, t.r.name),
      h("div", { class: "s" }, fmtShort(t.r.disk)),
      h("span", { class: "check" }, "✓"),
    );
    map.append(el);
    // A big tile also shows what it is made of, one level down.
    const iw = t.w - g * 2;
    const ih = t.h - g * 2;
    if (t.r.kids && iw > 200 && ih > 130) {
      const top = 46;
      const inner = squarify(
        t.r.kids.map(([n, f, sf]) => ({ n, sf, v: f })),
        8,
        top,
        iw - 16,
        ih - top - 8,
      );
      for (const k of inner) {
        const kg = 2;
        el.append(
          h(
            "div",
            {
              class: "kid " + k.sf + (k.w < 90 || k.h < 34 ? " tiny" : ""),
              style: `left:${k.x + kg}px;top:${k.y + kg}px;width:${k.w - kg * 2}px;height:${k.h - kg * 2}px`,
            },
            h("span", {}, k.n),
          ),
        );
      }
    }
  });
  requestAnimationFrame(() =>
    requestAnimationFrame(() => map.classList.add("in")),
  );
}

function drawBars(map, rows) {
  map.style.padding = "14px 16px";
  const max = Math.max(...rows.map((r) => r.disk));
  for (const r of rows.slice(0, 8)) {
    map.append(
      h(
        "div",
        {
          style:
            "display:grid;grid-template-columns:120px 1fr 70px;gap:12px;align-items:center;height:30px",
          onclick: () => select(r.id),
        },
        h(
          "span",
          {
            style:
              "font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap",
          },
          r.name,
        ),
        h(
          "div",
          {
            style: "height:14px;border-radius:5px;background:var(--line-soft)",
          },
          h("div", {
            class: "s-" + r.safety,
            style: `height:100%;width:${(r.disk / max) * 100}%;border-radius:5px;background:var(--c)`,
          }),
        ),
        h(
          "span",
          { style: "text-align:right;color:var(--muted)" },
          fmtShort(r.disk),
        ),
      ),
    );
  }
}

function tip(e, r) {
  const t = $("tip");
  t.replaceChildren(
    h("b", {}, r.name),
    h("span", {}, `${fmtShort(r.size)} of files, ${fmtShort(r.disk)} on disk`),
    h("br"),
    h(
      "span",
      {},
      r.safety === "guard"
        ? "Cannot be removed"
        : `Deleting it frees ${fmtShort(r.frees)}`,
    ),
  );
  t.style.left = Math.min(e.clientX + 14, innerWidth - 280) + "px";
  t.style.top = e.clientY + 16 + "px";
  t.classList.add("on");
}

function renderInspector() {
  const el = $("inspector");
  const r =
    state.view === "explorer" && state.selected
      ? ALL_ROWS[state.selected]
      : null;
  if (!r) {
    el.replaceChildren();
    return;
  }
  const marked = state.marks.has(r.id);
  el.replaceChildren(
    h(
      "div",
      { class: "in s-" + r.safety },
      h("h2", {}, r.name),
      h("div", { class: "path" }, FOLDERS[state.folder].path + "/" + r.name),
      h("span", { class: "chip" }, safetyLabel[r.safety]),
      h(
        "div",
        { class: "facts" },
        h("div", {}, h("b", {}, fmtShort(r.size)), h("small", {}, "Size")),
        h("div", {}, h("b", {}, fmtShort(r.disk)), h("small", {}, "On disk")),
        h(
          "div",
          {},
          h("b", {}, r.safety === "guard" ? "0 B" : fmtShort(r.frees)),
          h("small", {}, "Frees"),
        ),
      ),
      h("p", { class: "note" }, r.what),
      r.regen
        ? h("p", {}, "It comes back by itself when something needs it.")
        : null,
      r.opens
        ? h(
            "button",
            {
              class: "btn wide",
              style: "margin-bottom:8px",
              onclick: () => openFolder(r.id.replace("h:", "")),
            },
            "Open folder",
          )
        : null,
      r.safety === "guard"
        ? h("button", { class: "btn wide", disabled: true }, "Protected")
        : h(
            "button",
            {
              class: "btn wide " + (marked ? "" : "primary"),
              onclick: () => toggleMark(r.id),
            },
            marked ? "Unmark" : "Mark for cleanup",
          ),
    ),
  );
}

function renderCaches() {
  $("crumbs").replaceChildren(h("button", {}, "Caches & Projects"));
  $("tools").replaceChildren(
    h(
      "label",
      { class: "search" },
      "⌕",
      h("input", {
        type: "search",
        placeholder: "Filter",
        "aria-label": "Filter",
      }),
    ),
    h(
      "button",
      { class: "btn", onclick: () => markAllSafe() },
      "Mark all safe",
    ),
  );
  const sc = $("scroll");
  const keep = sc.scrollTop;
  const safeTotal = Object.values(ALL_CACHE_ITEMS)
    .filter((i) => i.safety === "safe" && !i.kept)
    .reduce((s, i) => s + i.frees, 0);
  sc.replaceChildren(
    h(
      "p",
      { class: "lead" },
      "Things your tools can make again. ",
      h("b", {}, fmtShort(safeTotal) + " can go"),
      " without losing any work.",
    ),
  );
  for (const g of CACHES) {
    const sum = g.items.reduce((s, i) => s + i.frees, 0);
    const closed = state.closed.has(g.id);
    sc.append(
      h(
        "div",
        { class: "group-card group" + (closed ? " closed" : "") },
        h(
          "button",
          {
            class: "group-head",
            "aria-expanded": !closed,
            onclick: () => {
              closed ? state.closed.delete(g.id) : state.closed.add(g.id);
              renderCaches();
            },
          },
          h("span", { class: "fold" }, "▾"),
          h(
            "div",
            {},
            h("div", { class: "gt" }, g.title),
            h("div", { class: "gs" }, g.sub),
          ),
          h("span", { class: "gs" }, g.items.length + " items"),
          h("span", { class: "gsum" }, fmtShort(sum)),
        ),
        h(
          "div",
          { class: "items" },
          ...g.items.map((i) =>
            h(
              "div",
              { class: "item" },
              h("input", {
                class: "chk",
                type: "checkbox",
                "aria-label": "Mark " + i.name,
                checked: state.marks.has(i.id),
                onchange: () => toggleMark(i.id),
              }),
              h(
                "div",
                { class: "name s-" + i.safety },
                h(
                  "div",
                  { class: "line" },
                  h("i", { class: "dot" }),
                  h("span", { class: "t" }, i.name),
                  i.kept ? h("span", { class: "kept" }, "kept") : null,
                ),
                h("div", { class: "why" }, i.why),
                i.cmd
                  ? h("div", { class: "cmd" }, h("em", {}, "Runs"), i.cmd)
                  : null,
              ),
              h(
                "span",
                { class: "num" },
                (i.est ? "about " : "") + fmtShort(i.frees),
              ),
              h(
                "span",
                { class: "num strong" },
                i.size !== i.frees
                  ? fmtShort(i.size) + " total"
                  : fmtShort(i.size),
              ),
            ),
          ),
        ),
      ),
    );
  }
  sc.scrollTop = keep;
}

function markAllSafe() {
  for (const i of Object.values(ALL_CACHE_ITEMS))
    if (i.safety === "safe" && !i.kept && !i.cmd) state.marks.add(i.id);
  refresh();
  toast(
    "Marked every safe folder. Commands stay unmarked: mark those yourself.",
  );
}

// ---- review ----------------------------------------------------------

const review = { seenEnd: false, step: "review" };

function openReview() {
  review.step = "review";
  review.seenEnd = false;
  drawSheet();
  $("scrim").classList.add("open");
  requestAnimationFrame(updateGate);
  $("sheet").querySelector("[data-first]")?.focus();
}
function closeReview() {
  $("scrim").classList.remove("open");
}

function drawSheet() {
  const sheet = $("sheet");
  const ids = marked();
  const folders = ids.filter((id) => !ALL_CACHE_ITEMS[id]?.cmd);
  const cmds = ids
    .filter((id) => ALL_CACHE_ITEMS[id]?.cmd)
    .map((id) => ALL_CACHE_ITEMS[id]);
  const gain = totalFrees();

  if (review.step === "working") {
    sheet.replaceChildren(
      h(
        "header",
        {},
        h("h2", {}, "Moving to ToBeDeleted"),
        h(
          "p",
          { class: "sub" },
          "Nothing is erased yet. You can put it all back.",
        ),
      ),
      h(
        "div",
        { class: "body" },
        h(
          "div",
          { class: "bar", style: "height:10px;margin-top:22px" },
          h("div", {
            id: "wbar",
            class: "would",
            style: "width:0;transition:width 1.4s ease",
          }),
        ),
      ),
      h(
        "footer",
        {},
        h("span", { class: "hint" }, "Working"),
        h("button", { class: "btn", disabled: true }, "Cancel"),
      ),
    );
    requestAnimationFrame(() =>
      requestAnimationFrame(() => ($("wbar").style.width = "100%")),
    );
    return;
  }
  if (review.step === "done") {
    sheet.replaceChildren(
      h(
        "header",
        {},
        h("h2", {}, "Moved " + fmtShort(review.gain)),
        h(
          "p",
          { class: "sub" },
          "It is in ToBeDeleted. Free space updates in a moment, once macOS settles.",
        ),
      ),
      h(
        "div",
        { class: "body" },
        h(
          "div",
          { class: "recap" },
          h(
            "div",
            { class: "gain" },
            h("b", {}, "+" + fmtShort(review.gain)),
            h("small", {}, "waiting to be freed"),
          ),
          h(
            "div",
            {},
            h("b", {}, state.held.toFixed(1) + " GB"),
            h("small", {}, "now in ToBeDeleted"),
          ),
        ),
      ),
      h(
        "footer",
        {},
        h("span", { class: "hint" }),
        h(
          "button",
          { class: "btn primary", "data-first": true, onclick: closeReview },
          "Done",
        ),
      ),
    );
    sheet.querySelector("[data-first]").focus();
    return;
  }
  if (review.step === "forever") {
    sheet.replaceChildren(
      h(
        "header",
        {},
        h("h2", {}, "Delete for good?"),
        h(
          "p",
          { class: "sub" },
          `This erases ${folders.length + cmds.length} items and frees ${fmtShort(gain)} right away. It cannot be undone.`,
        ),
      ),
      h(
        "div",
        { class: "body" },
        h(
          "p",
          { class: "warnline" },
          "Moving to ToBeDeleted first is almost always the better choice.",
        ),
      ),
      h(
        "footer",
        {},
        h("span", { class: "hint" }),
        h(
          "button",
          {
            class: "btn",
            "data-first": true,
            onclick: () => (
              (review.step = "review"),
              drawSheet(),
              updateGate()
            ),
          },
          "Go back",
        ),
        h(
          "button",
          { class: "btn danger", onclick: () => finish() },
          "Delete for good",
        ),
      ),
    );
    sheet.querySelector("[data-first]").focus();
    return;
  }

  const body = h(
    "div",
    { class: "body", id: "sheet-body" },
    h(
      "div",
      { class: "recap" },
      h(
        "div",
        { class: "gain" },
        h("b", {}, "+" + fmtShort(gain)),
        h("small", {}, "free after cleaning"),
      ),
      h(
        "div",
        {},
        h("b", {}, folders.length),
        h("small", {}, folders.length === 1 ? "folder" : "folders"),
      ),
      cmds.length
        ? h(
            "div",
            {},
            h("b", {}, cmds.length),
            h("small", {}, cmds.length === 1 ? "command" : "commands"),
          )
        : null,
    ),
    folders.length ? h("div", { class: "h" }, "Folders to move") : null,
    ...folders.map((id) =>
      h(
        "div",
        { class: "li" },
        h("span", {}, nameOf(id)),
        h("span", {}, fmtShort(sizeOf(id))),
      ),
    ),
    cmds.length
      ? h("div", { class: "h" }, "Commands to run, in this order")
      : null,
    ...cmds.map((c) =>
      h(
        "div",
        { class: "cmdbox" },
        h("code", {}, c.cmd),
        h(
          "p",
          {},
          c.est
            ? "Frees about " + fmtShort(c.frees) + ", an estimate."
            : "Frees " + fmtShort(c.frees) + ".",
        ),
        c.cmd.includes("--force")
          ? h(
              "p",
              { class: "warnline" },
              "Uses --force: it stops other programs using this cache from reading it for a moment.",
            )
          : null,
      ),
    ),
    cmds.length
      ? h(
          "p",
          { class: "sub", style: "margin-top:10px" },
          "Commands cannot be undone.",
        )
      : null,
  );
  body.addEventListener("scroll", updateGate);
  sheet.replaceChildren(
    h(
      "header",
      {},
      h("h2", {}, "Review before anything moves"),
      h(
        "p",
        { class: "sub" },
        "Everything marked is listed here. Nothing happens until you confirm.",
      ),
    ),
    body,
    h(
      "footer",
      {},
      h("span", { class: "hint", id: "gate-hint" }),
      h(
        "button",
        {
          class: "btn danger",
          id: "forever",
          onclick: () => ((review.step = "forever"), drawSheet()),
        },
        "Delete for good…",
      ),
      h(
        "button",
        { class: "btn", "data-first": true, onclick: closeReview },
        "Cancel",
      ),
      h(
        "button",
        { class: "btn primary", id: "go", onclick: () => finish(true) },
        "Move to ToBeDeleted",
      ),
    ),
  );
  review.cmds = cmds.length;
}

function updateGate() {
  const body = $("sheet-body");
  if (!body) return;
  const atEnd = body.scrollTop + body.clientHeight >= body.scrollHeight - 4;
  if (atEnd) review.seenEnd = true;
  const need = review.cmds > 0 && !review.seenEnd;
  $("go").disabled = need;
  $("forever").disabled = need;
  $("gate-hint").textContent = need
    ? "Scroll to the last command to continue"
    : "";
}

function finish(soft) {
  review.gain = totalFrees();
  review.step = "working";
  drawSheet();
  setTimeout(() => {
    if (soft) state.held += review.gain;
    else state.freeBase += review.gain;
    state.marks.clear();
    review.step = "done";
    drawSheet();
    refresh();
  }, 1700);
}

// ---- wiring ----------------------------------------------------------

$("tray-review").onclick = openReview;
$("tray-clear").onclick = () => (state.marks.clear(), refresh());
$("scrim").addEventListener("mousedown", (e) => {
  if (e.target === $("scrim") && review.step !== "working") closeReview();
});
addEventListener("keydown", (e) => {
  if (
    e.key === "Escape" &&
    $("scrim").classList.contains("open") &&
    review.step !== "working"
  )
    closeReview();
});
function setTheme(t) {
  document.documentElement.dataset.theme = t === "day" ? "light" : "dark";
  $("t-night").setAttribute("aria-pressed", t !== "day");
  $("t-day").setAttribute("aria-pressed", t === "day");
  if (state.view === "explorer") renderExplorerBody();
}
$("t-night").onclick = () => setTheme("night");
$("t-day").onclick = () => setTheme("day");
new ResizeObserver(() => {
  if (state.view === "explorer" && state.graph === "treemap") {
    const map = $("map");
    if (map && map.dataset.w !== String(map.clientWidth)) {
      map.dataset.w = map.clientWidth;
      map.replaceChildren();
      map.classList.remove("in");
      drawTreemap(map, visibleRows());
    }
  }
}).observe($("main"));

// ?theme=day  #caches  #marked  #review  (for screenshots)
const q = new URLSearchParams(location.search);
const hash = location.hash.slice(1);
setTheme(
  q.get("theme") === "day" ||
    (!q.get("theme") && matchMedia("(prefers-color-scheme: light)").matches)
    ? "day"
    : "night",
);
if (hash.startsWith("caches")) state.view = "caches";
if (hash.includes("marked") || hash.includes("review")) {
  ["h:cargo", "c:derived", "c:nm-aurora", "c:pnpm"].forEach((id) =>
    state.marks.add(id),
  );
}
if (hash.includes("selected")) state.selected = "h:library";
refresh();
if (hash.includes("review")) openReview();
