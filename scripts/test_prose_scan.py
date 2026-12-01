"""Tests for scripts/prose-scan.py. Run: python3 -m unittest discover -s scripts -p 'test_prose_scan.py'"""

import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

_SPEC = importlib.util.spec_from_file_location("prose_scan", Path(__file__).with_name("prose-scan.py"))
assert _SPEC is not None and _SPEC.loader is not None
prose_scan = importlib.util.module_from_spec(_SPEC)
sys.modules["prose_scan"] = prose_scan
_SPEC.loader.exec_module(prose_scan)


class LiteralsTest(unittest.TestCase):
    def scan(self, source: str) -> list[str]:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "a.rs"
            path.write_text(source)
            return prose_scan.literals(path)

    def test_extracts_prose_from_view_macro(self):
        self.assertEqual(self.scan('view! { <p>"Hello world"</p> <b>{count}</b> }'), ["Hello world"])

    def test_skips_non_prose_literals(self):
        # class names, hrefs, keys, idents and single tokens are not UI prose
        src = 'view! { <a class="ds-top" href="/hero" id="x">"Heroes"</a> }'
        self.assertEqual(self.scan(src), ["Heroes"])

    def test_collects_const_label_tables(self):
        src = 'const NAV: [(&str, &str); 1] = [("/live", "Live now")];'
        self.assertEqual(self.scan(src), ["Live now"])

    def test_aria_label_and_title_are_prose_other_aria_is_not(self):
        src = 'view! { <b aria-label="Close dialog" aria-hidden="true" title="Open the menu">"x"</b> }'
        self.assertEqual(self.scan(src), ["Close dialog", "Open the menu"])

    def test_skips_comments_logs_and_test_modules(self):
        src = (
            '// "a comment string"\n'
            'fn f() { log::warn!("something went wrong here"); }\n'
            '#[cfg(test)]\nmod tests { fn t() { let _ = "Test only text"; } }\n'
            'const OK: &str = "Real label";\n'
        )
        self.assertEqual(self.scan(src), ["Real label"])

    def test_handles_escapes_raw_strings_and_lifetimes(self):
        src = r"""fn f<'a>(x: &'a str) { let c = '"'; let _ = ("Say \"hi\" now", r#"Raw "quoted" text"#); }"""
        self.assertEqual(self.scan(src), ['Say "hi" now', 'Raw "quoted" text'])


class InventoryTest(unittest.TestCase):
    def test_inventory_is_unique_and_sorted(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "a.rs").write_text('const A: &str = "Zebra crossing"; const B: &str = "Apple pie";')
            (Path(tmp) / "b.rs").write_text('const A: &str = "Apple pie";')
            self.assertEqual(prose_scan.inventory([Path(tmp)]), ["Apple pie", "Zebra crossing"])


if __name__ == "__main__":
    unittest.main()
