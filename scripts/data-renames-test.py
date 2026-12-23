#!/usr/bin/env python3
"""Tests for scripts/data-renames.py, on tiny before/after data folders. Standard library only.

    python3 -I scripts/data-renames-test.py
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data-renames.py")
AUGMENTS = [{"id": 1, "name": "Mystic Punch"}, {"id": 2, "name": "Bouncing Bees"},
            {"id": 3, "name": "The Boom and the Bass"}, {"id": 4, "name": "Ultimate Awakening"},
            {"id": 5, "name": "Zealot"}, {"id": 6, "name": "Eureka"}]
CHAMPIONS = [{"id": 114, "name": "Fiora"}, {"id": 48, "name": "Trundle"}, {"id": 7, "name": "LeBlanc"}]


def auto(sid, champion, core, name):
    return {"id": sid, "name": name, "source": "auto", "champions": [champion], "core": core}


def folder(root, name, styles):
    d = os.path.join(root, name)
    os.makedirs(d)
    json.dump({"styles": styles}, open(os.path.join(d, "styles.json"), "w"))
    json.dump({"augments": AUGMENTS, "champions": CHAMPIONS}, open(os.path.join(d, "starter.json"), "w"))
    return d


def run(*args):
    p = subprocess.run([sys.executable, "-I", TOOL, *args], capture_output=True, text=True)
    return p.returncode, p.stdout + p.stderr


class Renames(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="renames-test-")
        self.addCleanup(tmp.cleanup)
        self.root = tmp.name

    def test_a_list_with_no_renamed_chain_reports_none_and_doesnt_crash(self):
        styles = [auto("auto-leblanc-eureka-x", 7, [6], "Eureka chain")]
        code, out = run(folder(self.root, "before", styles), folder(self.root, "after", styles))
        self.assertEqual(code, 0, out)
        self.assertIn("RENAMED 0 of 1 autos; longest 0", out)
        self.assertIn("LONE RENAMED (must be none): none", out)
        self.assertIn("OTHER NAME CHANGES (a merge, a renamed card): 0", out)

    def test_the_before_folder_is_read_so_a_name_change_by_id_shows_its_old_name(self):
        before = folder(self.root, "before", [
            auto("auto-fiora-mystic-punch-bouncing-bees", 114, [1, 2], "Bouncing Bees chain"),
            auto("auto-fiora-mystic-punch-the-boom-and-the-bass", 114, [1, 3], "The Boom and the Bass chain")])
        after = folder(self.root, "after", [
            auto("auto-fiora-mystic-punch-the-boom-and-the-bass", 114, [1, 3], "Mystic Punch chain")])
        code, out = run(before, after)
        self.assertEqual(code, 0, out)
        self.assertIn("OTHER NAME CHANGES (a merge, a renamed card): 1", out)
        self.assertIn("Fiora: auto-fiora-mystic-punch-the-boom-and-the-bass: The Boom and the Bass chain -> "
                      "Mystic Punch chain", out)
        self.assertIn("LONE RENAMED (must be none): none", out)

    def test_a_rename_without_a_collision_is_lone_unless_the_build_says_the_name_didn_t_fit(self):
        styles = [auto("auto-trundle-ultimate-awakening-zealot", 48, [4, 5], "Zealot chain")]
        before, after = folder(self.root, "before", styles), folder(self.root, "after", styles)
        code, out = run(before, after)
        self.assertEqual(code, 0, out)
        self.assertIn("LONE RENAMED (must be none): ['auto-trundle-ultimate-awakening-zealot']", out)
        log = os.path.join(self.root, "build.txt")
        open(log, "w").write('  auto-trundle-ultimate-awakening-zealot: "Ultimate Awakening chain" doesn\'t fit '
                             'a card\'s note; named "Zealot chain"\n')
        code, out = run(before, after, log)
        self.assertEqual(code, 0, out)
        self.assertIn("LONE RENAMED (must be none): none", out)
        self.assertIn("FIT RENAMED (the build's own line): 1", out)

    def test_one_auto_renamed_alone_in_a_copy_of_the_shipped_data_is_lone(self):
        data = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data")
        after = os.path.join(self.root, "after")
        shutil.copytree(data, after)
        path = os.path.join(after, "styles.json")
        styles = json.load(open(path))
        auto = next(s for s in styles["styles"] if s.get("source") == "auto")
        old = auto["name"]
        auto["name"] = "Renamed alone"
        json.dump(styles, open(path, "w"))
        code, out = run(data, after)
        self.assertEqual(code, 0, out)
        lone = next(line for line in out.splitlines() if line.startswith("LONE RENAMED"))
        self.assertIn(f"'{auto['id']}'", lone)
        self.assertIn(f": {auto['id']}: {old} -> Renamed alone", out)


if __name__ == "__main__":
    unittest.main()
