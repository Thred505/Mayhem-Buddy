#!/usr/bin/env python3
"""Tests for scripts/data-action.py, on fixtures written to temp dirs. Standard library only.

    python3 -I scripts/data-action-test.py
The classify cases run on scripts/testdata/data-action/, a real build's report folder.
"""

import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "data-action.py")
FIXTURES = os.path.join(HERE, "testdata", "data-action")
ACCEPTED = os.path.join(HERE, "data-accepted.txt")
PATH_OLD = "data/16.24-20261215-9ef25a21d7a7"
PATH_NEW = "data/16.24-20261217-aaaaaaaaaaaa"
TREE = "a" * 40
BUILT_FROM = "b" * 64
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
        self.record(BUILT_FROM)
        self.list_pack_file = None

    def record(self, value, patch=None, seq=None):
        doc = {"inputs": value}
        if patch is not None:
            doc["patch"] = patch
        if seq is not None:
            doc["aramhex_seq"] = seq
        save(os.path.join(self.data, "sources", "inputs.json"), doc)

    def list_pack(self, patch, seq):
        """data/starter.json as the list's last commit had it."""
        self.list_pack_file = os.path.join(self.root, "list-pack.json")
        save(self.list_pack_file, {"patch": patch, "aramhex_seq": seq})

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

    def decide(self, age=0, tree=TREE, stopped=None, force=False, inputs=BUILT_FROM, pack_age=0):
        args = ["decide", "--indexes", self.ix, "--data", self.data, "--rule-file", self.rule_file,
                "--age-days", str(age), "--tree", tree, "--inputs", inputs, "--pack-age-days", str(pack_age)]
        if self.list_pack_file:
            args += ["--list-pack", self.list_pack_file]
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

    def test_inputs_equal_nothing_moved(self):
        self.check(Fixture(self), False, False, "nothing moved")

    def test_inputs_changed_builds(self):
        o = self.check(Fixture(self), True, False, inputs="c" * 64)
        self.assertEqual(o["why"], "hand files or data code changed")

    def test_inputs_record_missing_builds(self):
        for value in ("", "B" * 64, "b" * 63, None, 7, ["b" * 64]):
            f = Fixture(self)
            f.record(value)
            o = self.check(f, True, False)
            self.assertEqual(o["why"], "no record of the hand files and data code", value)
        f = Fixture(self)
        os.remove(os.path.join(f.data, "sources", "inputs.json"))
        self.assertEqual(self.check(f, True, False)["why"], "no record of the hand files and data code")
        for text in ("[", "[]"):
            with open(os.path.join(f.data, "sources", "inputs.json"), "w", encoding="utf-8") as h:
                h.write(text)
            self.assertEqual(self.check(f, True, False)["why"], "no record of the hand files and data code", text)

    def test_inputs_join_the_sources(self):
        f = Fixture(self)
        f.aramhex(seq=28)
        o = self.check(f, True, False, inputs="c" * 64)
        self.assertEqual(o["why"], "AramHex 16.24 seq 27 -> 16.24 seq 28; hand files or data code changed")
        o = self.check(f, True, False, inputs="c" * 64, force=True)
        self.assertEqual(o["why"], "AramHex 16.24 seq 27 -> 16.24 seq 28; hand files or data code changed; asked")

    def test_stopped_key_holds_an_inputs_change(self):
        f = Fixture(self)
        _, first = f.decide(inputs="c" * 64)
        o = self.check(f, False, False, "stopped on these sources and this main", inputs="c" * 64,
                       stopped=first["key"])
        self.assertEqual(o["key"], first["key"])
        self.check(f, True, False, "hand files or data code changed", inputs="c" * 64, stopped=first["key"], force=True)

    def test_inputs_wait_behind_a_blocked_source(self):
        f = Fixture(self)
        f.aramhex(seq=28, bands=False)
        self.check(f, False, False, "has no rank bands yet", inputs="c" * 64)

    def quiet(self, f, **kw):
        """A quiet run: decide once for the key, then again stopped on it."""
        _, first = f.decide(**kw)
        code, out = f.decide(stopped=first["key"], **kw)
        self.assertEqual((code, out["build"]), (0, "false"), out)
        return out

    def test_the_list_behind_the_pack_builds(self):
        f = Fixture(self)
        f.record(BUILT_FROM, patch="16.24", seq=26)  # the list was built from seq 26; the pack is at 27
        self.check(f, True, why="play styles built from 16.24 seq 26 -> AramHex 16.24 seq 27")

    def test_a_record_without_a_seq_reads_as_the_pack_s(self):
        self.check(Fixture(self), False, why="nothing moved")  # today's record: {"inputs": …}

    def test_the_pack_alarm_needs_two_days_and_a_seq_with_bands(self):
        f = Fixture(self)
        f.aramhex(seq=28)
        out = self.quiet(f, pack_age=2)
        self.assertEqual((out["stale_pack"], out["stale"], out["alarm"]), ("true", "false", "false"))
        self.assertEqual(self.quiet(f, pack_age=1)["stale_pack"], "false")
        f.aramhex(seq=28, bands=False)
        _, out = f.decide(pack_age=5)
        self.assertEqual((out["stale_pack"], out["alarm"]), ("false", "false"), "no bands: nothing can build")
        f.aramhex(seq=28, mode="event")
        _, out = f.decide(pack_age=5)
        self.assertEqual((out["stale_pack"], out["alarm"]), ("false", "false"), "not normal: nothing can build")

    def test_the_pack_alarm_raises_the_alarm_while_waiting(self):
        f = Fixture(self)
        f.aramhex(seq=28)
        f.ddragon(["16.25.1"])
        self.check(f, False, True, "waiting for Data Dragon", pack_age=2)

    def test_the_pack_alarm_counts_an_unreadable_aramhex_only_after_seven_days(self):
        f = Fixture(self)
        os.remove(os.path.join(f.ix, "aramhex.json"))
        for age, want in ((2, "false"), (6, "false"), (7, "true")):
            _, out = f.decide(pack_age=age)
            self.assertEqual((out["stale_pack"], out["alarm"]), (want, want), f"pack {age} days old")

    def test_the_list_alarm_reads_the_list_s_seq(self):
        f = Fixture(self)
        f.record(BUILT_FROM, patch="16.24", seq=26)
        out = self.quiet(f, age=7)
        self.assertEqual((out["stale"], out["stale_pack"]), ("true", "false"))

    def test_a_record_without_a_seq_reads_the_pack_of_the_list_s_last_commit(self):
        # A tiers-only publish over today's record: the pack moved on, the list's commit still had seq 26.
        f = Fixture(self)
        f.list_pack("16.24", 26)
        self.check(f, True, why="play styles built from 16.24 seq 26 -> AramHex 16.24 seq 27")
        out = self.quiet(f, age=7)
        self.assertEqual((out["stale"], out["stale_pack"]), ("true", "false"))
        self.assertEqual(self.quiet(f, age=6)["stale"], "false")

    def test_the_record_s_seq_wins_over_the_list_s_last_commit(self):
        f = Fixture(self)
        f.record(BUILT_FROM, patch="16.24", seq=27)
        f.list_pack("16.24", 26)
        self.check(f, False, why="nothing moved")

    def test_a_list_pack_without_both_fields_reads_as_the_pack_s(self):
        for patch, seq in (("x", 26), ("16.24", None), ("16.24", -1)):
            f = Fixture(self)
            f.list_pack(patch, seq)
            self.check(f, False, why="nothing moved")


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
        self.assertEqual(json.loads(p.stdout), ["v0.6.9", "v0.6.10", base])

    def test_16_tags_the_newest_two(self):
        base = "d" * 40
        newest = lambda text: json.loads(self.tags(text, base).stdout)
        self.assertEqual(newest("v0.7.1\nv0.7.0\nv0.7.1\nv0.6.17\n"), ["v0.7.0", "v0.7.1", base])
        self.assertEqual(newest("v0.9.9\nv1.0.0\nv0.10.0\n"), ["v0.10.0", "v1.0.0", base])
        self.assertEqual(newest("v0.3.0\nv0.4.1\n"), ["v0.4.1", base])
        self.assertEqual(newest("v0.4.0\nv0.3.0\n"), [base])
        self.assertEqual(newest(""), [base])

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

    def test_bad_inputs_value_exits_2(self):
        for value in ("", "c" * 63, "C" * 64, "c" * 64 + "\n", "$(x)" + "c" * 60):
            code, _ = Fixture(self).decide(inputs=value)
            self.assertEqual(code, 2, value)


def load_module():
    sys.dont_write_bytecode = True  # no __pycache__ beside the scripts
    spec = importlib.util.spec_from_file_location("data_action", SCRIPT)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


LOCK = ('version = 4\n\n[[package]]\nname = "augur-data"\nversion = "{own}"\ndependencies = [\n "serde",\n]\n\n'
        '[[package]]\nname = "serde"\nversion = "{dep}"\n'
        'source = "registry+https://github.com/rust-lang/crates.io-index"\nchecksum = "{dep}"\n')
ROOT_TOML = ('[workspace]\nmembers = ["crates/augur-data"]\n\n'
             '[workspace.package]\nversion = "{own}"\nedition = "2024"\n\n'
             '[workspace.dependencies]\nimage = {{ version = "0.25", features = ["{feat}"] }}\n')
ROOT_PROFILES = ('[profile.release]\nlto = "thin"\n\n'
                 '# Debug and test builds: some crates optimised.\n'
                 '[profile.dev.package.egui]\nopt-level = {dev}\n'
                 '[profile.test]\nopt-level = {test}\n')


class Inputs(unittest.TestCase):
    """inputs: a sha256 over git's entries for INPUTS at HEAD, Cargo.lock's crates from outside the repo and the
    root Cargo.toml but its version line, its dev and test profiles and its comments."""

    FILES = {"crates/augur-data/src/main.rs": "fn main() {}\n", "crates/augur-data/Cargo.toml": "[package]\n",
             "crates/augur-data/tests/t.rs": "\n", "crates/augur-data/testdata/x.json": "{}\n",
             "crates/augur-core/src/lib.rs": "pub mod styles;\n", "crates/augur-core/Cargo.toml": "[package]\n",
             "crates/augur-core/certs/root.pem": "pem\n", "crates/augur-core/tests/t.rs": "\n",
             "crates/augur-ui/src/lib.rs": "pub mod note_fit;\n", "crates/augur-ui/Cargo.toml": "[package]\n",
             "crates/augur-ui/fonts/f.ttf": "ttf\n", "crates/augur-ui/tests/t.rs": "\n",
             "crates/augur/src/main.rs": "fn main() {}\n",
             "data/styles.edits.json": "{}\n", "data/tags.edits.json": "{}\n", "data/sources/card-text.json": "{}\n",
             "data/styles.json": "{}\n", "data/sources/aramkit.json": "{}\n", "data/sources/inputs.json": "{}\n",
             "Cargo.lock": LOCK.format(own="0.7.3", dep="1.0.0"),
             "Cargo.toml": ROOT_TOML.format(own="0.7.3", feat="png"),
             "scripts/x.sh": "echo\n", "README.md": "r\n"}

    def repo(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        r = tmp.name
        for path, text in self.FILES.items():
            self.write(r, path, text)
        self.git(r, "init", "-q")
        self.commit(r)
        return r

    def write(self, r, path, text, mode="w"):
        os.makedirs(os.path.dirname(os.path.join(r, path)), exist_ok=True)
        with open(os.path.join(r, path), mode, encoding="utf-8") as f:
            f.write(text)

    def git(self, r, *args):
        subprocess.run(["git", "-C", r, "-c", "user.name=t", "-c", "user.email=t@example.com",
                        "-c", "commit.gpgsign=false", *args], check=True, capture_output=True)

    def commit(self, r):
        self.git(r, "add", "-A")
        self.git(r, "commit", "-qm", "x", "--allow-empty")

    def now(self, r):
        p = run("inputs", "--repo", r)
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertRegex(p.stdout, r"^[0-9a-f]{64}\n$")
        return p.stdout.strip()

    def edit(self, r, path):
        self.write(r, path, "x\n", "a")
        self.commit(r)

    def test_each_input_moves_them(self):
        r = self.repo()
        for path in ("data/styles.edits.json", "data/tags.edits.json", "data/sources/card-text.json",
                     "crates/augur-data/src/main.rs", "crates/augur-data/Cargo.toml",
                     "crates/augur-core/src/lib.rs", "crates/augur-core/Cargo.toml",
                     "crates/augur-ui/src/lib.rs", "crates/augur-ui/Cargo.toml", "crates/augur-ui/fonts/f.ttf"):
            before = self.now(r)
            self.edit(r, path)
            self.assertNotEqual(self.now(r), before, path)

    def test_the_rest_moves_nothing(self):
        r = self.repo()
        before = self.now(r)
        for path in ("crates/augur-data/tests/t.rs", "crates/augur-data/testdata/x.json",
                     "crates/augur-core/certs/root.pem", "crates/augur-core/tests/t.rs", "crates/augur-ui/tests/t.rs",
                     "crates/augur/src/main.rs", "data/styles.json", "data/sources/aramkit.json",
                     "data/sources/inputs.json", "scripts/x.sh", "README.md"):
            self.edit(r, path)
            self.assertEqual(self.now(r), before, path)

    def test_cargo_lock_counts_only_crates_from_outside(self):
        r = self.repo()
        before = self.now(r)
        self.write(r, "Cargo.lock", LOCK.format(own="0.7.4", dep="1.0.0"))
        self.commit(r)
        self.assertEqual(self.now(r), before, "our own crate's version line")
        self.write(r, "Cargo.lock", LOCK.format(own="0.7.4", dep="1.0.1"))
        self.commit(r)
        self.assertNotEqual(self.now(r), before, "a dependency's version")

    def test_the_root_manifest_counts_but_not_its_version(self):
        r = self.repo()
        before = self.now(r)
        self.write(r, "Cargo.toml", ROOT_TOML.format(own="0.7.4", feat="png"))
        self.commit(r)
        self.assertEqual(self.now(r), before, "the workspace version line")
        self.write(r, "Cargo.toml", ROOT_TOML.format(own="0.7.4", feat="jpeg"))
        self.commit(r)
        self.assertNotEqual(self.now(r), before, "a workspace dependency's features")

    def test_dev_and_test_profiles_and_comments_are_not_inputs(self):
        r = self.repo()
        base = ROOT_TOML.format(own="0.7.3", feat="png")
        self.write(r, "Cargo.toml", base + ROOT_PROFILES.format(dev=1, test=0))
        self.commit(r)
        before = self.now(r)
        for text in (ROOT_PROFILES.format(dev=2, test=0), ROOT_PROFILES.format(dev=1, test=1),
                     ROOT_PROFILES.format(dev=1, test=0).replace("some crates", "these crates") + "\n\n# more\n",
                     ROOT_PROFILES.format(dev=1, test=0) + "[profile.dev]\ndebug = 1\n"
                     "[profile.dev.build-override] # build scripts\nopt-level = 3\n"):
            with self.subTest(text=text):
                self.write(r, "Cargo.toml", base + text)
                self.commit(r)
                self.assertEqual(self.now(r), before)
        self.write(r, "Cargo.toml", base + ROOT_PROFILES.format(dev=1, test=0).replace('"thin"', '"fat"'))
        self.commit(r)
        self.assertNotEqual(self.now(r), before, "[profile.release] counts")
        self.write(r, "Cargo.toml", base + ROOT_PROFILES.format(dev=1, test=0) + "[profile.bench]\ndebug = 1\n")
        self.commit(r)
        self.assertNotEqual(self.now(r), before, "every other table counts")
        indented = '  [profile.release.package.x]\nopt-level = 2\n'
        self.write(r, "Cargo.toml", base + ROOT_PROFILES.format(dev=1, test=0) + indented)
        self.commit(r)
        self.assertNotEqual(self.now(r), before, "an indented header ends a dev or test table too")

    def test_the_commit_not_the_working_tree(self):
        r = self.repo()
        before = self.now(r)
        self.write(r, "data/styles.edits.json", "uncommitted\n", "a")
        self.write(r, "Cargo.lock", LOCK.format(own="0.7.3", dep="9.9.9"))
        self.assertEqual(self.now(r), before)

    def test_a_new_input_file_moves_them(self):
        r = self.repo()
        before = self.now(r)
        self.write(r, "crates/augur-ui/src/new.rs", "\n")
        self.commit(r)
        self.assertNotEqual(self.now(r), before)

    def test_write_makes_the_record_decide_reads(self):
        r = self.repo()
        out = os.path.join(r, "rec.json")
        p = run("inputs", "--repo", r, "--write", out)
        self.assertEqual((p.returncode, p.stdout), (0, ""), p.stderr)
        with open(out, encoding="utf-8") as f:
            self.assertEqual(f.read(), json.dumps({"inputs": self.now(r)}) + "\n")

    def test_the_tree_key_leaves_out_the_pack_files(self):
        r = self.repo()
        for name in ("data/starter.json", "data/tags.auto.json"):
            self.write(r, name, "1\n")
        self.commit(r)
        tree = lambda: run("tree", "--repo", r).stdout.strip()
        k = tree()
        self.assertRegex(k, r"^[0-9a-f]{64}$")
        self.write(r, "data/starter.json", "2\n")
        self.write(r, "data/tags.auto.json", "2\n")
        self.commit(r)
        self.assertEqual(tree(), k, "a tiers-only commit keeps the key")
        self.write(r, "data/styles.json", "2\n")
        self.commit(r)
        self.assertNotEqual(tree(), k)

    def test_the_tree_key_without_a_repo_exits_2(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.assertEqual(run("tree", "--repo", tmp.name).returncode, 2)

    def test_the_inputs_record_names_the_pack_it_was_built_with(self):
        r = self.repo()
        starter, out = os.path.join(r, "s.json"), os.path.join(r, "rec.json")
        save(starter, {"patch": "16.24", "aramhex_seq": 29})
        self.assertEqual(run("inputs", "--repo", r, "--write", out, "--pack", starter).returncode, 0)
        with open(out, encoding="utf-8") as h:
            rec = json.load(h)
        self.assertEqual((sorted(rec), rec["patch"], rec["aramhex_seq"]),
                         (["aramhex_seq", "inputs", "patch"], "16.24", 29))
        save(starter, {"patch": "x", "aramhex_seq": 29})
        self.assertEqual(run("inputs", "--repo", r, "--write", out, "--pack", starter).returncode, 2, "a bad patch")
        save(starter, {"patch": "16.24", "aramhex_seq": True})
        self.assertEqual(run("inputs", "--repo", r, "--write", out, "--pack", starter).returncode, 2, "a bad seq")
        os.remove(starter)
        self.assertEqual(run("inputs", "--repo", r, "--write", out, "--pack", starter).returncode, 2, "no pack")

    def test_what_it_cannot_read_exits_2(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.assertEqual(run("inputs", "--repo", tmp.name).returncode, 2, "not a repo")
        r = self.repo()
        self.git(r, "rm", "-q", "Cargo.lock")
        self.commit(r)
        self.assertEqual(run("inputs", "--repo", r).returncode, 2, "no Cargo.lock")
        r = self.repo()
        self.git(r, "rm", "-q", "Cargo.toml")
        self.commit(r)
        self.assertEqual(run("inputs", "--repo", r).returncode, 2, "no root Cargo.toml")
        p = subprocess.run([sys.executable, "-I", SCRIPT, "inputs", "--repo", r], capture_output=True, text=True,
                           env={"PATH": tmp.name})
        self.assertEqual(p.returncode, 2, "no git on the path")
        r = self.repo()
        self.git(r, "rm", "-rq", "crates", "data")
        self.commit(r)
        self.assertEqual(run("inputs", "--repo", r).returncode, 2, "no input at all")


class InputSet(unittest.TestCase):
    """INPUTS against this repo: every crate augur-data builds on counts, every hand file counts, and nothing
    the build writes does, so a publish (data/ only, hand files unchanged) can't move them."""

    ROOT = os.path.dirname(HERE)
    # Folders of those crates that shape no data: tests, test data, and augur-core's certs (the game client's
    # local TLS root, which only the app reads). A new folder fails the test until it is sorted here or in INPUTS.
    NOT_INPUTS = {"crates/augur-core/certs", "crates/augur-core/tests", "crates/augur-data/testdata",
                  "crates/augur-data/tests", "crates/augur-ui/tests"}

    def tracked(self, path):
        p = subprocess.run(["git", "-C", self.ROOT, "ls-tree", "--name-only", "HEAD", path],
                           capture_output=True, text=True, check=True)
        return p.stdout.split()

    def toml(self, *parts):
        import tomllib
        with open(os.path.join(self.ROOT, *parts), "rb") as f:
            return tomllib.load(f)

    def crates(self):
        """augur-data and every crate it reaches through path dependencies, as repo paths."""
        ws = self.toml("Cargo.toml")["workspace"]["dependencies"]
        seen, todo = set(), ["crates/augur-data"]
        while todo:
            c = todo.pop()
            if c in seen:
                continue
            seen.add(c)
            doc = self.toml(c, "Cargo.toml")
            tables = [doc.get("dependencies", {})] + [t.get("dependencies", {}) for t in doc.get("target", {}).values()]
            for deps in tables:
                for name, spec in deps.items():
                    at = os.path.join(self.ROOT, c)
                    if isinstance(spec, dict) and spec.get("workspace") is True:
                        spec, at = ws.get(name, {}), self.ROOT
                    if isinstance(spec, dict) and "path" in spec:
                        p = os.path.relpath(os.path.normpath(os.path.join(at, spec["path"])), self.ROOT)
                        todo.append(p.replace(os.sep, "/"))
        return seen

    def test_every_crate_augur_data_builds_on_counts(self):
        seen = self.crates()
        self.assertEqual(seen, {"crates/augur-core", "crates/augur-data", "crates/augur-ui"})
        inputs = set(load_module().INPUTS)
        for c in sorted(seen):
            for entry in self.tracked(c + "/"):
                if entry not in self.NOT_INPUTS:
                    self.assertIn(entry, inputs)

    def test_the_hand_files_are_the_only_data_inputs(self):
        with open(os.path.join(HERE, "data-guards.sh"), encoding="utf-8") as f:
            m = re.search(r"^HAND_FILES=\(([^)]*)\)$", f.read(), re.M)
        hand = {"data/" + h for h in m.group(1).split()}
        self.assertEqual(len(hand), 3)
        self.assertEqual({p for p in load_module().INPUTS if p.startswith("data/")}, hand)

    def test_every_input_is_in_the_repo(self):
        for p in load_module().INPUTS:
            self.assertTrue(self.tracked(p), p)


def word(*parts):
    """A word the repo's commit scan refuses, put together here so this file doesn't hold it."""
    return "".join(parts)


# What the build-and-check script writes only once the build exited 0.
POST_BUILD = ("guards.txt", "guards.exit", "summary.txt", "summary.exit", "coverage.txt", "coverage.exit", "uniq.txt",
              "uniq.exit", "renames.txt", "renames.exit", "diff.txt", "diff.exit", "tests.txt", "tests.exit",
              "same-after-tests.txt", "same-as-before.txt", "message.txt", "sources.txt", "after")
OUTPUTS = ("verdict.txt", "transient.txt", "reasons.txt", "accept-keys.txt", "report.md", "body.txt", "notice.md")
DATA_PATH = "data/16.24-20261215-9ef25a21d7a7"
SOURCES_LINE = ("dd 16.24.1 | cd 16.24.8469498+branch.releases-16-24.content.release | aramhex 16.24 seq 27"
                f" | aramkit {DATA_PATH} | rule 9")
STAGES = ("Data Dragon and CommunityDragon versions…",
          "Patch 16.24: Data Dragon 16.24.1, CommunityDragon's 16.24 folder.",
          "CommunityDragon augment and champion lists…", "AramHex stats…")
FENCED = re.compile(r"^```text\n(.*?)^```$", re.S | re.M)
SKIP_AUTO = "skip_auto: no auto entry is called auto-x any more"  # one of the two 12-25 rows


class Run:
    """classify's exit code, printed values and the files it wrote."""

    def __init__(self, p, folder):
        self.code, self.out, self.stderr, self.files = p.returncode, parse(p.stdout), p.stderr, {}
        for name in OUTPUTS:
            path = os.path.join(folder, name)
            if os.path.exists(path):
                with open(path, encoding="utf-8") as h:
                    self.files[name] = h.read()

    def file(self, name):
        return self.files.get(name, "")

    def verdict(self):
        return self.file("verdict.txt").strip()

    def transient(self):
        return self.file("transient.txt").strip()

    def quoted(self, name="report.md"):
        return "\n".join(FENCED.findall(self.file(name)))


class Report:
    """A copy of the fixture report folder in a temp dir, to change one thing in."""

    def __init__(self, test):
        tmp = tempfile.TemporaryDirectory()
        test.addCleanup(tmp.cleanup)
        self.tmp = tmp.name
        self.dir = os.path.join(tmp.name, "report")
        shutil.copytree(FIXTURES, self.dir)
        self.accepted = ACCEPTED

    def path(self, name):
        return os.path.join(self.dir, name)

    def read(self, name):
        with open(self.path(name), encoding="utf-8") as h:
            return h.read()

    def write(self, name, text):
        with open(self.path(name), "w", encoding="utf-8") as h:
            h.write(text)

    def append(self, name, *lines):
        self.write(name, self.read(name) + "".join(line + "\n" for line in lines))

    def replace(self, name, old, new):
        text = self.read(name)
        assert old in text, old
        self.write(name, text.replace(old, new))

    def remove(self, name):
        path = self.path(name)
        shutil.rmtree(path) if os.path.isdir(path) else os.remove(path)

    def fail_build(self, *lines, code=1):
        """What the build-and-check script leaves when the build exits non-zero: no check ran."""
        self.write("build.txt", "".join(line + "\n" for line in STAGES + lines))
        self.write("build.exit", f"{code}\n")
        for name in POST_BUILD:
            self.remove(name)

    def accept(self, *keys, crlf=False):
        with open(ACCEPTED, encoding="utf-8") as h:
            text = h.read() + "".join(k + "\n" for k in keys)
        self.accepted = os.path.join(self.tmp, "accepted.txt")
        with open(self.accepted, "w", encoding="utf-8", newline="") as h:
            h.write(text.replace("\n", "\r\n") if crlf else text)

    def digest(self, where, **kw):
        path = self.path(f"{where}/sources/aramkit.json")
        with open(path, encoding="utf-8") as h:
            d = json.load(h)
        d.update(kw)
        with open(path, "w", encoding="utf-8") as h:
            json.dump(d, h)

    def classify(self):
        return Run(run("classify", self.dir, self.accepted), self.dir)


class Classify(unittest.TestCase):
    def stops(self, r, *want, transient="false"):
        res = r.classify()
        self.assertEqual((res.code, res.verdict(), res.out.get("verdict")), (1, "stop", "stop"),
                         res.file("report.md") + res.stderr)
        self.assertEqual((res.transient(), res.out.get("transient")), (transient, transient), res.file("report.md"))
        for w in want:
            self.assertIn(w, res.quoted())
        return res

    def publishes(self, r):
        res = r.classify()
        self.assertEqual((res.code, res.verdict(), res.out.get("verdict")), (0, "publish", "publish"),
                         res.file("report.md") + res.stderr)
        self.assertEqual((res.transient(), res.out.get("transient")), ("false", "false"))
        return res

    def test_classify_01_the_rehearsal_publishes(self):
        res = self.publishes(Report(self))
        body = res.file("body.txt")
        lines = body.splitlines()
        self.assertEqual(lines[0], "Data: refresh for patch 16.24 (AramHex seq 27)")
        self.assertIn("styles v15, reasons v11", lines[1:4])
        head, _, listed = body.partition("\nListed:\n")
        for want in (SOURCES_LINE, "Destiny: 165 champions; AramMeta's pick shows for 136",
                     "AramMeta 6213ca62c25960210246437921148ee3a8a1255f, patch 16.24", "ARAMKit set: " + DATA_PATH,
                     "Tier spread: S 8.4%"):
            self.assertIn(want, head)
        self.assertNotIn("https://", body)  # the commit text names sources; it links to none
        count = lambda pattern: len(re.findall(pattern, listed, re.M))
        self.assertEqual(count(r"^  review: archmage-loop: .+ \(.+\)$"), 23)
        self.assertEqual(count(r"^  auto-\S+: \".+\" doesn't fit a card's note; named \".+\"$"), 2)
        self.assertEqual(count(r"^  style \S+: .+ is never offered .+, a support card$"), 17)
        self.assertEqual(count(r"^  Tier gate, letter from fewer games: "), 3)
        self.assertEqual(count(r"^  SHARED .+ \[kept\] "), 21)
        self.assertEqual(count(r"^  NEVER "), 36)
        self.assertEqual(count(r" -> "), 0)  # no other name changes in the fixture
        for accepted in ("Yasuo", "skip_auto", "auto-corki", "Surge Field"):
            self.assertNotIn(accepted, body)
        self.assertEqual(res.out["notice"], "false")
        self.assertNotIn("notice.md", res.files)
        self.assertEqual((res.file("reasons.txt"), res.file("accept-keys.txt")), ("", ""))
        self.assertIn(SOURCES_LINE, res.quoted())
        self.assertIn("ARAMKit rule 8 -> 9", res.quoted())

    def test_classify_01_every_build_line_has_a_row(self):
        r = Report(self)
        r.accepted = os.path.join(r.tmp, "none.txt")
        with open(r.accepted, "w", encoding="utf-8") as h:
            h.write("# nothing accepted\n")
        res = self.stops(r)
        with open(ACCEPTED, encoding="utf-8") as h:
            listed = {x.strip() for x in h if x.strip() and not x.lstrip().startswith("#")}
        # The list holds the fixture build's keys and the keys later builds were read and accepted for.
        need = res.file("accept-keys.txt").splitlines()
        self.assertEqual(len(need), 11)
        self.assertEqual(sorted(k for k in need if k not in listed), [])
        unknown = load_module().BUILD_ROWS[-1][0]
        self.assertNotIn(unknown, res.file("reasons.txt"))

    def test_classify_01_unchanged_and_a_starter_only_change(self):
        r = Report(self)
        r.write("same-as-before.txt", "same\n")
        res = r.classify()
        self.assertEqual((res.code, res.verdict(), res.transient(), res.out["verdict"]),
                         (0, "unchanged", "false", "unchanged"))
        r.write("same-as-before.txt", "changed\n")
        shutil.copy(r.path("before/sources/aramkit.json"), r.path("after/sources/aramkit.json"))
        self.publishes(r)

    def test_classify_02_download_errors(self):
        url = "https://ddragon.leagueoflegends.com/api/versions.json"
        bin_url = "https://raw.communitydragon.org/16.24/game/data/characters/ahri/ahri.bin.json"
        for line, transient in (
            (f"error: {url}: http status: 503", "true"),
            (f"error: {url}: http status: 429", "true"),
            (f"error: {url}: http status: 408", "true"),
            (f"error: {url}: http status: 404", "false"),
            (f"error: {url}: 2000000 bytes, over the 1048576-byte cap", "false"),
            (f"error: {url}: io: larger than request limit", "false"),
            (f"error: {url}: timeout: global", "true"),
            (f"error: {url}: io: Connection reset by peer (os error 104)", "true"),
            (f"error: {url}: not asked, past the time limit", "true"),
            ('error: arammayhem combos.json: the license is now "https://example.org/other"; check its terms before '
             "using it", "false"),
            ("error: ARAMKit champion 103: https://example.org/data/103.json: http status: 403 (what was read is "
             "saved in data/sources/aramkit.json, so a build in this folder resumes from it; a Data workflow run "
             "reads the set again from the start)", "false"),
            ("error: https://data.aramkit.com/data/16.24-20261215-9ef25a21d7a7/stats/all/champion-details/3.json: "
             "not found, nor 19 more of the set's 173 champion files; ARAMKit may still be uploading it, so the "
             "digest isn't saved", "true"),
            (f"error: CommunityDragon champion file for Ahri: {bin_url}: http status: 403; stopping (only a missing "
             "file is skipped)", "false"),
            (f"error: CommunityDragon champion file for Ahri: {bin_url}: http status: 503; stopping (only a missing "
             "file is skipped)", "true"),
            ("error: CommunityDragon champion files: only 0 of 173 read with spell tags (173 with no tags on Q, W, E or "
             "R; a renamed field?); stopping", "false"),
            ("error: Data Dragon's item.json: 14 Howling Abyss items give ability power and 30 give attack damage, "
             "under 15 for one of them; a stat may have been renamed", "false"),
            ("error: arammeta: https://example.org/refs: http status: 404; arammeta: "
             "https://example.org/tier-list.json: http status: 503 (pinned with --arammeta-commit, so the build stops)",
             "true"),
            (f"error: {url}: http status: 429 (retry after 30 s)", "true"),
            (f"error: {url}: the body ends early (EOF while parsing a value at line 1 column 0)", "true"),
            ("error: https://raw.githubusercontent.com/czgreat/aramhex-data/data-v28/patches/16.24/normal/bands/total/"
             "hero_augments.json: AramHex hero_augments.json: SHA-256 mismatch (got 00ff)", "true"),
            ("error: AramHex hero_augments.json: SHA-256 mismatch (got 00ff)", "false"),
        ):
            with self.subTest(line=line):
                r = Report(self)
                r.fail_build(line)
                self.stops(r, "the build stopped", line[:40], transient=transient)
        r = Report(self)
        r.fail_build(f"  {url}: http status: 503; trying again in 5 s",
                     "error: ARAMKit data/16.24-20261212-e5df6e1fdb40: strong pairs for 45 champions, down from 105. "
                     "Its format may have changed, so the digest isn't saved. If ARAMKit really has this little, "
                     "delete data/sources/aramkit.json and build again to take it")
        self.stops(r, "strong pairs for 45 champions", transient="false")

    def test_classify_03_keyed_unless_every_reason_is_transient(self):
        r = Report(self)
        r.fail_build("error: AramHex hero_augments.json: champion 1, augment 2 has a win rate of 1.5 (3 wins in 2 "
                     "games); not taking it")
        self.stops(r, "has a win rate of", transient="false")
        gone = ("reasons: Ahri: no spell tags (https://example.org/ahri.bin.json: http status: 404); only hand lines "
                "for it")
        r = Report(self)
        r.append("build.txt", gone)
        res = self.publishes(r)
        self.assertEqual(res.out["notice"], "true")
        self.assertIn(gone, res.quoted("notice.md"))
        r = Report(self)
        r.append("build.txt", gone)
        r.append("coverage.txt", "  SHARED Lucian [NEW] auto-lucian-vulnerability-big-shot ~ lucian-crit-culling: "
                                 "Vulnerability, Big Shot")
        self.stops(r, "auto-lucian-vulnerability-big-shot", transient="false")
        r = Report(self)
        r.append("build.txt", "reasons: Ahri: no spell tags (its file has none on Q, W, E or R); only hand lines for it")
        res = self.stops(r, "a champion without spell tags (build.txt)", "its file has none on Q, W, E or R",
                         transient="false")
        self.assertEqual(res.file("accept-keys.txt"), "")  # a stop no key can accept
        r = Report(self)
        r.fail_build("Spell pairs: 99", "error: https://example.org/x.json: http status: 503")
        self.stops(r, "Spell pairs: 99", transient="false")
        r = Report(self)
        r.fail_build("error: https://example.org/x.json: http status: 503")
        r.write("sources-after.txt", SOURCES_LINE.replace("seq 27", "seq 28") + "\n")
        self.stops(r, "a source moved during the build", transient="true")

    def test_classify_04_a_crash_and_odd_exits(self):
        r = Report(self)
        r.fail_build("Augment text (about 45 MB)…", "thread 'main' panicked at crates/augur-data/src/chains.rs:303:10:",
                     "members are known augments",
                     "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace", code=101)
        res = self.stops(r, "the build crashed (exit 101):\n  thread 'main' panicked at "
                            "crates/augur-data/src/chains.rs:303:10: members are known augments\n", transient="false")
        self.assertEqual(res.file("accept-keys.txt"), "")
        r = Report(self)
        r.append("build.txt", "thread 'worker' panicked at crates/augur-data/src/bins.rs:9:5:", "index out of bounds")
        res = self.stops(r, "a Rust panic in a build that exited 0", "index out of bounds")
        self.assertEqual(res.file("accept-keys.txt"), "")
        r = Report(self)
        r.fail_build("AramHex stats…", code=1)
        self.stops(r, "no error line", transient="false")
        r = Report(self)
        r.append("build.txt", "error: x")
        self.stops(r, "error: x")
        r = Report(self)
        r.remove("build.exit")
        self.stops(r, "build.exit")

    def test_classify_05_card_text(self):
        r = Report(self)
        r.replace("build.txt", "Card text: every hand style's cards read as confirmed (62 styles).\n",
                  "Card text changed: bowling (Slap Around: no text); its tip is held\n"
                  "Re-read those cards: see target/card-text.md (not committed).\n")
        self.assertEqual(self.stops(r, "Card text changed: bowling").file("accept-keys.txt"), "")

    def test_classify_06_a_ninth_skip_auto(self):
        r = Report(self)
        line = "skip_auto: no auto entry is called auto-ahri-x-y any more"
        r.append("build.txt", line)
        self.assertEqual(self.stops(r, "auto-ahri-x-y").file("accept-keys.txt"), line + "\n")

    def test_classify_07_yasuo_at_other_numbers(self):
        r = Report(self)
        r.replace("build.txt", "(+1.0) over B. F. Sword (+0.3)", "(+1.4) over B. F. Sword (+0.2)")
        self.publishes(r)

    def test_classify_08_start_churn(self):
        r = Report(self)
        r.replace("build.txt", "changed for 0 of 173", "changed for 60 of 173")
        key = f"start-churn {DATA_PATH} rule 9"
        self.assertEqual(self.stops(r, key).file("accept-keys.txt"), key + "\n")
        r.accept(key)
        self.publishes(r)
        r = Report(self)
        r.replace("build.txt", "changed for 0 of 173", "changed for 50 of 173")
        self.publishes(r)
        r = Report(self)
        r.replace("build.txt", "changed for 0 of 173", "changed for 60 of 173")
        r.digest("after", data_path=None)
        res = self.stops(r, "the new ARAMKit data set couldn't be read")
        self.assertEqual(res.file("accept-keys.txt"), "")
        self.assertNotIn("start-churn", res.file("report.md"))

    def test_classify_09_shared_rows(self):
        key = "shared auto-x ~ hand-y: A, B"
        r = Report(self)
        r.append("coverage.txt", "  SHARED X [NEW] auto-x ~ hand-y: A, B")
        self.assertEqual(self.stops(r, key).file("accept-keys.txt"), key + "\n")
        r.accept(key)
        self.publishes(r)
        r = Report(self)
        r.append("coverage.txt", "  SHARED X [CHANGED] auto-x ~ hand-y: A, B")
        self.stops(r, key)
        r = Report(self)
        r.append("coverage.txt", "  SHARED X [kept] auto-x ~ hand-y: A, B")
        self.assertIn("\n  SHARED X [kept] auto-x ~ hand-y: A, B\n", self.publishes(r).file("body.txt"))

    def test_classify_10_coverage_uniq_renames(self):
        r = Report(self)
        r.replace("coverage.txt", "overlaps (must be 0): 0\n", "overlaps (must be 0): 1\n  OVERLAP Ahri: a x b\n")
        self.stops(r, "OVERLAP Ahri: a x b")
        r = Report(self)
        r.replace("coverage.txt", "by hand): 0\n", "by hand): 1\n  INVISIBLE Hwei: pocket-slayer\n")
        self.stops(r, "INVISIBLE Hwei: pocket-slayer")
        r = Report(self)
        r.replace("uniq.txt", "60 ✦", "INSIDE GENERIC champion 136: auto-aurora-x sits inside speed-is-damage\n60 ✦")
        self.stops(r, "INSIDE GENERIC champion 136")
        r = Report(self)
        r.replace("uniq.txt", "60 ✦", "SAME CORE champion 1: a and b share core [2]\n60 ✦")
        self.stops(r, "SAME CORE champion 1")
        r = Report(self)
        r.replace("uniq.txt", ": 0 finding(s)", ": 1 finding(s)")
        self.stops(r, "1 finding(s)")
        r = Report(self)
        r.replace("renames.txt", "LONE RENAMED (must be none): none\n", "LONE RENAMED (must be none): ['auto-x']\n")
        self.stops(r, "LONE RENAMED (must be none): ['auto-x']")
        r = Report(self)
        r.replace("renames.txt", "LONE RENAMED (must be none): none\n", "")
        self.stops(r, "LONE RENAMED (must be none): none")
        r = Report(self)
        r.replace("renames.txt", "OTHER NAME CHANGES (a merge, a renamed card): 0\n",
                  "OTHER NAME CHANGES (a merge, a renamed card): 1\n  Ahri: auto-ahri-a-b: A chain -> B chain\n")
        self.assertIn("\n  Ahri: auto-ahri-a-b: A chain -> B chain\n", self.publishes(r).file("body.txt"))
        r = Report(self)
        r.replace("diff.txt", "AUGMENTS added: none", "AUGMENTS added: [(9001, 'New Card')]")
        self.assertIn("AUGMENTS added: [(9001, 'New Card')]", self.publishes(r).file("body.txt"))

    def test_classify_11_guards(self):
        for line, kind in (
            ("FAIL 4 no deletion: gone: icons.bin", "stop"),
            ("WARN 12 change share: 261 of 533 list entries changed (over 40%)", "list"),
            ("WARN 2 size: styles.json is 600000 bytes, over 524288: Augur older than 0.6.0 keeps its old data",
             "stop"),
            ("WARN 7 counts: styles.json champions with an AramMeta Destiny item fell from 136 to 90 (more than 25%)",
             "notice"),
            ("WARN 7 counts: styles.json trap augments fell from 27 to 19 (more than 25%)", "notice"),
            ("FAIL 7 counts: styles.json trap augments fell from 27 to 0 (arammayhem's trap label moved, or its combos "
             "file read empty)", "stop"),
            ("WARN 3 version: styles.json v14 -> v16 is more than one up", "stop"),
            ("WARN 14 held tips: hand styles shipping their card names, not their tip: bowling", "stop"),
            ("WARN 99 something new", "stop"),
            ("Stopped: the other checks compare the same files.", "stop"),
        ):
            with self.subTest(line=line):
                r = Report(self)
                r.append("guards.txt", line)
                if kind == "stop":
                    self.stops(r, line)
                    continue
                res = self.publishes(r)
                self.assertIn(line, res.file("body.txt"))
                self.assertEqual(res.out["notice"], "true" if kind == "notice" else "false")
                if kind == "notice":
                    self.assertIn(line, res.quoted("notice.md"))
        r = Report(self)
        r.write("guards.exit", "1\n")
        self.stops(r, "the guards exited 1")

    def test_classify_12_review_notices(self):
        for line in (
            "review: arammeta: its file is for patch 16.23, the build's is 16.24; Destiny shows AramHex's item alone",
            "review: item transform: Manamune (3004) turns into Muramana (3042) on the Abyss, and the app's table "
            "(augur_core::builds::TRANSFORMS) doesn't have it: owning Muramana asks for Manamune again until an app "
            "release adds it",
        ):
            with self.subTest(line=line):
                r = Report(self)
                r.append("build.txt", line)
                res = self.publishes(r)
                self.assertEqual(res.out["notice"], "true")
                self.assertIn(line, res.quoted("notice.md"))
                self.assertIn(line, res.file("body.txt"))

    def test_classify_12b_arammeta_unread_on_the_network_holds_a_day(self):
        refs = "https://github.com/Lanternko/arammeta.git/info/refs?service=git-upload-pack"
        tier = ("https://raw.githubusercontent.com/Lanternko/arammeta/6213ca62c25960210246437921148ee3a8a1255f/docs/api/"
                "tier-list.json")
        for err in (f"{refs}: http status: 503", f"{refs}: http status: 429 (retry after 30 s)",
                    f"{refs}: timeout: global",
                    f"{tier}: the body ends early (EOF while parsing an object at line 9 column 0)"):
            with self.subTest(err=err):
                r = Report(self)
                r.append("build.txt", f"review: arammeta: {err}; Destiny shows AramHex's item alone")
                res = self.stops(r, "AramMeta unread", err[:40], transient="true")
                self.assertEqual(res.file("accept-keys.txt"), "")
        for err in (f"{tier}: http status: 404", "AramMeta's ref list names no main commit",
                    "its file is for patch 16.23, the build's is 16.24"):
            with self.subTest(err=err):
                r = Report(self)
                r.append("build.txt", f"review: arammeta: {err}; Destiny shows AramHex's item alone")
                self.assertEqual(self.publishes(r).out["notice"], "true")

    def test_classify_12c_a_champion_aramkit_has_no_file_for_publishes_with_a_notice(self):
        for line in (
            "ARAMKit has no file for Annie (1) in data/16.24-20261215-9ef25a21d7a7; its ARAMKit data is kept from the "
            "last set",
            "ARAMKit has no file for Annie (1) in data/16.24-20261215-9ef25a21d7a7; it has no ARAMKit data",
            "ARAMKit champion 1 asked again: https://data.aramkit.com/data/16.24-20261215-9ef25a21d7a7/stats/all/"
            "champion-details/1.json: timeout: global; it stays missing",
        ):
            with self.subTest(line=line):
                r = Report(self)
                r.append("build.txt", line)
                res = self.publishes(r)
                self.assertEqual(res.out["notice"], "true")
                self.assertIn(line, res.quoted("notice.md"))
        r = Report(self)
        r.append("build.txt", "ARAMKit has no file for Annie (1) in data/16.24-x")
        self.stops(r, load_module().BUILD_ROWS[-1][0], transient="false")

    def test_classify_13_summary(self):
        r = Report(self)
        r.replace("summary.txt", "  ad: 49 / 1035 -> 49 / 1035", "  ad: 49 / 1035 -> 30 / 600")
        res = self.publishes(r)
        self.assertEqual(res.out["notice"], "true")
        self.assertIn("ad: 49 / 1035 -> 30 / 600", res.quoted("notice.md"))
        r = Report(self)
        r.replace("summary.txt", "  ad: 49 / 1035 -> 49 / 1035", "  ad: 49 / 1035 -> 49 / 150")
        self.assertIn("ad: 49 / 1035 -> 49 / 150", self.publishes(r).quoted("notice.md"))
        for now in ("49 / 1000", "30 / 1035"):
            r = Report(self)
            r.replace("summary.txt", "  ad: 49 / 1035 -> 49 / 1035", f"  ad: 49 / 1035 -> {now}")
            self.assertEqual(self.publishes(r).out["notice"], "false", now)
        r = Report(self)
        r.append("summary.txt", "PROBLEM: the digest isn't complete")
        self.stops(r, "PROBLEM: the digest isn't complete")
        r = Report(self)
        r.replace("summary.txt", "Checks: all pass\n", "")
        self.stops(r, "Checks: all pass")
        r = Report(self)
        r.write("summary.exit", "1\n")
        self.stops(r, "the summary exited 1")

    def test_classify_14_a_weaker_aramkit_set(self):
        r = Report(self)
        with open(r.path("before/sources/aramkit.json"), encoding="utf-8") as h:
            strong = json.load(h)["strong"]
        fewer = dict(list(strong.items())[:-5])
        path = "data/16.24-20261218-bbbbbbbbbbbb"
        r.digest("after", strong=fewer, data_path=path)
        key = f"aramkit-set {path}"
        self.assertEqual(self.stops(r, key, "63", "68").file("accept-keys.txt"), key + "\n")
        r.accept(key)
        self.publishes(r)
        r = Report(self)
        r.digest("after", strong=fewer)
        self.publishes(r)

    def test_classify_15_sources_and_tests(self):
        r = Report(self)
        r.write("sources-after.txt", SOURCES_LINE.replace("seq 27", "seq 28") + "\n")
        self.stops(r, "a source moved during the build", "seq 28", transient="true")
        r = Report(self)
        r.write("sources-before.txt", "")
        r.write("sources-after.txt", "")
        self.stops(r, transient="true")
        r = Report(self)
        r.write("same-after-tests.txt", "changed\n")
        self.stops(r, "data/ changed during the tests")
        r = Report(self)
        r.write("tests.exit", "101\n")
        r.append("tests.txt", "test the_shipped_list_x ... FAILED")
        self.stops(r, "the tests exited 101", "the_shipped_list_x ... FAILED")

    def test_classify_15b_an_unread_index_after_the_build_stays_transient(self):
        r = Report(self)
        r.write("sources-after.txt", "\n")
        r.write("sources.txt", "\n")  # a build with AramMeta unread prints no commit line either
        self.stops(r, "a source moved during the build", "the commit text is missing a part", transient="true")
        r = Report(self)
        r.write("sources.txt", "")  # the index read, yet the part is missing: the script's own fault
        self.stops(r, "the commit text is missing a part", transient="false")

    def test_classify_16_default_deny(self):
        r = Report(self)
        r.append("build.txt", "warning: x")
        self.stops(r, "warning: x")
        r = Report(self)
        r.append("build.txt", "review: destiny: Ahri (no item sold)")
        res = self.stops(r, "another review line (build.txt):", "review: destiny: Ahri (no item sold)")
        self.assertEqual(res.file("accept-keys.txt"), "review: destiny: Ahri (no item sold)\n")
        r = Report(self)
        r.append("build.txt", "Spell pairs: 99")
        self.assertEqual(self.stops(r, "Spell pairs: 99").file("accept-keys.txt"), "Spell pairs: #\n")

    def test_classify_17_a_check_that_did_not_run(self):
        r = Report(self)
        r.remove("uniq.txt")
        self.stops(r, "uniq didn't run")
        for name in ("renames.exit", "diff.exit", "coverage.txt", "coverage.exit", "guards.exit", "summary.txt",
                     "tests.exit", "same-after-tests.txt", "same-as-before.txt", "message.txt", "sources.txt",
                     "after", "sources-before.txt"):
            with self.subTest(name=name):
                r = Report(self)
                r.remove(name)
                self.stops(r, transient="true" if name.startswith("sources-") else "false")
        r = Report(self)
        r.write("build.txt", "")
        self.stops(r, "the build printed no line like this", "AramHex augment ids outside the Mayhem list: N",
                   "Wrote data/styles.json vN")
        r = Report(self)
        r.write("build.txt", "".join(x + "\n" for x in r.read("build.txt").splitlines()[:-10]))
        res = self.stops(r, "AramHex augment ids outside the Mayhem list: N", "Augments without text: N",
                         "Card text: every hand style's cards read as confirmed")
        self.assertNotIn("Destiny: …", res.quoted())
        r = Report(self)
        r.write("guards.txt", "")
        self.stops(r, "the guards printed no line like this", "PASS 6 …", "PASS 14 …", "PASS 5 only data/",
                   "PASS 4 no deletion (git)")
        r = Report(self)
        r.write("diff.exit", "1\n")
        self.stops(r, "the augment diff exited 1")
        r = Report(self)
        r.write("renames.exit", "x\n")
        self.stops(r, "renames.exit")

    def test_classify_18_quoted_text_is_defused(self):
        r = Report(self)
        r.append("build.txt", "review: archmage-loop: Te`e`mo @someone #12 (no plain cooldown on E)")
        want = "review: archmage-loop: Te'e'mo (at)someone # 12 (no plain cooldown on E)"
        res = self.publishes(r)
        self.assertIn(want, res.quoted())
        self.assertIn(want, res.file("body.txt"))
        for name in ("report.md", "body.txt"):
            for bad in ("`e`", "@", "#12"):
                self.assertNotIn(bad, res.file(name))
        r = Report(self)
        r.append("build.txt", "An odd line ``` with a fence\u202e and a control\x1b[31m")
        res = self.stops(r, "An odd line ''' with a fence")
        self.assertEqual(res.file("report.md").count("```"), 2)
        self.assertNotIn("\u202e", res.file("report.md"))
        self.assertNotIn("\x1b", res.file("report.md"))

    def test_classify_19_the_commit_text_scan(self):
        for held in ("/home/runner/work", "/tmp/augur-build", "/Users/runner", word("Co-", "authored-by: x"),
                     word("an L", "LM said so"), word("the ", "A", "I said so"), word("Cla", "ude")):
            with self.subTest(held=held):
                r = Report(self)
                r.append("build.txt", f"review: archmage-loop: Ahri ({held})")
                self.stops(r, "the commit text would carry")
        r = Report(self)
        r.append("coverage.txt", *[f"  NEVER Champion {i}: style-{i}" for i in range(4000)])
        res = self.publishes(r)
        self.assertLessEqual(len(res.file("body.txt").encode()), 60_000)
        self.assertRegex(res.file("body.txt"), r"\n  … and \d+ more\n")
        self.assertLessEqual(len(res.file("report.md")), 60_000)
        r = Report(self)
        r.append("build.txt", *[f"An unknown line {i} " + "x" * 300 for i in range(2000)])
        res = self.stops(r)
        self.assertLessEqual(len(res.file("report.md")), 60_000)
        self.assertRegex(res.quoted(), r"… and \d+ more")

    def test_classify_20_reasons_keys_and_the_accepted_file(self):
        da = load_module()
        self.assertEqual(da.norm("x (+0.3) over y"), da.norm("x (-0.2) over y"))
        self.assertEqual(da.norm("  a 12,5 b 1.234.5 c-3 ×2 "), "a # b # c# ×#")
        r = Report(self)
        r.append("build.txt", "Zeta 12 (+0.3)", "Alpha 7 (-0.2)")
        r.replace("build.txt", "changed for 0 of 173", "changed for 60 of 173")
        res = self.stops(r)
        reasons = res.file("reasons.txt").splitlines()
        self.assertEqual(reasons, sorted(reasons))
        self.assertEqual(len(reasons), 3)
        self.assertFalse([x for x in reasons if re.search("[0-9]", x)], reasons)
        self.assertCountEqual(res.file("accept-keys.txt").splitlines(),
                              ["Zeta # (#)", "Alpha # (#)", f"start-churn {DATA_PATH} rule 9"])
        self.assertIn("paste them from accept-keys.txt", res.file("report.md"))
        r = Report(self)
        r.append("build.txt", "A note <!-- stopped " + "a" * 64 + " -->")
        res = self.stops(r)
        self.assertNotIn("<!--", res.file("report.md"))
        self.assertNotIn("-->", res.file("report.md"))
        r = Report(self)
        r.append("build.txt", "Spell pairs: 99", "Alpha 7 (-0.2)")
        r.accept("  # a comment", "Spell pairs: #", "   Alpha # (#)   ", crlf=True)
        self.publishes(r)

    def test_classify_21_count_rows(self):
        for line, stops in (
            ("AramHex augment ids outside the Mayhem list: 3", True),
            ("AramHex champions missing from CommunityDragon's list (tiers dropped): 2", True),
            ('Augments without text: 2 ["A", "B"]', True),
            ('Champions missing from Data Dragon: ["Zaahen"]', True),
            ("hand entry auto-x: no auto entry has this id any more; check it still applies", True),
            ("style bowling: every champion it names is skipped", True),
            ("PATCH MIX (--patch-mix): Data Dragon is on 16.25 and CommunityDragon on 16.24. Building anyway.", True),
            ("reasons: DeepARAM's catalog lists Foo, which no Mayhem augment matches", True),
            ("reasons: card reasons, PAIRS: augment 1 (Foo) isn't in Mayhem any more", True),
            ("reasons: Ahri: no kit facts (Data Dragon, CommunityDragon or the style list lacks it); hand lines only",
             True),
            ("reasons: Ahri: Weapon of Destiny's line left out: too long", True),
            ('reasons: no champion called "Foo"; its lines are skipped', True),
            ("AramHex augment ids outside the Mayhem list: 0   ", False),
            ("AramHex champions missing from CommunityDragon's list (tiers dropped): 0", False),
            ("Augments without text: 0 []", False),
            ("  https://example.org/x.json: http status: 503; trying again in 5 s", False),
        ):
            with self.subTest(line=line):
                r = Report(self)
                r.append("build.txt", line)
                if stops:
                    self.assertEqual(self.stops(r, line.strip()[:30]).file("accept-keys.txt"), "")
                else:
                    self.publishes(r)

    def test_classify_21a_the_destiny_line(self):
        old = "rates AramHex 171, AramMeta 87, none 0"
        new = "rates AramHex 171, none 87"
        r = Report(self)
        r.replace("build.txt", old, new)
        self.publishes(r)
        for rates in ("rates AramHex 0, AramMeta 87, none 78", "rates AramHex 0, none 165"):
            with self.subTest(rates=rates):
                r = Report(self)
                r.replace("build.txt", old, rates)
                self.stops(r, "Destiny: 165 champions;", rates)
        r = Report(self)
        r.replace("build.txt", "Destiny: 165 champions;", "Destiny: 0 champions;")
        r.replace("build.txt", old, "rates AramHex 0, none 0")
        self.publishes(r)

    def test_classify_22_breaks(self):
        missing = os.path.join(tempfile.gettempdir(), "no-such-report-x")
        self.assertEqual(run("classify", missing, ACCEPTED).returncode, 2)
        r = Report(self)
        r.accepted = os.path.join(r.tmp, "missing.txt")
        self.assertEqual(r.classify().code, 2)

    def packs(self, r):
        res = r.classify()
        self.assertEqual((res.code, res.verdict(), res.out.get("verdict")), (0, "pack", "pack"),
                         res.file("report.md") + res.stderr)
        return res

    def test_a_list_only_judge_stop_publishes_the_tiers_alone(self):
        r = Report(self)
        r.append("build.txt", SKIP_AUTO)
        r.write("pack-same.txt", "changed\n")
        res = self.packs(r)
        body = res.file("body.txt")
        self.assertTrue(body.startswith("Data: tiers for patch "), body[:80])
        self.assertIn("Only the tiers: a check stopped the play styles", body)
        self.assertNotIn("Listed:", body)
        self.assertIn("accept with: " + SKIP_AUTO, res.quoted())  # the list's keys still show
        self.assertEqual(res.file("accept-keys.txt"), SKIP_AUTO + "\n")

    def test_a_list_only_stop_with_the_pack_unchanged_is_a_stop(self):
        r = Report(self)
        r.append("build.txt", "review: Start: Volibear leans AD")
        r.write("pack-same.txt", "same\n")
        self.stops(r, "a Start that leans to the other damage type")

    def test_a_list_only_stop_without_pack_same_is_a_stop(self):
        r = Report(self)  # a folder from before the split has no pack-same.txt
        r.append("build.txt", SKIP_AUTO)
        self.stops(r)

    def test_a_stop_on_the_pack_holds_both(self):
        r = Report(self)
        r.append("build.txt", SKIP_AUTO)
        r.append("guards.txt", "FAIL 7 counts: starter.json .tiers | length fell from 170 to 100 (more than 10%)")
        r.write("guards.exit", "1\n")
        r.write("pack-same.txt", "changed\n")
        self.stops(r, "a guard failed")

    def test_guard_lines_name_their_part(self):
        m = load_module()
        for line, part in [
            ("WARN 2 size: styles.json is 600000 bytes, over 524288: x", "list"),
            ("FAIL 2 size: starter.json grew from 1 to 9 bytes, past 150%", "both"),
            ("FAIL 3 version: icons.bin is for v5, styles.json is v6 (Augur would refuse the icons)", "list"),
            ("FAIL 3 version: starter.json changed but is v4 (was v4), so no installed Augur would take it", "both"),
            ("FAIL 7 counts: hand styles missing from styles.json: a", "list"),
            ("FAIL 7 counts: starter.json .spells | length fell from 9 to 1 (more than 10%)", "both"),
            ("WARN 12 change share: 9 of 10 list entries changed (over 40%)", "list"),
            ("WARN 14 held tips: hand styles shipping their card names, not their tip: a", "list"),
            ("FAIL 5 only known files: new: ./x", "both"),
            ("FAIL 8 no going back: AramHex seq 29 -> 28", "both"),
            ("Stopped: the other checks need every JSON file to parse.", "both"),
        ]:
            self.assertEqual(m.guard_part(line), part, line)

    def test_guard_lines_on_the_list_s_own_files_name_the_list(self):
        m = load_module()
        for line, part in [
            ("FAIL 2 size: sources/aramkit.json is 300000 bytes, over 262144", "list"),  # ARAMKit feeds the list
            ("FAIL 2 size: sources/card-text.json is 300000 bytes, over 262144", "list"),  # and card text the reasons
            ("FAIL 7 counts: reasons.json card lines fell from 6047 to 10 (more than 25%)", "list"),
            ("FAIL 2 size: tags.auto.json is 300000 bytes, over 262144", "both"),
            ("FAIL 6 JSON: styles.json isn't a JSON object", "both"),  # only guards 2, 3 and 7 name a file first
        ]:
            self.assertEqual(m.guard_part(line), part, line)
        r = Report(self)
        r.append("guards.txt", "FAIL 2 size: sources/card-text.json is 300000 bytes, over 262144")
        r.write("guards.exit", "1\n")
        r.write("pack-same.txt", "changed\n")
        self.packs(r)

    def test_every_build_row_that_can_stop_names_its_part(self):
        m = load_module()
        quiet = {"info", "notice", "list", "head"}
        can_stop = {name for name, _, kind, _ in m.BUILD_ROWS if callable(kind) or kind not in quiet}
        self.assertEqual(can_stop, m.BUILD_LIST_ROWS | m.BUILD_BOTH_ROWS)
        self.assertFalse(m.BUILD_LIST_ROWS & m.BUILD_BOTH_ROWS)

    def second_pass(self, r, tests_exit):
        m = load_module()
        r.append("build.txt", SKIP_AUTO)
        r.write("pack-same.txt", "changed\n")
        # One line per required row: each shown text matches its own pattern (asserted once in
        # test_every_required_guard_row_s_shown_text_matches_it).
        r.write("pack-guards.txt", "".join(shown + "\n" for _, shown in m.GUARD_REQUIRED))
        r.write("pack-guards.exit", "0\n")
        r.write("pack-summary.txt", r.read("summary.txt"))  # ends "Checks: all pass"
        r.write("pack-summary.exit", "0\n")
        r.write("pack-coverage.txt", r.read("coverage.txt"))  # a clean run: every required line, no stop
        r.write("pack-coverage.exit", "0\n")
        r.write("pack-tests.txt", "test result: ok. 1 passed\n" if tests_exit == 0
                else "test result: FAILED. 0 passed; 1 failed\n")
        r.write("pack-tests.exit", f"{tests_exit}\n")
        r.write("pack-same-after-tests.txt", "same\n")

    def test_a_failed_second_pass_holds_both(self):
        r = Report(self)
        self.second_pass(r, 101)
        res = self.stops(r)
        self.assertIn("the tests on the tiers-only data exited #", res.file("reasons.txt"))

    def test_a_clean_second_pass_keeps_the_pack_verdict(self):
        r = Report(self)
        self.second_pass(r, 0)
        self.packs(r)

    def test_a_warn_in_the_second_pass_holds_both(self):
        r = Report(self)
        self.second_pass(r, 0)
        r.append("pack-guards.txt", "WARN 3 version: starter.json v4 -> v6 is more than one up")
        self.stops(r)

    def test_a_list_row_in_the_second_pass_doesn_t_hold_the_tiers(self):
        r = Report(self)
        self.second_pass(r, 0)
        r.append("pack-guards.txt", "WARN 14 held tips: hand styles shipping their card names, not their tip: a")
        self.packs(r)

    def test_a_guard_fail_on_the_list_alone_lets_the_tiers_publish(self):
        r = Report(self)
        r.append("guards.txt", "FAIL 12 change share: 9 of 10 old styles removed or changed (over 50%)")
        r.write("guards.exit", "1\n")
        r.write("pack-same.txt", "changed\n")
        self.packs(r)

    def test_guards_that_exited_1_with_no_fail_line_hold_both(self):
        r = Report(self)
        r.write("guards.exit", "1\n")  # every row PASS, yet exit 1: a guard died partway
        r.write("pack-same.txt", "changed\n")
        self.stops(r)

    def test_a_second_guards_run_that_died_partway_holds_both(self):
        r = Report(self)
        self.second_pass(r, 0)
        r.write("pack-guards.txt", "PASS 6 JSON: every file parses\njq: error (at <stdin>:0): null has no keys\n")
        r.write("pack-guards.exit", "5\n")
        res = self.stops(r)
        self.assertIn("the guards on the tiers-only data", res.file("reasons.txt"))

    def test_every_required_guard_row_s_shown_text_matches_it(self):
        m = load_module()
        for want, shown in m.GUARD_REQUIRED:
            self.assertRegex(shown, want)

    def test_guards_that_exited_other_than_1_hold_both(self):
        r = Report(self)
        r.append("guards.txt", "FAIL 12 change share: 9 of 10 old styles removed or changed (over 50%)")
        r.write("guards.exit", "2\n")  # only a FAIL's exit 1 can be the list's alone
        r.write("pack-same.txt", "changed\n")
        self.stops(r, "the guards exited 2")

    def test_a_missing_guard_row_holds_both(self):
        r = Report(self)
        r.replace("guards.txt", "PASS 14 held tips: every hand style ships its own tip\n", "")
        r.write("pack-same.txt", "changed\n")
        self.stops(r, "the guards printed no line like this", "PASS 14 …")

    def test_a_second_guards_run_short_of_a_row_holds_both(self):
        r = Report(self)
        self.second_pass(r, 0)
        r.replace("pack-guards.txt", "PASS 8 …\n", "")
        self.stops(r, "the guards on the tiers-only data printed no line like this", "PASS 8 …")

    def test_a_second_guards_run_that_exited_1_with_no_fail_line_holds_both(self):
        r = Report(self)
        self.second_pass(r, 0)
        r.write("pack-guards.exit", "1\n")
        self.stops(r, "the guards on the tiers-only data exited 1")

    def test_a_list_fail_in_the_second_pass_neither_holds_the_tiers_nor_joins_the_reasons(self):
        r = Report(self)
        self.second_pass(r, 0)
        r.append("pack-guards.txt", "FAIL 12 change share: 9 of 10 old styles removed or changed (over 50%)")
        r.write("pack-guards.exit", "1\n")
        res = self.packs(r)
        # The published list's own rows are live already: the reasons stay the first pass's.
        self.assertEqual(res.file("reasons.txt"), "a skip_auto id no auto chain has (build.txt): " + SKIP_AUTO + "\n")

    def test_the_second_pass_s_files_must_all_be_there(self):
        for name, want in (("pack-guards.txt", "the guards on the tiers-only data didn't run"),
                           ("pack-summary.txt", "the summary on the tiers-only data didn't run"),
                           ("pack-summary.exit", "the summary on the tiers-only data didn't run"),
                           ("pack-coverage.txt", "the coverage check on the tiers-only data didn't run"),
                           ("pack-coverage.exit", "the coverage check on the tiers-only data didn't run"),
                           ("pack-tests.txt", "the tests on the tiers-only data didn't run"),
                           ("pack-tests.exit", "the tests on the tiers-only data didn't run"),
                           ("pack-same-after-tests.txt", "data/ changed during the tests on the tiers-only data")):
            with self.subTest(name=name):
                r = Report(self)
                self.second_pass(r, 0)
                r.remove(name)
                self.stops(r, want)
        r = Report(self)
        self.second_pass(r, 0)
        r.write("pack-same-after-tests.txt", "changed\n")
        self.stops(r, "data/ changed during the tests on the tiers-only data")

    def test_an_overlap_with_the_new_tiers_holds_both(self):
        # Coverage counts a card as offered where it has tier data: the new pack alone can make the live list
        # overlap.
        r = Report(self)
        self.second_pass(r, 0)
        r.replace("pack-coverage.txt", "overlaps (must be 0): 0\n", "overlaps (must be 0): 1\n  OVERLAP Ahri: a x b\n")
        res = self.stops(r, "OVERLAP Ahri: a x b")
        self.assertIn("two star styles start on one card (pack-coverage.txt): OVERLAP Ahri: a x b",
                      res.file("reasons.txt"))

    def test_a_second_coverage_run_short_of_a_line_holds_both(self):
        r = Report(self)
        self.second_pass(r, 0)
        r.replace("pack-coverage.txt", "COVER never star Unlocks: 36\n", "")
        self.stops(r, "the coverage check on the tiers-only data printed no line like this",
                   "COVER never star Unlocks: N")

    def test_a_second_coverage_run_that_exited_holds_both(self):
        r = Report(self)
        self.second_pass(r, 0)
        r.write("pack-coverage.exit", "101\n")
        self.stops(r, "the coverage check on the tiers-only data exited 101")

    def test_a_summary_problem_with_the_new_tiers_holds_both(self):
        # The summary checks the list against the pack (cards are Mayhem augments, linked and split cards): the new
        # pack alone can fail the live list.
        r = Report(self)
        self.second_pass(r, 0)
        r.append("pack-summary.txt", "PROBLEM: champion Ahri: cards are Mayhem augments")
        res = self.stops(r, "PROBLEM: champion Ahri: cards are Mayhem augments")
        self.assertIn("the summary found a problem (pack-summary.txt): PROBLEM: champion Ahri: cards are Mayhem augments",
                      res.file("reasons.txt"))

    def test_a_second_summary_run_that_failed_holds_both(self):
        # As data-summary.py fails: its PROBLEM lines in place of "Checks: all pass", and exit 1.
        r = Report(self)
        self.second_pass(r, 0)
        r.replace("pack-summary.txt", "Checks: all pass\n", "PROBLEM: champion Ahri: cards are Mayhem augments\n")
        r.write("pack-summary.exit", "1\n")
        self.stops(r, "the summary on the tiers-only data exited 1",
                   "the summary on the tiers-only data printed no line like this", "Checks: all pass")

    def test_a_clean_second_pass_adds_nothing_to_the_report(self):
        # The live list's own rows (NEVER, SHARED [kept], PASS lines) are the published list's: none of them shows.
        r = Report(self)
        self.second_pass(r, 0)
        res = self.packs(r)
        self.assertNotRegex(res.file("report.md"), r"pack-(coverage|guards|summary|tests)\.txt")
        self.assertEqual(res.file("reasons.txt"), "a skip_auto id no auto chain has (build.txt): " + SKIP_AUTO + "\n")

    def test_a_failed_test_on_the_tiers_only_data_is_named(self):
        r = Report(self)
        self.second_pass(r, 101)
        r.append("pack-tests.txt", "test the_shipped_list_x ... FAILED")
        res = self.stops(r, "the tests on the tiers-only data exited 101")
        self.assertIn("a failed test (pack-tests.txt): test the_shipped_list_x ... FAILED", res.file("reasons.txt"))

    def test_on_pack_the_notes_and_listed_lines_say_they_are_not_published(self):
        r = Report(self)
        r.append("build.txt", SKIP_AUTO, "review: arammeta: its file is for patch 16.23, the build's is 16.24; "
                                         "Destiny shows AramHex's item alone")
        r.write("pack-same.txt", "changed\n")
        quoted = self.packs(r).quoted()
        for title in ("Notes", "Listed"):
            self.assertRegex(quoted, rf"(?m)^{title} \(the play styles' build, not published\)$")
        r.remove("pack-same.txt")
        r.accept(SKIP_AUTO)
        res = self.publishes(r)
        for title in ("Notes", "Listed"):
            self.assertRegex(res.quoted(), rf"(?m)^{title}$")
        self.assertNotIn("not published", res.file("report.md"))

    def test_each_check_s_stops_name_their_part(self):
        url = "https://github.com/Lanternko/arammeta.git/info/refs?service=git-upload-pack"
        for what, change, verdict in (
            ("a coverage row", lambda r: r.replace("coverage.txt", "overlaps (must be 0): 0\n",
                                                   "overlaps (must be 0): 1\n  OVERLAP Ahri: a x b\n"), "pack"),
            # A panic before COVER_OUT is written: no coverage.txt, and cargo's exit.
            ("a coverage check that panicked", lambda r: (r.remove("coverage.txt"), r.write("coverage.exit", "101\n")),
             "pack"),
            ("a coverage check short of a line", lambda r: r.replace("coverage.txt", "COVER never star Unlocks: 36\n", ""),
             "pack"),
            # data-uniq.py prints each finding, counts it on its last line and exits 1.
            ("a uniq row", lambda r: (r.replace("uniq.txt", ": 0 finding(s)", ": 1 finding(s)"),
                                      r.replace("uniq.txt", "60 ✦", "SAME CORE champion 1: a and b share core [2]\n60 ✦"),
                                      r.write("uniq.exit", "1\n")), "pack"),
            ("a uniq run that crashed", lambda r: (r.write("uniq.txt", "Traceback (most recent call last):\n"
                                                                       "KeyError: 'styles'\n"),
                                                   r.write("uniq.exit", "1\n")), "pack"),
            # data-renames.py prints a lone rename on its last line, in place of "none", and exits 0.
            ("a rename row", lambda r: r.replace("renames.txt", "LONE RENAMED (must be none): none\n",
                                                 "LONE RENAMED (must be none): ['auto-x']\n"), "pack"),
            ("a weaker ARAMKit set", lambda r: r.digest("after", strong={}, data_path=PATH_NEW), "pack"),
            ("a list-stage build row", lambda r: r.append("build.txt", "style bowling: every champion it names is "
                                                                       "skipped"), "pack"),
            ("a rename check that printed no last line",
             lambda r: r.replace("renames.txt", "LONE RENAMED (must be none): none\n", ""), "pack"),
            ("a summary row", lambda r: r.append("summary.txt", "PROBLEM: the digest isn't complete"), "stop"),
            ("the diff's exit", lambda r: r.write("diff.exit", "1\n"), "stop"),
            ("the tests' exit", lambda r: r.write("tests.exit", "101\n"), "stop"),
            ("data/ changed during the tests", lambda r: r.write("same-after-tests.txt", "changed\n"), "stop"),
            ("the guards not run", lambda r: r.remove("guards.txt"), "stop"),
            ("a pack-stage build row", lambda r: r.append("build.txt", 'Augments without text: 2 ["A", "B"]'), "stop"),
            ("a build warning", lambda r: r.append("build.txt", "warning: x"), "stop"),
            ("a line no build row knows", lambda r: r.append("build.txt", "Spell pairs: 99"), "stop"),
            ("a source that moved", lambda r: r.write("sources-after.txt", SOURCES_LINE.replace("seq 27", "seq 28")),
             "stop"),
            ("AramMeta unread", lambda r: r.append("build.txt", f"review: arammeta: {url}: http status: 503; Destiny "
                                                                f"shows AramHex's item alone"), "pack"),
        ):
            with self.subTest(what=what):
                r = Report(self)
                change(r)
                r.write("pack-same.txt", "changed\n")
                res = r.classify()
                self.assertEqual((res.code, res.verdict()), (0 if verdict == "pack" else 1, verdict),
                                 res.file("report.md") + res.stderr)

    def test_a_pack_s_transient_reads_the_list_s_stops(self):
        url = "https://github.com/Lanternko/arammeta.git/info/refs?service=git-upload-pack"
        r = Report(self)
        r.append("build.txt", f"review: arammeta: {url}: http status: 503; Destiny shows AramHex's item alone")
        r.write("pack-same.txt", "changed\n")
        res = self.packs(r)
        self.assertEqual((res.transient(), res.out["transient"]), ("true", "true"))
        r.append("build.txt", SKIP_AUTO)
        res = self.packs(r)
        self.assertEqual((res.transient(), res.out["transient"]), ("false", "false"))

    def test_the_tiers_only_commit_and_report(self):
        r = Report(self)
        r.append("build.txt", SKIP_AUTO, "review: arammeta: its file is for patch 16.23, the build's is 16.24; "
                                         "Destiny shows AramHex's item alone")
        r.write("pack-same.txt", "changed\n")
        r.write("notice.md", "from a run before\n")
        res = self.packs(r)
        self.assertEqual(res.file("body.txt"), "Data: tiers for patch 16.24 (AramHex seq 27)\n\n"
                                               f"Sources: {SOURCES_LINE}\nBuilt because: ARAMKit rule 8 -> 9\n\n"
                                               "Only the tiers: a check stopped the play styles, which stay as they "
                                               "were (the data-build issue says why).\n")
        report = res.file("report.md")
        self.assertTrue(report.startswith("### Data build: pack\n\nThe play styles stopped, so only the tiers "
                                          "publish. Each reason is quoted below; one with an accept key stops no "
                                          "more once a reviewed commit adds that key to scripts/data-accepted.txt. "
                                          "The keys shown are defused: paste them from accept-keys.txt, which holds "
                                          "them exactly.\n"), report[:400])
        self.assertEqual(res.out["notice"], "false")  # the notes are the list's, which isn't published
        self.assertNotIn("notice.md", res.files)

    def test_a_pack_commit_is_scanned_as_it_is_written(self):
        r = Report(self)
        r.append("build.txt", SKIP_AUTO, "review: archmage-loop: Ahri (/home/runner/work)")
        r.write("pack-same.txt", "changed\n")
        self.packs(r)  # a listed line isn't in the tiers' commit
        r.write("why.txt", "asked from /home/runner/work\n")
        self.stops(r, "the commit text would carry")


class Notes(unittest.TestCase):
    def legs(self, *legs):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        for i, (leg, note) in enumerate(legs):
            with open(os.path.join(d.name, f"ol-{i}.txt"), "w", encoding="utf-8") as h:
                h.write(f"{leg} exit 0, 4 of 4 OK\n")
            if note is not None:
                with open(os.path.join(d.name, f"notes-{i}.txt"), "w", encoding="utf-8") as h:
                    h.write(note + ("\n" if note else ""))
        p = run("notes", d.name)
        self.assertEqual(p.returncode, 0, p.stderr)
        return p.stdout

    def test_notes(self):
        note = lambda v, n, names: f"OLD-LOADER NOTE (augur-core {v}): the built-in pack drops {n} cards: {names}"
        base = "c" * 40
        out = self.legs(("v0.4.1", note("0.4.1", 1, "Surge Field")), ("v0.6.9", note("0.6.9", 1, "Surge Field")),
                        ("v0.6.10", ""), (base, ""))
        self.assertEqual(out.count("Augur before v0.6.10 drops 1 cards: Surge Field"), 1)
        fenced = FENCED.findall(out)
        self.assertEqual(len(fenced), 1)
        self.assertIn("Augur before v0.6.10 drops 1 cards: Surge Field", fenced[0])
        out = self.legs(("v0.4.1", note("0.4.1", 2, "Surge Field, Odd @x `y`")),
                        ("v0.6.9", note("0.6.9", 1, "Surge Field")), (base, None))
        self.assertIn("Augur before this release drops 2 cards: Odd (at)x 'y', Surge Field", FENCED.findall(out)[0])
        self.assertNotIn("@", out)
        out = self.legs(("v0.4.1", note("0.4.1", 1, "Surge Field")), ("v0.5.0", ""),
                        ("v0.6.9", note("0.6.9", 1, "Surge Field")), ("v0.6.10", None), (base, ""))
        self.assertIn("Augur before v0.6.10 drops 1 cards: Surge Field", out)
        out = self.legs(("v0.4.1", note("0.4.1", 1, "Surge Field") + "\nsomething else on its own line"),
                        ("v0.6.9", "not a note"), (base, ""))
        self.assertIn("Augur before v0.6.9 drops 1 cards: Surge Field", out)
        self.assertNotIn("something else", out)
        self.assertEqual(self.legs(("v0.4.1", ""), ("v0.6.9", "a line that isn't a note"), (base, None)), "")
        self.assertEqual(self.legs(("v0.4.1", ""), ("v0.6.9", None), (base, "")), "")
        p = run("notes", os.path.join(tempfile.gettempdir(), "no-such-legs-x"))
        self.assertEqual((p.returncode, p.stdout), (0, ""))


if __name__ == "__main__":
    unittest.main()
