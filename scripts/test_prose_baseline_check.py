"""Tests for scripts/prose-baseline-check.py. Run: python3 -m unittest discover -s scripts -p 'test_prose_baseline_check.py'"""

import importlib.util
import sys
import unittest
from pathlib import Path

_SPEC = importlib.util.spec_from_file_location("prose_baseline_check", Path(__file__).with_name("prose-baseline-check.py"))
assert _SPEC is not None and _SPEC.loader is not None
chk = importlib.util.module_from_spec(_SPEC)
sys.modules["prose_baseline_check"] = chk
_SPEC.loader.exec_module(chk)


def fake_is_prose(s: str) -> bool:
    return s not in {"top", "{k}:{v}px"}


class ClassifyTest(unittest.TestCase):
    def test_a_string_in_source_or_catalog_is_neither_lost_nor_reclassified(self):
        r = chk.classify(["a", "b"], {"a"}, {"b"}, {}, fake_is_prose)
        self.assertEqual(r, ([], [], [], []))

    def test_a_missing_prose_string_is_lost(self):
        lost, _, unlisted, _ = chk.classify(["skip"], set(), set(), {}, fake_is_prose)
        self.assertEqual((lost, unlisted), (["skip"], []))

    def test_an_unlisted_reclassification_is_reported_as_failing(self):
        lost, listed, unlisted, _ = chk.classify(["top"], set(), set(), {}, fake_is_prose)
        self.assertEqual((lost, listed, unlisted), ([], [], ["top"]))

    def test_a_listed_reclassification_is_accepted(self):
        lost, listed, unlisted, _ = chk.classify(["top"], set(), set(), {"top": "css"}, fake_is_prose)
        self.assertEqual((lost, listed, unlisted), ([], ["top"], []))

    def test_a_listed_location_reclassification_is_accepted_while_unlisted_fails(self):
        lost, listed, unlisted, _ = chk.classify(
            ["admin_token", "missing_ui"], set(), set(), {"admin_token": "storage key"}, fake_is_prose
        )
        self.assertEqual((lost, listed, unlisted), (["missing_ui"], ["admin_token"], []))

    def test_a_listing_that_no_longer_applies_is_reported_stale(self):
        _, _, _, stale = chk.classify(["a"], {"a"}, set(), {"top": "css"}, fake_is_prose)
        self.assertEqual(stale, ["top"])

    def test_named_placeholders_in_catalog_match_baseline_format_strings(self):
        r = chk.classify(
            ["Dominant. {h} was unstoppable.", "{} losses in a row", "Still dropped {x}"],
            set(),
            {"Dominant. {hero} was unstoppable.", "{count} losses in a row", "Still dropped"},
            {},
            fake_is_prose,
        )
        self.assertEqual(r, (["Still dropped {x}"], [], [], []))


class ReadAcceptedTest(unittest.TestCase):
    def test_parses_tab_separated_entries_and_skips_comments(self):
        acc, problems = chk.read_accepted("# c\n\ntop\tcss edge\n#378add\thex color\n{k}:{v}px\ttemplate\n")
        self.assertEqual(
            (acc, problems),
            ({"top": "css edge", "#378add": "hex color", "{k}:{v}px": "template"}, []),
        )

    def test_an_entry_without_a_reason_is_a_problem(self):
        _, problems = chk.read_accepted("top\nbottom\t  \n")
        self.assertEqual(len(problems), 2)

    def test_the_committed_file_is_well_formed_and_has_the_five_seed_entries(self):
        text = (chk.ROOT / "web-rs/tests/prose-reclassified.txt").read_text(encoding="utf-8")
        acc, problems = chk.read_accepted(text)
        self.assertEqual(problems, [])
        self.assertTrue({"top", "bottom", "left", "right", "{k}:{v}px"}.issubset(set(acc)))


if __name__ == "__main__":
    unittest.main()
