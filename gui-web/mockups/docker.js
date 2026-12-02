// Clickable Docker mockup. Data is made up; nothing here touches Docker.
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
  up: "M8 13V3.5M3.5 8 8 3.5 12.5 8",
  open: "M6 3.5 10.5 8 6 12.5",
  file: "M4 2.5h5l3 3v8H4zM9 2.5v3h3",
  info: "M8 2.5a5.5 5.5 0 1 1 0 11 5.5 5.5 0 0 1 0-11zM8 7.3v3.7M8 5v.2",
};
const icon = (name) =>
  `<svg class="icon" viewBox="0 0 16 16"><path d="${ICONS[name]}"/></svg>`;
const size = (mb) =>
  mb >= 1000 ? `${(mb / 1000).toFixed(1)} GB` : `${mb} MB`;

// [id, depth, kind, name, size, frees, used, created, safety, tags, extra]
const IMAGES = [
  ["web", 1, "image", "web:latest", 1240, 910, "~3d ago", "2mo ago", "caution", [], { look: true, refused: true }],
  ["web1", 2, "container", "web-1", null, null, "3d ago", "3d ago", "caution", ["running"], { parent: "web", refused: true }],
  ["pg", 3, "volume", "pgdata", 640, 640, "~3d ago", "5mo ago", "caution", [], { parent: "web1", look: true, refused: true }],
  ["l0", 2, "layer", "ADD alpine-minirootfs-3.20.tar.gz /", 8, "shared", "-", "5mo ago", "safe", ["shared"], { parent: "web" }],
  ["l1", 2, "layer", "RUN apk add --no-cache nodejs-current", 142, 142, "-", "2mo ago", "safe", [], { parent: "web" }],
  ["l2", 2, "layer", "RUN pnpm install --frozen-lockfile", 760, 760, "-", "2mo ago", "safe", ["biggest"], { parent: "web" }],
  ["api", 1, "image", "api:2024-05", 880, 720, "~4mo ago", "6mo ago", "caution", [], { look: true }],
  ["old", 2, "container", "api-old", null, null, "4mo ago", "6mo ago", "caution", ["stopped"], { parent: "api" }],
  ["tmp", 3, "volume", "api-uploads", 210, 210, "~4mo ago", "6mo ago", "caution", [], { parent: "old", look: true, needs: true }],
  ["d1", 1, "image", "9f2c41ab77d0", 530, 530, "~7mo ago", "7mo ago", "safe", ["dangling"], { look: true }],
  ["node", 1, "image", "node:20-alpine", 190, 135, "~1mo ago", "8mo ago", "caution", ["unused"], { look: true }],
];
const VOLUMES = [
  ["redis", 1, "volume", "redis-data", 320, 320, "~9mo ago", "1y ago", "caution", ["unused"], { look: true }],
  ["es", 1, "volume", "es-indices", 1900, 1900, "~11mo ago", "1y ago", "caution", ["unused"], { look: true }],
  ["ci", 1, "volume", "ci-cache", 85, 85, "~2mo ago", "3mo ago", "caution", ["unused"], { look: true }],
];
const CACHE = [
  ["c1", 1, "cache", "pnpm install --frozen-lockfile", 1450, 1450, "2d ago", "2mo ago", "safe", [], {}],
  ["c2", 1, "cache", "apt-get update && apt-get install -y build-essential", 620, 620, "5d ago", "3mo ago", "safe", [], {}],
  ["c3", 1, "cache", "COPY . /app", 240, 240, "today", "today", "safe", ["in use"], { refused: true }],
  ["c4", 1, "cache", "go build -o /out/server ./cmd/server", 890, 890, "2mo ago", "4mo ago", "safe", [], {}],
];
const TABS = [
  ["images", "Images", IMAGES, "IMAGES"],
  ["volumes", "Volumes", VOLUMES, "VOLUMES"],
  ["cache", "Build cache", CACHE, "BUILD CACHE"],
];
const FILES = {
  "/": [["base", true, 520, "2d ago"], ["pg_wal", true, 96, "3d ago"], ["global", true, 14, "3d ago"], ["postgresql.conf", false, 1, "5mo ago"], ["PG_VERSION", false, 1, "5mo ago"]],
  "/base": [["16384", true, 410, "2d ago"], ["16385", true, 80, "1mo ago"], ["1", true, 30, "5mo ago"]],
};

const state = {
  tab: "images",
  open: new Set(["web", "web1", "api", "old"]),
  marks: new Set(["d1", "trim"]),
  selected: "web",
  sort: "Size",
  inside: location.hash === "#inside" ? { id: "pg", name: "pgdata", dir: "/" } : null,
  review: location.hash === "#review",
};
if (state.review) for (const id of ["api", "tmp"]) state.marks.add(id);
document.documentElement.dataset.theme = new URLSearchParams(location.search).get("theme") === "day" ? "light" : "dark";

const all = [...IMAGES, ...VOLUMES, ...CACHE];
const byId = (id) => all.find((r) => r[0] === id);
const rows = () => TABS.find((t) => t[0] === state.tab)[2];
function shown() {
  return rows().filter((r) => {
    let p = r[10].parent;
    while (p) {
      if (!state.open.has(p)) return false;
      p = byId(p)[10].parent;
    }
    return true;
  });
}
const markedItems = () => [...state.marks].filter((id) => id !== "trim");
const freed = () => markedItems().reduce((s, id) => s + (byId(id)[5] || 0), 0);

function nav() {
  const groups = [
    ["Browse", [["home", "Home"], ["folder", "Explorer"]]],
    ["Clean up", [["leftovers", "Leftovers"], ["uninstall", "Uninstall"], ["caches", "Caches & Projects"], ["runtimes", "Runtimes"], ["docker", "Docker"], ["time", "Time Machine"]]],
    ["Kept for now", [["held", "To Be Deleted"]]],
  ];
  return `<aside class="side"><div class="drag"></div><div class="brand"><i></i>MacCleanup</div>
  <nav class="nav">${groups.map(([g, items]) => `<div class="group">${g}</div>${items.map(([i, t]) => `<button ${t === "Docker" ? 'aria-current="page"' : ""}>${icon(i)}${t}</button>`).join("")}`).join("")}</nav>
  <div class="gauge"><div class="big"><span>77.8 GB</span><small>free</small></div><div class="sub">of 494 GB, 8.2 GB waiting in “To Be Deleted”</div>
  <div class="bar"><div class="used" style="width:82%"></div><div class="held" style="width:2%"></div></div></div>
  <div class="theme"><button data-theme="night">Night</button><button data-theme="day">Day</button></div></aside>`;
}

function tiles(list, chosen) {
  // A simple slice treemap: enough to show the look.
  const items = list.filter((x) => x.v > 0).sort((a, b) => b.v - a.v);
  let rest = items.reduce((s, x) => s + x.v, 0);
  let x = 0, y = 0, w = 100, h = 100;
  return items
    .map((t, i) => {
      const part = t.v / rest;
      rest -= t.v;
      const wide = i % 2 === 0;
      const tw = wide ? w * part : w;
      const th = wide ? h : h * part;
      const out = `<div class="tile ${t.safety} ${t.marked ? "marked" : ""} ${chosen === t.id ? "sel" : ""} ${tw < 14 || th < 30 ? "small" : ""}" data-tile="${t.id}" data-name="${t.name}"
        style="left:calc(${x}% + 6px);top:calc(${y}% + 6px);width:calc(${tw}% - 8px);height:calc(${th}% - 8px)">
        <div class="n">${t.name}</div><div class="s">${size(t.v)}</div><span class="check">✓</span></div>`;
      if (wide) { x += tw; w -= tw; } else { y += th; h -= th; }
      return out;
    })
    .join("");
}

function strip() {
  const on = state.marks.has("trim");
  return `<div class="vmstrip ${state.selected === "trim" ? "sel" : ""}" data-select="trim">
    <input class="chk" type="checkbox" data-mark="trim" ${on ? "checked" : ""}>
    <div><b>Shrink VM disk</b><div class="why">Docker.raw takes 63.9 GB on this Mac, 21.2 GB in use inside (42.7 GB not given back)
    ${on && markedItems().length ? '<div class="auto">Marked with your removals</div>' : ""}</div></div>
    <span class="num">≤ 42.7 GB</span>
    <button class="info" style="background:none;border:0;color:var(--muted)">${icon("info")}</button></div>`;
}

function line(r, total) {
  const [id, depth, kind, name, mb, frees, used, created, safety, tags, extra] = r;
  const folds = rows().some((c) => c[10].parent === id);
  const marked = state.marks.has(id);
  const layer = kind === "layer";
  return `<div class="row item ${layer ? "layer" : ""} ${state.selected === id ? "sel" : ""} ${extra.refused ? "dim" : ""}" tabindex="0" data-row="${id}">
    ${layer ? "<span></span>" : `<input class="chk" type="checkbox" data-mark="${id}" ${marked ? "checked" : ""}>`}
    <div class="name s-${safety}" style="--depth:${depth - 1}"><div class="line">
      ${folds ? `<button class="fold" data-fold="${id}" aria-expanded="${state.open.has(id)}">${icon("open")}</button>` : layer ? "" : '<span class="nofold"></span>'}
      ${layer ? icon("file") : `<i class="dot"></i>${icon(kind === "volume" ? "folder" : kind === "cache" ? "file" : "docker")}`}
      ${extra.look ? `<button class="go" data-look="${id}" title="Look inside"><span class="t">${name}</span>${icon("open")}</button>` : `<span class="t">${name}</span>`}
      ${tags.map((t) => `<span class="tag">${t}</span>`).join("")}
    </div>${depth === 1 ? `<div class="share"><i style="width:${(mb / total) * 100}%"></i></div>` : ""}</div>
    <span class="num strong">${mb === null ? "-" : size(mb)}</span>
    <span class="num">${frees === null ? "-" : typeof frees === "string" ? frees : size(frees)}</span>
    <span class="num">${used}</span><span class="num">${created}</span>
    <button class="info" data-select="${id}" aria-pressed="${state.selected === id}">${icon("info")}</button></div>`;
}

function details() {
  const id = state.selected;
  const head = (title, path, chip, safety, body, buttons) =>
    `<aside class="inspector"><div class="in s-${safety}"><h2>${title}</h2>${path ? `<div class="path">${path}</div>` : ""}<span class="chip">${chip}</span>
     <div class="detail-lines">${body}</div><div class="actions">${buttons}</div></div></aside>`;
  const mark = (id) => `<button class="btn wide ${state.marks.has(id) ? "" : "primary"}" data-mark="${id}">${state.marks.has(id) ? "Unmark" : "Mark for cleanup"}</button>`;
  const total = markedItems().length ? `<p class="marked">with everything you marked: frees ${size(freed())} in Docker</p>` : "";
  if (id === "trim")
    return head("Shrink VM disk", "", "Needs your call", "caution",
      `<p>Runs fstrim inside Docker's VM so space freed by deleting things goes back to the Mac. It runs by itself after every Docker removal, and you can run it alone here.</p>
       <p>Docker.raw takes 63.9 GB on this Mac; Docker uses 21.2 GB inside it.</p><p class="good">At most 42.7 GB can come back.</p>
       <p class="dim">It may give back less (or nothing) when nothing was freed in Docker since the last trim.</p>${total}`, mark("trim"));
  const r = byId(id);
  if (!r) return "";
  const [, , kind, name, mb, , used, created, safety, , extra] = r;
  const chip = safety === "safe" ? "Safe to remove" : "Needs your call";
  let body = "";
  if (kind === "layer")
    return head("layer of web:latest", "", chip, safety,
      `<code>${name}</code><p>size ${size(mb)} · created ${created}</p><p>only in this image: removing the image frees it</p><p class="dim">A layer goes with its image: mark the image.</p>`, "");
  if (kind === "image")
    body = `<p>tags: ${name}</p><p>created ${created}</p><p>last used: ${used.replace("~", "")} (worked out from its containers)</p><p class="dim">comes back: pull it again, or rebuild it</p><p class="good">frees now ${size(r[5])} · kept by other images ${size(mb - r[5])}</p>`;
  if (kind === "container") body = `<p>${r[9][0]} · image ${byId(extra.parent)[3]}</p><p>created ${created} · last run ${used}</p>`;
  if (kind === "volume") body = `<p>${size(mb)} · created ${created}</p><p>last used: ${used}</p><p class="warn">data in a volume cannot be recovered once it is removed</p>`;
  if (kind === "cache") body = `<code>RUN /bin/sh -c ${name}</code><p>regular · used 2 times · not shared</p><p>created ${created} · last used ${used}</p>`;
  if (extra.needs) body += '<p class="warn">remove these containers first: api-old</p>';
  if (extra.refused) body += `<p class="bad">cannot be removed: ${kind === "cache" ? "a build is using it right now" : "used by running container(s) web-1"}</p>`;
  const needs = extra.needs || id === "api";
  return head(name, kind === "cache" ? "" : `${kind}:${id}`, chip, safety, body + total,
    `${extra.refused ? "" : mark(id)}${needs ? '<button class="btn wide" data-mark="old">Mark the containers it needs</button>' : ""}${extra.look ? `<button class="btn wide" data-look="${id}">Look inside</button>` : ""}`);
}

function tray() {
  const n = markedItems().length;
  // #mixed: folders marked on other pages sit beside the Docker items.
  const mixed = location.hash === "#mixed";
  if (!state.marks.size && !mixed) return "";
  // The Mac's figure leads when there is one; Docker's then joins the text.
  const [gain, from] = mixed
    ? ["+3.1 GB", "77.8 GB free becomes 80.9 GB"]
    : [size(freed()), "freed inside Docker"];
  const what = [
    mixed ? "2 folders" : "",
    `${n} Docker item${n === 1 ? "" : "s"} marked`,
    mixed ? `${size(freed())} inside Docker` : "",
    state.marks.has("trim") ? "VM disk trim" : "",
  ];
  return `<div class="tray on"><div class="eq"><span class="gain">${gain}</span><span class="from">${from}</span></div>
    <span class="what">${what.filter(Boolean).join(" · ")}</span>
    <button class="btn primary" data-review>Review</button></div>`;
}

function dockerPage() {
  const [, , list, band] = TABS.find((t) => t[0] === state.tab);
  const tops = list.filter((r) => r[1] === 1);
  const total = tops.reduce((s, r) => s + r[4], 0);
  const here = list.filter((r) => state.marks.has(r[0]));
  const heads = ["Name", "Size", "Frees", "Last used", "Created"];
  return `<div class="app inspecting">${nav()}<section class="main">
    <div class="top"><div class="crumbs"><span class="path">Docker</span></div><div class="tools">
      <button class="btn">Rescan</button><button class="btn" data-foldall="0">Fold all</button><button class="btn" data-foldall="1">Unfold all</button>
      <label class="search">⌕<input type="search" placeholder="Filter"></label>
      <div class="seg"><button aria-pressed="true">Treemap</button><button aria-pressed="false">Bars</button><button aria-pressed="false">Hide</button></div></div></div>
    <div class="pinned">${strip()}
      <div class="tabs" role="tablist">${TABS.map(([k, t, l]) => {
        const top = l.filter((r) => r[1] === 1);
        const m = l.filter((r) => state.marks.has(r[0])).length;
        return `<button role="tab" aria-selected="${state.tab === k}" data-tab="${k}"><b>${t}</b><small>${top.length} items · ${size(top.reduce((s, r) => s + r[4], 0))}</small>${m ? `<span class="gain">${m} marked</span>` : ""}</button>`;
      }).join("")}</div>
      <div class="stats"><span><b>4 images</b></span><span><b>5 volumes</b></span><span><b>4 cache records</b></span><span><b>21.2 GB</b>in use inside Docker</span></div>
      <div class="graph"><div class="map in groups">${tiles(tops.map((r) => ({ id: r[0], name: r[3], v: r[4], safety: r[8], marked: state.marks.has(r[0]) })), state.selected)}</div></div>
    </div>
    <div class="list docker"><div class="headbar"><div class="row head"><span></span>${heads.map((h) => `<button class="${h === "Name" ? "left" : ""}" ${state.sort === h ? `aria-sort="${h === "Name" ? "ascending" : "descending"}"` : ""} data-sort="${h}">${h}</button>`).join("")}<span></span></div></div>
      <div class="scroll">
        <div class="row band" data-band><input class="chk" type="checkbox" data-bulk><div class="said"><b>${band}</b><span>${tops.length} · ${size(total)}</span>${here.length ? `<span class="gain">${here.length} marked, frees ${size(here.reduce((s, r) => s + (r[5] || 0), 0))}</span>` : ""}</div></div>
        <div class="card">${shown().map((r) => line(r, total)).join("")}</div>
      </div></div>
    ${tray()}</section>${details()}</div>`;
}

function browsePage() {
  const { name, dir } = state.inside;
  const entries = FILES[dir] || [];
  const total = entries.reduce((s, e) => s + e[2], 0);
  const crumbs = dir === "/" ? [] : dir.slice(1).split("/");
  return `<div class="app">${nav()}<section class="main">
    <div class="top"><button class="btn primary" data-back>← Back to Docker</button>
      <div class="crumbs"><button class="btn up" data-up ${dir === "/" ? "disabled" : ""}>${icon("up")}Up</button>
        <button data-back>Docker</button><span>›</span><button data-dir="/">volume ${name}</button>${crumbs.map((c, i) => `<span>›</span><button data-dir="/${crumbs.slice(0, i + 1).join("/")}">${c}</button>`).join("")}</div>
      <div class="tools"><button class="btn">Rescan</button><label class="search">⌕<input type="search" placeholder="Filter"></label>
        <div class="seg"><button aria-pressed="true">Treemap</button><button aria-pressed="false">Bars</button></div></div></div>
    <div class="scroll">
      <div class="stats"><span><b>${entries.length} items</b></span><span><b>${size(total)}</b>folders counted with everything inside</span></div>
      <div class="stage"><div class="map in" style="height:260px">${tiles(entries.map((e) => ({ id: e[0], name: e[0], v: e[2], safety: "caution" })))}</div></div>
      <p class="readonly">Read-only: nothing here can be changed.</p>
      <div class="stage"><div class="table browse">
        <div class="row head"><span></span><button class="left">Name</button><button aria-sort="descending">Size</button><button>Modified</button><span></span></div>
        ${entries.map(([n, isDir, mb, when]) => `<div class="row" tabindex="0" ${isDir ? `data-enter="${n}"` : ""}>
          <span></span><div class="name s-caution"><div class="line">${icon(isDir ? "folder" : "file")}${isDir ? `<button class="go"><span class="t">${n}</span>${icon("open")}</button>` : `<span class="t">${n}</span>`}</div>
          <div class="share"><i style="width:${(mb / entries[0][2]) * 100}%"></i></div></div>
          <span class="num strong">${size(mb)}</span><span class="num">${when}</span><span></span></div>`).join("") || '<p class="empty">(reading the folder…)</p>'}
      </div></div>
    </div></section></div>`;
}

function reviewSheet() {
  if (!state.review) return "";
  const blocked = state.marks.has("tmp") && !state.marks.has("old");
  const cmd = (line, up) => `<div class="cmdbox"><code>${line}</code><p>Docker: frees up to ${up}, via /usr/local/bin/docker</p></div>`;
  return `<div class="scrim open"><div class="sheet" role="dialog"><header><h2>Review before anything moves</h2><p class="sub">Everything marked is listed here. Nothing happens until you confirm.</p></header>
    <div class="body"><div class="recap"><div class="gain"><b>${size(freed())}</b><small>freed inside Docker</small></div><div><b>${markedItems().length}</b><small>Docker items</small></div></div>
    ${blocked ? '<p class="warnline">api-uploads is held by container(s) api-old that are not marked</p>' : ""}
    <div class="h">Commands to run, in this order</div>
    ${state.marks.has("old") ? cmd("docker container rm api-old (c0ffee2)", "0 MB") : ""}
    ${cmd("docker image rm sha256:9f2c41ab77d0…", "530 MB")}
    ${state.marks.has("api") ? cmd("docker image rm api:2024-05", "720 MB") : ""}
    ${state.marks.has("tmp") ? cmd("docker volume rm api-uploads", "210 MB") : ""}
    ${state.marks.has("trim") ? cmd("docker run --rm --pull=never --privileged --pid=host maccleanup/vm-tools:1", "42.7 GB") : ""}
    <p class="sub">Commands cannot be undone.</p></div>
    <footer><span class="hint">${blocked ? "Cancel, then mark the containers it needs" : ""}</span>
    
    <button class="btn" data-close>Cancel</button><button class="btn primary" ${blocked ? "disabled" : ""} data-close>Run commands</button></footer></div></div>`;
}

function render() {
  const scroll = document.querySelector(".list > .scroll")?.scrollTop ?? 0;
  document.getElementById("root").innerHTML = (state.inside ? browsePage() : dockerPage()) + reviewSheet();
  const list = document.querySelector(".list > .scroll");
  if (list) list.scrollTop = scroll;
}

function look(id) {
  state.inside = { id, name: byId(id)[3], dir: "/" };
  render();
}

document.addEventListener("click", (e) => {
  const at = (key) => e.target.closest(`[data-${key}]`);
  let el;
  if ((el = e.target.closest("button[data-theme]"))) document.documentElement.dataset.theme = el.dataset.theme === "day" ? "light" : "dark";
  else if ((el = at("mark")) && byId(el.dataset.mark)?.[10].refused) { e.preventDefault(); alertToast(byId(el.dataset.mark)[2] === "cache" ? "A build is using this cache record right now" : "In use by running container(s): web-1. Stop them in Docker first"); }
  else if ((el = at("mark"))) { const id = el.dataset.mark; state.marks.has(id) ? state.marks.delete(id) : state.marks.add(id); if (id !== "trim" && markedItems().length) state.marks.add("trim"); if (!markedItems().length && id !== "trim") state.marks.delete("trim"); render(); }
  else if ((el = at("fold"))) { const id = el.dataset.fold; state.open.has(id) ? state.open.delete(id) : state.open.add(id); render(); }
  else if ((el = at("look"))) look(el.dataset.look);
  else if (at("back")) { state.inside = null; render(); }
  else if (at("up")) { state.inside.dir = "/"; render(); }
  else if ((el = at("dir"))) { state.inside.dir = el.dataset.dir; render(); }
  else if ((el = at("enter"))) { const d = state.inside.dir; state.inside.dir = `${d === "/" ? "" : d}/${el.dataset.enter}`; render(); }
  else if ((el = at("tab"))) { state.tab = el.dataset.tab; state.selected = null; render(); }
  else if ((el = at("foldall"))) { state.open = new Set(el.dataset.foldall === "1" ? all.map((r) => r[0]) : []); render(); }
  else if ((el = at("sort"))) { state.sort = el.dataset.sort; render(); }
  else if (at("bulk")) { const safe = rows().filter((r) => (r[9].includes("dangling") || r[2] === "cache") && !r[10].refused).map((r) => r[0]); if (!safe.length) alertToast("Volumes hold data: mark them one at a time"); else { const on = safe.every((i) => state.marks.has(i)); safe.forEach((i) => (on ? state.marks.delete(i) : state.marks.add(i))); on ? markedItems().length || state.marks.delete("trim") : state.marks.add("trim"); render(); } }
  else if (at("review")) { state.review = true; render(); }
  else if (at("close")) { state.review = false; render(); }
  else if ((el = at("select"))) { state.selected = state.selected === el.dataset.select ? null : el.dataset.select; render(); }
  else if ((el = at("tile"))) { state.selected = el.dataset.tile; render(); }
  else if ((el = at("row"))) { state.selected = el.dataset.row; render(); }
});
document.addEventListener("dblclick", (e) => {
  const row = e.target.closest("[data-row]");
  if (row && byId(row.dataset.row)?.[10].look) look(row.dataset.row);
});
function alertToast(text) {
  document.body.insertAdjacentHTML("beforeend", `<div class="toast on">${text}</div>`);
  setTimeout(() => document.querySelector("body > .toast")?.remove(), 2500);
}
render();
