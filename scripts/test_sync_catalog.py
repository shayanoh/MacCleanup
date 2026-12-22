"""Tests of sync-catalog.py: python3 -I scripts/test_sync_catalog.py"""

import importlib.util
import pathlib
import sys
import unittest

_path = pathlib.Path(__file__).with_name("sync-catalog.py")
_spec = importlib.util.spec_from_file_location("sync_catalog", _path)
sync = importlib.util.module_from_spec(_spec)
sys.dont_write_bytecode = True
_spec.loader.exec_module(sync)


def cask(token, zap=(), uninstall=(), apps=()):
    artifacts = [{"app": list(apps)}]
    if uninstall:
        artifacts.append({"uninstall": list(uninstall)})
    if zap:
        artifacts.append({"zap": list(zap)})
    return {"token": token, "artifacts": artifacts, "desc": "not read", "version": "1"}


class Casks(unittest.TestCase):
    def test_keeps_only_read_fields(self):
        lines, refused = sync.project_casks(
            [
                cask(
                    "foo",
                    apps=["Foo.app", {"target": "/Applications/Foo.app"}],
                    uninstall=[{"quit": "com.foo.app", "pkgutil": ["com.foo.pkg"], "script": {}}],
                    zap=[{"trash": ["~/Library/Caches/com.foo.app"], "launchctl": "com.foo.agent"}],
                )
            ]
        )
        self.assertEqual(refused, [])
        self.assertEqual(
            lines,
            [
                {
                    "t": "foo",
                    "a": ["Foo.app"],
                    "q": ["com.foo.app"],
                    "p": ["com.foo.pkg"],
                    "l": ["com.foo.agent"],
                    "z": ["~/Library/Caches/com.foo.app"],
                }
            ],
        )

    def test_str_and_list_values(self):
        lines, _ = sync.project_casks(
            [cask("foo", zap=[{"delete": "~/Library/Logs/Foo"}, {"trash": ["~/Library/Caches/Foo"]}])]
        )
        self.assertEqual(lines[0]["z"], ["~/Library/Caches/Foo", "~/Library/Logs/Foo"])

    def test_cask_without_zap_paths_is_omitted(self):
        lines, _ = sync.project_casks([cask("foo", uninstall=[{"quit": "com.foo"}])])
        self.assertEqual(lines, [])

    def test_drops_rmdir(self):
        lines, _ = sync.project_casks(
            [cask("foo", zap=[{"rmdir": "~/Library/Application Support/Vendor", "trash": "~/.foorc"}])]
        )
        self.assertEqual(lines[0]["z"], ["~/.foorc"])

    def test_sorted_by_token(self):
        z = [{"trash": "~/Library/Caches/Foo"}]
        lines, _ = sync.project_casks([cask("zed", zap=z), cask("abc", zap=z)])
        self.assertEqual([x["t"] for x in lines], ["abc", "zed"])


class Paths(unittest.TestCase):
    def test_allowed_shapes(self):
        for p in [
            "~/Library/Caches/com.foo",
            "~/Library/Preferences/com.foo.*.plist",
            "~/.config/foo",
            "~/.cache/foo",
            "~/.local/share/foo",
            "~/.vscode",
            "/Library/LaunchDaemons/com.foo.plist",
        ]:
            self.assertTrue(sync.allowed(p), p)

    def test_refuses_dotdot_relative_outside_roots_and_mid_glob(self):
        for p in [
            "~/Library/Caches/../../x",
            "Library/Caches/foo",
            "/usr/local/foo",
            "/Users/Shared/foo",
            "/var/db/receipts/com.foo.bom",
            "/Library/Extensions/foo.kext",
            "~/Documents/Foo",
            "~/Library/*/foo",
            "~/Library/Caches",
            "~/.config",
            "~/.ab",
            "~/.ssh",
            "~/.aws/credentials",
            "~/Library/Mobile Documents/iCloud~com~x",
            "~/Library/CloudStorage/Dropbox",
            "~/Library/Keychains/x",
        ]:
            self.assertFalse(sync.allowed(p), p)

    def test_refuses_broad_glob(self):
        for p in ["~/Library/Caches/*", "~/Library/Preferences/com.*", "/Library/LaunchDaemons/*.plist"]:
            self.assertFalse(sync.allowed(p), p)

    def test_refused_paths_are_listed(self):
        lines, refused = sync.project_casks(
            [cask("foo", zap=[{"trash": ["~/Documents/Foo", "~/Library/Caches/Foo"]}])]
        )
        self.assertEqual(refused, ["foo: ~/Documents/Foo"])
        self.assertEqual(lines[0]["z"], ["~/Library/Caches/Foo"])


class Kudu(unittest.TestCase):
    def test_kudu_skips_cleanup_action_needs_admin_and_ages(self):
        files = {
            "apps": {
                "apps": [
                    {"id": "a", "name": "A", "paths": ["${CACHES}/a.app"]},
                    {"id": "b", "name": "B", "paths": ["${HOME}"], "cleanupAction": "x"},
                    {"id": "c", "name": "C", "paths": ["${CACHES}/c.app"], "minAgeDays": 7},
                ]
            },
            "system": {
                "cleanTargets": [
                    {"path": "${TMPDIR}", "subcategory": "Temp"},
                    {"path": "${LIBRARY}/Logs/foo", "subcategory": "Admin", "needsAdmin": True},
                    {"path": "${LIBRARY}/Saved Application State", "subcategory": "State"},
                    {"path": "${APP_SUPPORT}/CrashReporter", "subcategory": "Crash"},
                ]
            },
        }
        got = sync.project_kudu(files)
        self.assertEqual(
            got,
            [
                {"id": "a", "n": "A", "p": ["~/Library/Caches/a.app"]},
                {"id": "crash", "n": "Crash", "p": ["~/Library/Application Support/CrashReporter"]},
            ],
        )

    def test_kudu_chromium_profiles(self):
        files = {
            "browsers": {
                "chromiumCacheDirs": {"profile": [{"dir": "Cache"}], "shared": [{"dir": "ShaderCache"}]},
                "chromium": [{"key": "chrome", "base": "${APP_SUPPORT}/Google/Chrome", "cache": "${CACHES}/Google/Chrome"}],
            }
        }
        got = sync.project_kudu(files)
        self.assertEqual(
            got,
            [
                {
                    "id": "chrome",
                    "n": "chrome",
                    "p": [
                        "~/Library/Application Support/Google/Chrome/Default/Cache",
                        "~/Library/Application Support/Google/Chrome/Profile */Cache",
                        "~/Library/Application Support/Google/Chrome/ShaderCache",
                        "~/Library/Caches/Google/Chrome",
                    ],
                }
            ],
        )


class Check(unittest.TestCase):
    def test_304_means_up_to_date(self):
        asked = []

        def fetch(url, headers):
            asked.append(headers)
            return 304, {}, b""

        same = sync.casks_unchanged(fetch, {"etag": '"abc"', "last_modified": "Tue"})
        self.assertTrue(same)
        self.assertEqual(asked, [{"If-None-Match": '"abc"', "If-Modified-Since": "Tue"}])


if __name__ == "__main__":
    unittest.main()
