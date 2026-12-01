"""Tests for scripts/gen-pseudo-locale.py. Run: python3 -m unittest discover -s scripts -p 'test_gen_pseudo_locale.py'"""

import collections
import importlib.util
import json
import re
import sys
import tempfile
import unittest
from pathlib import Path

_SPEC = importlib.util.spec_from_file_location("gen_pseudo_locale", Path(__file__).with_name("gen-pseudo-locale.py"))
assert _SPEC is not None and _SPEC.loader is not None
gen = importlib.util.module_from_spec(_SPEC)
sys.modules["gen_pseudo_locale"] = gen
_SPEC.loader.exec_module(gen)

PLACEHOLDER = re.compile(r"\{[^{}]*\}")


class TestPseudo(unittest.TestCase):
    def test_wraps_in_brackets_and_pads_to_about_130_percent(self):
        out = gen.pseudo("Heroes")
        self.assertTrue(out.startswith("[") and out.endswith("]"))
        self.assertTrue(1.25 <= (len(out) - 2) / len("Heroes") <= 1.45)

    def test_placeholders_survive_untouched(self):
        self.assertIn("{count}", gen.pseudo("{count} matches"))

    def test_every_placeholder_is_kept_in_order_and_nothing_else_is_braced(self):
        src = "{count} matches on {map} for {hero}"
        out = gen.pseudo(src)
        self.assertEqual(PLACEHOLDER.findall(out), PLACEHOLDER.findall(src))
        self.assertEqual(out.count("{"), 3)
        self.assertEqual(out.count("}"), 3)

    def test_letters_are_accented_and_ascii_letters_are_gone_outside_placeholders(self):
        out = gen.pseudo("Switch language {code}")
        prose = PLACEHOLDER.sub("", out)[1:-1]
        self.assertFalse(re.search(r"[A-Za-z]", prose), prose)

    def test_non_letters_are_kept(self):
        out = gen.pseudo("Error (404)!")
        self.assertIn("(404)!", out)

    def test_empty_and_placeholder_only_strings_do_not_crash(self):
        self.assertEqual(gen.pseudo(""), "[]")
        self.assertEqual(gen.pseudo("{count}"), "[{count}]")

    def test_generate_maps_every_key_and_leaves_the_source_alone(self):
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "en.json"
            dst = Path(tmp) / "qps.json"
            src.write_text(json.dumps({"a": "Heroes", "b": "{count} matches"}))
            gen.generate(src, dst)
            out = json.loads(dst.read_text())
            self.assertEqual(list(out), ["a", "b"])
            self.assertIn("{count}", out["b"])
            self.assertEqual(json.loads(src.read_text())["a"], "Heroes")

    def test_edge_shapes_keep_their_placeholders(self):
        # Expected pieces are written out by hand, so they do not share the generator's regex.
        for src, kept in [
            ("{a}{b}", ["{a}{b}"]),
            ("Hello {x}", ["{x}"]),
            ("{}", ["{}"]),
            ("{{x}}", ["{{x}}"]),
            ("{count} of {map}", ["{count}", "{map}"]),
        ]:
            out = gen.pseudo(src)
            for piece in kept:
                self.assertIn(piece, out, src)
        # An unmatched brace is not a placeholder: it stays a character and the letters after it are accented.
        out = gen.pseudo("{abc")
        self.assertTrue(out.startswith("[{") and "abc" not in out, out)

    def test_real_catalog_placeholders_are_preserved_as_a_multiset(self):
        # An independent, deliberately simple extraction over the real data: a wrong generator regex cannot pass it.
        simple = re.compile(r"\{\w*\}")
        en = json.loads((Path(__file__).resolve().parent.parent / "web-rs/core/i18n/en.json").read_text())
        found = 0
        for key, value in en.items():
            want = collections.Counter(simple.findall(value))
            found += sum(want.values())
            self.assertEqual(collections.Counter(simple.findall(gen.pseudo(value))), want, key)
        self.assertGreater(found, 0)

    def test_generated_catalog_covers_the_real_english_keys(self):
        en = Path(__file__).resolve().parent.parent / "web-rs/core/i18n/en.json"
        with tempfile.TemporaryDirectory() as tmp:
            dst = Path(tmp) / "qps.json"
            gen.generate(en, dst)
            self.assertEqual(json.loads(dst.read_text()).keys(), json.loads(en.read_text()).keys())


if __name__ == "__main__":
    unittest.main()
