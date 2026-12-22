"""Refetch the rule catalog in data/catalog/ (standard library only).

python3 -I scripts/sync-catalog.py --check   # did upstream change? writes nothing
python3 -I scripts/sync-catalog.py --write   # fetch, project, rewrite data/catalog/

Exit: 0 up to date (or written), 1 upstream differs (--check), 2 error.
The Rust rules in src/catalog/rules.rs decide what is ever offered; the rules
here only keep what could never be offered out of the shipped file.
"""

import argparse
import datetime
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import urllib.error
import urllib.request

DATA = pathlib.Path(__file__).resolve().parent.parent / "data" / "catalog"
CASKS_URL = "https://formulae.brew.sh/api/cask.json"
KUDU_REPO = "https://github.com/AdventDevInc/kudu"
KUDU_RAW = "https://raw.githubusercontent.com/AdventDevInc/kudu/{}/rules/darwin/{}.json"
KUDU_FILES = ["apps", "browsers", "gaming", "gpu-cache", "system"]
USER_AGENT = "maccleanup-sync"
MAX_BYTES = 200 * 1024 * 1024

SYSTEM_LIBRARY = {
    "Application Support",
    "Caches",
    "Preferences",
    "LaunchAgents",
    "LaunchDaemons",
    "PrivilegedHelperTools",
    "PreferencePanes",
    "Logs",
}
# Synced trees, credentials and messages: never named by the data.
NEVER_LIBRARY = {
    "Accounts",
    "Calendars",
    "CloudStorage",
    "Keychains",
    "Mail",
    "Messages",
    "Mobile Documents",
    "Safari",
}
SECRET_DIRS = {".ssh", ".gnupg", ".aws", ".kube"}
MIN_DOT_NAME = 5
MIN_GLOB_PREFIX = 5
TEMPLATES = {
    "${HOME}": "~",
    "${APP_SUPPORT}": "~/Library/Application Support",
    "${CACHES}": "~/Library/Caches",
    "${LIBRARY}": "~/Library",
}


def allowed(path):
    """May a catalog path of this shape ship? A glob only in the last part."""
    if path.startswith("~/"):
        parts, home = path[2:].split("/"), True
    elif path.startswith("/Library/"):
        parts, home = path[len("/Library/") :].split("/"), False
    else:
        return False
    if any(p in ("", ".", "..") for p in parts) or any("*" in p for p in parts[:-1]):
        return False
    if "*" in parts[-1] and len(parts[-1].split("*")[0]) < MIN_GLOB_PREFIX:
        return False
    if not home:
        return len(parts) >= 2 and parts[0] in SYSTEM_LIBRARY
    first = parts[0]
    if first == "Library":
        return len(parts) >= 3 and parts[1] not in NEVER_LIBRARY
    if first in (".config", ".cache"):
        return len(parts) >= 2
    if first == ".local":
        return len(parts) >= 3 and parts[1] == "share"
    return (
        first.startswith(".")
        and first not in SECRET_DIRS
        and first != ".Trash"
        and len(first) - 1 >= MIN_DOT_NAME
    )


def _strings(value):
    """Upstream writes one value as a string and several as a list."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, list):
        return [v for v in value if isinstance(v, str)]
    return []


def project_casks(raw):
    """(lines, refused paths): only the fields rules.rs reads, sorted by token."""
    lines, refused = [], []
    for cask in raw:
        token = cask.get("token")
        if not isinstance(token, str):
            continue
        found = {k: set() for k in "aqplz"}
        for artifact in cask.get("artifacts") or []:
            found["a"].update(
                pathlib.PurePosixPath(n).name
                for n in _strings(artifact.get("app"))
                if n.endswith(".app")
            )
            for stanza in (artifact.get("uninstall") or []) + (artifact.get("zap") or []):
                found["q"].update(_strings(stanza.get("quit")))
                found["p"].update(_strings(stanza.get("pkgutil")))
                found["l"].update(_strings(stanza.get("launchctl")))
            for stanza in artifact.get("zap") or []:
                for path in _strings(stanza.get("trash")) + _strings(stanza.get("delete")):
                    if allowed(path):
                        found["z"].add(path)
                    else:
                        refused.append(f"{token}: {path}")
        if not found["z"]:
            continue
        line = {"t": token}
        line.update({k: sorted(v) for k, v in found.items() if v})
        lines.append(line)
    lines.sort(key=lambda x: x["t"])
    return lines, sorted(refused)


def _template(path):
    for name, value in TEMPLATES.items():
        if path == name or path.startswith(name + "/"):
            path = value + path[len(name) :]
    return None if "${" in path or "*" in path else path


def _rule(ident, name, paths):
    paths = [p for p in paths if p and allowed(p.replace("Profile *", "Profile 1"))]
    return {"id": ident, "n": name, "p": sorted(paths)} if paths else None


def project_kudu(files):
    """Plain cache folders only: what a folder move can honestly do."""
    # A folder move cannot honour an age, run a tool's action or pick children.
    skip = {
        "cleanupAction",
        "needsAdmin",
        "fileMatch",
        "cacheReset",
        "minAgeDays",
        "childSubdir",
        "excludeChildren",
    }
    rules = []
    for kind in ("apps", "gaming", "gpu-cache"):
        for app in files.get(kind, {}).get("apps", []):
            if not skip & app.keys():
                paths = [_template(p) for p in app.get("paths", [])]
                rules.append(_rule(app["id"], app["name"], paths))
    for target in files.get("system", {}).get("cleanTargets", []):
        # TMPDIR is milestone 7's Temporary files list.
        if not skip & target.keys() and "${TMPDIR}" not in target["path"]:
            name = target["subcategory"]
            ident = name.lower().replace(" ", "-")
            rules.append(_rule(ident, name, [_template(target["path"])]))
    browsers = files.get("browsers", {})
    dirs = browsers.get("chromiumCacheDirs", {})
    for browser in browsers.get("chromium", []):
        base, cache = _template(browser["base"]), _template(browser.get("cache", ""))
        paths = [cache]
        for d in dirs.get("profile", []):
            paths += [f"{base}/Default/{d['dir']}", f"{base}/Profile */{d['dir']}"]
        paths += [f"{base}/{d['dir']}" for d in dirs.get("shared", [])]
        rules.append(_rule(browser["key"], browser["key"], paths))
    firefox = [browsers.get("firefox")] + browsers.get("firefoxForks", [])
    for browser in filter(None, firefox):
        key = browser.get("key", "firefox")
        rules.append(_rule(key, key, [_template(browser.get("cache", ""))]))
    return sorted(filter(None, rules), key=lambda r: r["id"])


def fetch(url, headers):
    """(status, headers, body); a 304 is an answer, anything else raises."""
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, **headers})
    try:
        with urllib.request.urlopen(request, timeout=120) as response:
            body = response.read(MAX_BYTES + 1)
            if len(body) > MAX_BYTES:
                raise ValueError(f"{url}: larger than {MAX_BYTES} bytes")
            return response.status, dict(response.headers), body
    except urllib.error.HTTPError as error:
        if error.code == 304:
            return 304, {}, b""
        raise


def casks_unchanged(fetcher, source):
    headers = {}
    if source.get("etag"):
        headers["If-None-Match"] = source["etag"]
    if source.get("last_modified"):
        headers["If-Modified-Since"] = source["last_modified"]
    return bool(headers) and fetcher(CASKS_URL, headers)[0] == 304


def kudu_head():
    out = subprocess.run(
        ["git", "ls-remote", KUDU_REPO, "HEAD"],
        capture_output=True,
        text=True,
        check=True,
        timeout=60,
    ).stdout
    return out.split()[0]


def jsonl(lines):
    return "".join(
        json.dumps(x, ensure_ascii=False, separators=(",", ":")) + "\n" for x in lines
    )


def read_lines(name, key):
    try:
        with open(DATA / name, encoding="utf-8") as f:
            return {x[key]: x for x in map(json.loads, f)}
    except FileNotFoundError:
        return {}


def summarize(name, old, new, field):
    added, removed = new.keys() - old.keys(), old.keys() - new.keys()
    before = {p for x in old.values() for p in x.get(field, [])}
    after = {p for x in new.values() for p in x.get(field, [])}
    ids = sum(
        1
        for k in new.keys() & old.keys()
        if any(new[k].get(f) != old[k].get(f) for f in "qpl")
    )
    print(f"{name}: {len(new)} entries, +{len(added)} -{len(removed)}, {ids} with changed ids")
    print(f"  paths +{len(after - before)} -{len(before - after)}")
    dots = sorted(p for p in after - before if p.startswith("~/.")) if old else []
    for p in dots:
        print(f"  new home dot-folder path: {p}")


def write_atomically(path, text):
    temp = path.with_name(path.name + ".new")
    temp.write_text(text, encoding="utf-8")
    os.replace(temp, path)


def download():
    status, headers, body = fetch(CASKS_URL, {})
    raw = json.loads(body)
    lines, refused = project_casks(raw)
    revision = kudu_head()
    bodies = {n: fetch(KUDU_RAW.format(revision, n), {})[2] for n in KUDU_FILES}
    kudu = project_kudu({n: json.loads(b) for n, b in bodies.items()})
    if not lines or not kudu:
        raise ValueError("an empty projection: upstream changed its shape")
    now = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    lower = {k.lower(): v for k, v in headers.items()}
    sources = {
        "casks": {
            "url": CASKS_URL,
            "fetched_at": now,
            "etag": lower.get("etag"),
            "last_modified": lower.get("last-modified"),
            "sha256": hashlib.sha256(body).hexdigest(),
            "count": len(lines),
            "revision": raw[0].get("tap_git_head"),
        },
        "kudu": {
            "url": KUDU_REPO,
            "fetched_at": now,
            "sha256": hashlib.sha256(b"".join(bodies.values())).hexdigest(),
            "count": len(kudu),
            "revision": revision,
        },
    }
    return lines, kudu, refused, sources


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--write", action="store_true")
    args = parser.parse_args()
    if args.check:
        try:
            sources = json.loads((DATA / "SOURCES.json").read_text())
        except FileNotFoundError:
            sources = {}
        if casks_unchanged(fetch, sources.get("casks", {})) and kudu_head() == sources.get(
            "kudu", {}
        ).get("revision"):
            print("up to date")
            return 0
    lines, kudu, refused, sources = download()
    old_casks, old_kudu = read_lines("casks.jsonl", "t"), read_lines("kudu-darwin.jsonl", "id")
    new_casks = {x["t"]: x for x in lines}
    new_kudu = {x["id"]: x for x in kudu}
    summarize("casks", old_casks, new_casks, "z")
    summarize("kudu", old_kudu, new_kudu, "p")
    print(f"paths refused (not shipped): {len(refused)}")
    if args.check:
        return int(new_casks != old_casks or new_kudu != old_kudu)
    for line in refused:
        print(f"  {line}")
    DATA.mkdir(parents=True, exist_ok=True)
    write_atomically(DATA / "casks.jsonl", jsonl(lines))
    write_atomically(DATA / "kudu-darwin.jsonl", jsonl(kudu))
    write_atomically(DATA / "SOURCES.json", json.dumps(sources, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:  # a script: say why and fail
        print(f"sync-catalog: {error}", file=sys.stderr)
        sys.exit(2)
