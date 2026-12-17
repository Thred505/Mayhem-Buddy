#!/usr/bin/env python3
"""Tests for scripts/data-action.py, on fixtures written to temp dirs. Standard library only.

    python3 -I scripts/data-action-test.py
"""

import json
import os
import re
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "data-action.py")
PATH_OLD = "data/16.24-20261215-9ef25a21d7a7"
PATH_NEW = "data/16.24-20261217-aaaaaaaaaaaa"
TREE = "a" * 40
SAFE_ONLY = re.compile(r"^[A-Za-z0-9 ._:;,>/+|#-]*$")


def save(path, value):
    with open(path, "w", encoding="utf-8") as f:
        json.dump(value, f)


def parse(text):
    out = {}
    for line in text.splitlines():
        k, _, v = line.partition("=")
        out[k] = v
    return out


class Fixture:
    """A set of source indexes, a data dir and a rule file, all in one temp dir."""

    def __init__(self, test):
        tmp = tempfile.TemporaryDirectory()
        test.addCleanup(tmp.cleanup)
        self.root = tmp.name
        self.ix = os.path.join(self.root, "ix")
        self.data = os.path.join(self.root, "data")
        os.makedirs(self.ix)
        os.makedirs(os.path.join(self.data, "sources"))
        self.rule_file = os.path.join(self.root, "aramkit.rs")
        self.set_rule(9)
        self.aramhex(patch="16.24", seq=27)
        self.aramkit(path=PATH_OLD)
        self.ddragon(["16.24.1", "16.23.1"])
        self.cdragon("16.24.8469498+branch.releases-16-24.content.release")
        save(os.path.join(self.data, "starter.json"), {"patch": "16.24", "aramhex_seq": 27})
        self.digest(rule=9, ddragon="16.24.1", data_path=PATH_OLD)

    def set_rule(self, n):
        with open(self.rule_file, "w", encoding="utf-8") as f:
            f.write(f"use x;\n\npub const RULE: u32 = {n};\npub const OTHER: u32 = 3;\n")

    def aramhex(self, **kw):
        doc = {"patch": "16.24", "seq": 27, "bands": True, "mode": "normal", "files": {}}
        doc.update(kw)
        save(os.path.join(self.ix, "aramhex.json"), doc)

    def aramkit(self, path=PATH_OLD, version="16.24"):
        save(os.path.join(self.ix, "aramkit.json"),
             {"latest": version, "versions": [{"version": version, "dataPath": path}]})

    def ddragon(self, v):
        save(os.path.join(self.ix, "ddragon.json"), v)

    def cdragon(self, v):
        save(os.path.join(self.ix, "cdragon.json"), {"version": v})

    def digest(self, **kw):
        save(os.path.join(self.data, "sources", "aramkit.json"), kw)

    def decide(self, age=0, tree=TREE, stopped=None, force=False):
        args = ["decide", "--indexes", self.ix, "--data", self.data, "--rule-file", self.rule_file,
                "--age-days", str(age), "--tree", tree]
        if stopped:
            args += ["--stopped-key", stopped]
        if force:
            args.append("--force")
        p = run(*args)
        return p.returncode, parse(p.stdout)


def run(*args):
    return subprocess.run([sys.executable, "-I", SCRIPT, *args], capture_output=True, text=True)


class Decide(unittest.TestCase):
    def check(self, f, build, alarm=None, why=None, **kw):
        code, o = f.decide(**kw)
        self.assertEqual(code, 0)
        self.assertEqual(o["build"], "true" if build else "false", o)
        if alarm is not None:
            self.assertEqual(o["alarm"], "true" if alarm else "false", o)
        if why:
            self.assertIn(why, o["why"])
        self.assertRegex(o["key"], r"^[0-9a-f]{64}$")
        return o

    def test_01_nothing_moved(self):
        self.check(Fixture(self), False, False, "nothing moved")

    def test_02_aramhex_seq_moved(self):
        f = Fixture(self)
        f.aramhex(seq=28)
        self.check(f, True, False, "AramHex 16.24 seq 27 -> 16.24 seq 28")

    def test_03_aramkit_path_moved(self):
        f = Fixture(self)
        f.aramkit(path=PATH_NEW)
        o = self.check(f, True, False, PATH_OLD)
        self.assertIn(PATH_NEW, o["why"])

    def test_04_ddragon_moved(self):
        f = Fixture(self)
        f.ddragon(["16.24.2"])
        self.check(f, True, False, "Data Dragon 16.24.1 -> 16.24.2")

    def test_05_rule_moved(self):
        f = Fixture(self)
        f.digest(rule=8, ddragon="16.24.1", data_path=PATH_OLD)
        self.check(f, True, False, "ARAMKit rule 8 -> 9")

    def test_06_digest_and_starter_missing(self):
        f = Fixture(self)
        os.remove(os.path.join(f.data, "sources", "aramkit.json"))
        self.check(f, True, False, "ARAMKit digest missing")
        os.remove(os.path.join(f.data, "starter.json"))
        code, _ = f.decide()
        self.assertEqual(code, 2)

    def test_07_force(self):
        f = Fixture(self)
        self.check(f, True, False, "asked", force=True)
        f.aramhex(seq=28, bands=False)
        self.check(f, False, why="no rank bands", force=True)

    def test_08_no_bands(self):
        f = Fixture(self)
        f.aramhex(seq=28, bands=False)
        self.check(f, False, False, "no rank bands")

    def test_09_mode(self):
        f = Fixture(self)
        f.aramhex(seq=28, mode="event")
        self.check(f, False, False, "not in its normal mode")

    def test_10_went_back_first(self):
        f = Fixture(self)
        f.aramhex(seq=26, bands=False, mode="event")
        f.ddragon(["16.25.1"])
        self.check(f, False, True, "went back")

    def test_11_dd_cd_disagree(self):
        f = Fixture(self)
        f.ddragon(["16.25.1"])
        self.check(f, False, False, "waiting for Data Dragon and CommunityDragon")

    def test_12_mixed(self):
        f = Fixture(self)
        f.aramhex(patch="16.25", seq=1)
        f.ddragon(["16.25.1"])
        f.cdragon("16.25.1+branch.x")
        self.check(f, True, False, "mixed: ARAMKit 16.24")
        g = Fixture(self)
        g.ddragon(["16.25.1"])
        g.cdragon("16.25.1+branch.x")
        o = self.check(g, True, False, "mixed: AramHex 16.24, ARAMKit 16.24")

    def test_13_stale(self):
        f = Fixture(self)
        f.aramhex(seq=28, bands=False)
        self.check(f, False, True, "no rank bands", age=8)
        o = self.check(f, False, False, age=3)
        self.assertEqual(o["stale"], "false")
        code, o = f.decide(age=8)
        self.assertEqual(o["stale"], "true")
        with open(os.path.join(f.ix, "aramhex.json"), "w") as h:
            h.write("{not json")
        self.check(f, False, True, "unreadable: AramHex", age=8)
        g = Fixture(self)
        g.aramhex(seq=28)
        code, o = g.decide(age=8)
        self.assertEqual((o["build"], o["stale"]), ("true", "true"))

    def test_14_stopped_key(self):
        f = Fixture(self)
        f.digest(rule=8, ddragon="16.24.1", data_path=PATH_OLD)
        _, o = f.decide()
        key = o["key"]
        self.check(f, False, False, "stopped on these sources and this main", stopped=key)
        self.check(f, True, stopped=key, tree="b" * 40)
        self.check(f, True, stopped=key, force=True)
        f.ddragon(["16.24.2"])
        self.check(f, True, stopped=key)

    def test_15_hostile_fields(self):
        for name, setup in (
            ("AramHex", lambda f: f.aramhex(patch="16.24.x$(y)")),
            ("Data Dragon", lambda f: f.ddragon(["16.24.1;rm"])),
            ("CommunityDragon", lambda f: f.cdragon("16.24.`id`")),
        ):
            f = Fixture(self)
            setup(f)
            code, o = f.decide()
            self.assertEqual(code, 0)
            self.assertEqual(o["build"], "false")
            self.assertIn("unreadable: " + name, o["why"])
            for k in ("why", "sources"):
                self.assertRegex(o[k], SAFE_ONLY)
                self.assertLessEqual(len(o[k]), 300)
            self.assertNotIn("rm", o["why"])
            self.assertNotIn("id", o["why"].replace("unreadable", ""))

    def test_15b_hostile_digest_is_cleaned(self):
        f = Fixture(self)
        f.digest(rule=9, ddragon="16.24.1", data_path="x$(rm -rf)`id`\n" + "y" * 400)
        code, o = f.decide()
        self.assertEqual((code, o["build"]), (0, "true"))
        for k in ("why", "sources"):
            self.assertRegex(o[k], SAFE_ONLY)
            self.assertLessEqual(len(o[k]), 300)
        self.assertNotIn("$", o["why"])

    def test_16_output_charset(self):
        f = Fixture(self)
        f.aramhex(seq=28)
        _, o = f.decide()
        for k in ("why", "sources"):
            self.assertRegex(o[k], SAFE_ONLY)
            self.assertLessEqual(len(o[k]), 300)

    def test_17_full_matches(self):
        for name, setup in (
            ("AramHex", lambda f: f.aramhex(patch="16.24\n")),
            ("Data Dragon", lambda f: f.ddragon(["16.24.1x"])),
            ("AramHex", lambda f: f.aramhex(seq=True)),
            ("AramHex", lambda f: f.aramhex(seq=27.0)),
            ("ARAMKit", lambda f: f.aramkit(path=PATH_OLD + "\n")),
        ):
            f = Fixture(self)
            setup(f)
            self.check(f, False, why="unreadable: " + name)


class Key(unittest.TestCase):
    def test_18_key_matches_decide(self):
        f = Fixture(self)
        _, o = f.decide()
        p = run("key", "--sources", o["sources"], "--tree", TREE)
        self.assertEqual(p.returncode, 0)
        self.assertEqual(p.stdout.strip(), o["key"])


class Tags(unittest.TestCase):
    def tags(self, text, base):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        path = os.path.join(d.name, "tags.txt")
        with open(path, "w") as h:
            h.write(text)
        return run("tags", "--git-tags", path, "--base", base)

    def test_16_tags(self):
        base = "c" * 40
        p = self.tags("v0.3.0\nv0.4.1\nv0.6.10\nv0.6.9\nv1x\nv0.6.9-rc1\nfoo\n", base)
        self.assertEqual(p.returncode, 0)
        self.assertEqual(json.loads(p.stdout), ["v0.4.1", "v0.6.9", "v0.6.10", base])

    def test_16_bad_base(self):
        self.assertEqual(self.tags("v0.4.1\n", "main; rm").returncode, 2)
        self.assertEqual(self.tags("v0.4.1\n", "").returncode, 2)


class Args(unittest.TestCase):
    def test_rule_line_not_once(self):
        f = Fixture(self)
        with open(f.rule_file, "w") as h:
            h.write("pub const RULE: u32 = 9;\npub const RULE: u32 = 9;\n")
        self.assertEqual(f.decide()[0], 2)
        with open(f.rule_file, "w") as h:
            h.write("nothing here\n")
        self.assertEqual(f.decide()[0], 2)

    def test_bad_argument(self):
        self.assertEqual(run("decide", "--age-days", "x").returncode, 2)
        self.assertEqual(run("nonsense").returncode, 2)


if __name__ == "__main__":
    unittest.main()
