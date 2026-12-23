#!/usr/bin/env python3
"""Tests for scripts/data-diff.py, on tiny before/after data folders. Standard library only.

    python3 -I scripts/data-diff-test.py
"""

import json
import os
import subprocess
import sys
import tempfile
import unittest

TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data-diff.py")


def folder(root, name, augments, champions):
    d = os.path.join(root, name)
    os.makedirs(d)
    starter = {"augments": [{"id": i, "name": n} for i, n in augments.items()],
               "champions": [{"id": 1, "name": "Annie"}, {"id": 2, "name": "Olaf"}]}
    with open(os.path.join(d, "starter.json"), "w") as f:
        json.dump(starter, f)
    with open(os.path.join(d, "styles.json"), "w") as f:
        json.dump({"champions": champions}, f)
    return d


def run(before, after):
    p = subprocess.run([sys.executable, "-I", TOOL, before, after], capture_output=True, text=True)
    return p.returncode, p.stdout + p.stderr


class Diff(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="diff-test-")
        self.addCleanup(tmp.cleanup)
        self.root = tmp.name

    def test_an_added_and_a_renamed_augment_show_and_nothing_else(self):
        champs = {"1": {"builds": [1]}, "2": {"builds": [2]}}
        before = folder(self.root, "before", {10: "Alpha", 11: "Beta"}, champs)
        after = folder(self.root, "after", {10: "Alpha", 11: "Beta Prime", 12: "Gamma"}, champs)
        code, out = run(before, after)
        self.assertEqual(code, 0, out)
        self.assertIn("AUGMENTS added: [(12, 'Gamma')]", out)
        self.assertIn("AUGMENTS removed: none", out)
        self.assertIn("AUGMENTS renamed: [(11, 'Beta', 'Beta Prime')]", out)
        self.assertIn("CHAMPIONS builds moved: 0\n", out)

    def test_the_same_folder_twice_moves_nothing(self):
        champs = {"1": {"builds": [1], "paths": [[1]]}, "2": {"fourth": [[3, 4]]}}
        d = folder(self.root, "same", {10: "Alpha"}, champs)
        code, out = run(d, d)
        self.assertEqual(code, 0, out)
        self.assertIn("AUGMENTS added: none", out)
        self.assertIn("AUGMENTS removed: none", out)
        self.assertIn("AUGMENTS renamed: none", out)
        for field in ("builds", "paths", "fourth", "core_items"):
            self.assertIn(f"CHAMPIONS {field} moved: 0\n", out)

    def test_a_champion_whose_builds_changed_is_named(self):
        before = folder(self.root, "before", {10: "Alpha"}, {"1": {"builds": [1]}, "2": {"builds": [2]}})
        after = folder(self.root, "after", {10: "Alpha"}, {"1": {"builds": [1]}, "2": {"builds": [9]}})
        code, out = run(before, after)
        self.assertEqual(code, 0, out)
        self.assertIn("CHAMPIONS builds moved: 1: Olaf", out)


if __name__ == "__main__":
    unittest.main()
