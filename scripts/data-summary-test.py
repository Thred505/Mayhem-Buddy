#!/usr/bin/env python3
"""Tests for scripts/data-summary.py, on temp copies of data/. Standard library only.

    python3 -I scripts/data-summary-test.py
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "data-summary.py")
DATA = os.path.join(os.path.dirname(HERE), "data")


def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def save(path, value):
    with open(path, "w", encoding="utf-8") as f:
        json.dump(value, f, indent=2)
        f.write("\n")


class Summary(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="summary-test-")
        self.addCleanup(tmp.cleanup)
        self.tmp = tmp.name
        self.before = os.path.join(self.tmp, "before")
        self.after = os.path.join(self.tmp, "after")
        shutil.copytree(DATA, self.before)
        shutil.copytree(DATA, self.after)
        starter = load(os.path.join(DATA, "starter.json"))
        self.champion = {str(c["id"]): c["name"] for c in starter["champions"]}
        self.augment = {a["id"]: a["name"] for a in starter["augments"]}
        self.styles = load(os.path.join(DATA, "styles.json"))

    def edit(self, name, change):
        path = os.path.join(self.after, name)
        value = load(path)
        change(value)
        save(path, value)

    def summary(self):
        done = subprocess.run(
            [sys.executable, "-I", SCRIPT, self.before, self.after], capture_output=True, text=True
        )
        return done.returncode, done.stdout + done.stderr

    def two_builds(self):
        """A champion with two or more builds whose first build has cards."""
        for cid, c in self.styles["champions"].items():
            builds = c.get("builds", [])
            if len(builds) >= 2 and builds[0].get("cards"):
                return cid, builds
        self.fail("no champion with two builds and cards")

    def test_unchanged_data_passes_and_nothing_moved(self):
        code, out = self.summary()
        self.assertEqual(code, 0, out)
        self.assertIn(f"  styles.json: v{self.styles['version']}, ", out)
        self.assertIn("Damage moved: none\n", out)
        self.assertIn("Core items moved: none\n", out)
        self.assertIn(", 0 changed\n", out)
        self.assertIn("Checks: all pass\n", out)

    def test_versions_sizes_and_starter_counts(self):
        v = self.styles["version"]
        size = os.path.getsize(os.path.join(self.before, "styles.json"))
        self.edit("styles.json", lambda s: s.update(version=v + 1))
        new_size = os.path.getsize(os.path.join(self.after, "styles.json"))
        pack = load(os.path.join(DATA, "starter.json"))
        self.edit("starter.json", lambda p: p.update(patch="16.99", aramhex_seq=pack["aramhex_seq"] + 1))
        code, out = self.summary()
        self.assertEqual(code, 0, out)
        self.assertIn(f"  styles.json: v{v}, {size} bytes -> v{v + 1}, {new_size} bytes\n", out)
        seq = pack["aramhex_seq"]
        self.assertIn(f"Starter: patch {pack['patch']} -> 16.99, AramHex seq {seq} -> {seq + 1}, ", out)

    def test_a_card_lean_that_moved_is_named_under_its_family(self):
        cid, builds = self.two_builds()
        family, card = builds[0]["family"], builds[0]["cards"][0]
        leans = [
            lean
            for c in self.styles["champions"].values()
            if len(c.get("builds", [])) >= 2
            for b in c["builds"]
            if b["family"] == family
            for lean in b.get("cards", [])
        ]
        count, cards = leans.count(card), len(set(leans))
        self.edit("styles.json", lambda s: s["champions"][cid]["builds"][0]["cards"].remove(card))
        code, out = self.summary()
        self.assertEqual(code, 0, out)
        left = cards - (1 if count == 1 else 0)
        self.assertIn(f"\n  {family}: {cards} / {len(leans)} -> {left} / {len(leans) - 1}\n", out)
        self.assertIn(f"\n    {self.augment[card]}: {count} -> {count - 1}\n", out)

    def test_champions_whose_damage_or_core_items_moved_are_named(self):
        ids = sorted(self.styles["champions"], key=int)
        first = ids[0]
        second = next(c for c in ids[1:] if self.styles["champions"][c]["core_items"])
        damage = "ad" if self.styles["champions"][first]["damage"] == "ap" else "ap"

        def change(s):
            s["champions"][first]["damage"] = damage
            s["champions"][second]["core_items"] = []

        self.edit("styles.json", change)
        code, out = self.summary()
        self.assertEqual(code, 0, out)
        self.assertIn(f"Damage moved: {self.champion[first]}\n", out)
        self.assertIn(f"Core items moved: {self.champion[second]}\n", out)

    def test_a_changed_card_reason_shows_old_and_new_line(self):
        reasons = load(os.path.join(DATA, "reasons.json"))
        cid = sorted(reasons["strong"], key=int)[0]
        card = sorted(reasons["strong"][cid], key=int)[0]
        old = reasons["strong"][cid][card]
        new = (old + 1) % len(reasons["strings"])
        self.edit("reasons.json", lambda r: r["strong"][cid].update({card: new}))
        code, out = self.summary()
        self.assertEqual(code, 0, out)
        want = (
            f"  {self.augment[int(card)]} on {self.champion[cid]} (strong): "
            f"{reasons['strings'][old]!r} -> {reasons['strings'][new]!r}\n"
        )
        self.assertIn(want, out)
        self.assertIn(", 1 changed\n", out)

    def test_a_changed_pair_line_shows_old_and_new_line(self):
        reasons = load(os.path.join(DATA, "reasons.json"))
        cid = sorted(reasons["pairs"], key=int)[0]
        card = sorted(reasons["pairs"][cid], key=int)[0]
        partner, old = reasons["pairs"][cid][card][0]
        new = (old + 1) % len(reasons["strings"])
        self.edit("reasons.json", lambda r: r["pairs"][cid][card][0].__setitem__(1, new))
        code, out = self.summary()
        self.assertEqual(code, 0, out)
        want = (
            f"  {self.augment[int(card)]} on {self.champion[cid]} (pair with {self.augment[partner]}): "
            f"{reasons['strings'][old]!r} -> {reasons['strings'][new]!r}\n"
        )
        self.assertIn(want, out)
        self.assertIn(", 1 changed\n", out)

    def test_an_added_feed_line_is_counted_and_shown(self):
        reasons = load(os.path.join(DATA, "reasons.json"))
        feeds = sum(len(rows) for rows in reasons["feeds"].values())
        card = sorted(reasons["feeds"], key=int)[0]
        taken = {p for p, _ in reasons["feeds"][card]}
        partner = next(a for a in sorted(self.augment) if a not in taken and str(a) != card)
        self.edit("reasons.json", lambda r: r["feeds"][card].append([partner, 0]))
        code, out = self.summary()
        self.assertEqual(code, 0, out)
        self.assertIn(f"feed lines {feeds} -> {feeds + 1}, ", out)
        want = f"  {self.augment[int(card)]} (feed with {self.augment[partner]}): None -> {reasons['strings'][0]!r}\n"
        self.assertIn(want, out)

    def test_only_the_first_50_changed_reason_lines_are_printed(self):
        reasons = load(os.path.join(DATA, "reasons.json"))
        strong = reasons["strong"]
        cards = [(c, a) for c in sorted(strong, key=int) for a in sorted(strong[c], key=int)]
        size = len(reasons["strings"])

        def change(r):
            for c, a in cards[:60]:
                r["strong"][c][a] = (r["strong"][c][a] + 1) % size

        self.edit("reasons.json", change)
        code, out = self.summary()
        self.assertEqual(code, 0, out)
        self.assertIn(", 60 changed\n", out)
        shown = [line for line in out.splitlines() if line.startswith("  ") and " (strong): " in line]
        self.assertEqual(len(shown), 50, out)
        self.assertIn("  ... and 10 more\n", out)

    def test_build_problems_fail(self):
        cid, builds = self.two_builds()
        card = builds[0]["cards"][0]

        def change(s):
            s["champions"][cid]["builds"][0]["next"] = [3006]
            s["champions"][cid]["builds"][1].setdefault("cards", []).append(card)

        self.edit("styles.json", change)
        code, out = self.summary()
        self.assertEqual(code, 1, out)
        self.assertIn(f"PROBLEM: champion {cid}: no boots\n", out)
        self.assertIn(f"PROBLEM: champion {cid}: a card on at most one build\n", out)
        self.assertNotIn("Checks: all pass", out)

    def test_digest_problems_fail(self):
        def change(d):
            d["complete"] = False
            d["rule"] -= 1
            first = sorted(d["builds"], key=int)[0]
            d["builds"][first]["builds"][0]["items"][0] += 0.5

        self.edit("sources/aramkit.json", change)
        code, out = self.summary()
        self.assertEqual(code, 1, out)
        self.assertIn("PROBLEM: the ARAMKit digest is complete\n", out)
        self.assertIn("PROBLEM: the ARAMKit digest's rule doesn't go back\n", out)
        self.assertIn("PROBLEM: the ARAMKit digest holds no fractions\n", out)

    def test_a_starting_item_that_is_not_an_item_id_fails(self):
        digest = load(os.path.join(DATA, "sources", "aramkit.json"))
        cid = sorted(digest["builds"], key=int)[0]
        self.edit("sources/aramkit.json", lambda d: d["builds"][cid]["builds"][0].update(starters=[5]))
        code, out = self.summary()
        self.assertEqual(code, 1, out)
        self.assertIn(f"PROBLEM: digest champion {cid}: 5 is an item id\n", out)
        self.assertNotIn("Checks: all pass", out)


if __name__ == "__main__":
    unittest.main()
