#!/usr/bin/env python3
"""Tests for scripts/data-uniq.py, on data/styles.json and temp copies of it. Standard library only.

    python3 -I scripts/data-uniq-test.py
"""

import copy
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(HERE, "data-uniq.py")
STYLES = os.path.join(os.path.dirname(HERE), "data", "styles.json")


def run(path):
    p = subprocess.run([sys.executable, "-I", TOOL, path], capture_output=True, text=True)
    return p.returncode, p.stdout + p.stderr


class Uniq(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="uniq-test-")
        self.addCleanup(tmp.cleanup)
        self.tmp = tmp.name
        with open(STYLES, encoding="utf-8") as f:
            self.data = json.load(f)

    def write(self, data):
        path = os.path.join(self.tmp, "styles.json")
        with open(path, "w", encoding="utf-8") as f:
            json.dump(data, f)
        return path

    def test_the_shipped_list_has_no_finding(self):
        code, out = run(STYLES)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"champions: 0 finding\(s\)\n$")

    def test_an_auto_chain_inside_a_star_generic_it_suits_is_found(self):
        data = copy.deepcopy(self.data)
        generic = next(s for s in data["styles"] if s["id"] == "speed-is-damage")
        champion = generic["champions"][0]
        data["styles"].append({
            "id": "auto-test-inside", "name": "Test chain", "kind": "champion", "source": "auto",
            "champions": [champion], "core": list(generic["core"]), "support": list(generic["support"][:1]),
            "full": 2})
        code, out = run(self.write(data))
        self.assertEqual(code, 1, out)
        self.assertIn(f"INSIDE GENERIC champion {champion}: auto-test-inside sits inside speed-is-damage", out)

    def test_two_star_styles_sharing_a_core_card_on_one_champion_are_found(self):
        data = copy.deepcopy(self.data)
        generic = next(s for s in data["styles"] if s["id"] == "speed-is-damage")
        champion = generic["champions"][0]
        data["styles"].append({
            "id": "test-twin", "name": "Twin", "kind": "champion", "fun": True, "champions": [champion],
            "core": list(generic["core"]), "support": []})
        code, out = run(self.write(data))
        self.assertEqual(code, 1, out)
        self.assertIn(f"SAME CORE champion {champion}: ", out)
        self.assertIn("speed-is-damage", out)
        self.assertIn("test-twin", out)


if __name__ == "__main__":
    unittest.main()
