"""Tests for scripts/prose-scan.py. Run: python3 -m unittest discover -s scripts -p 'test_prose_scan.py'"""

import contextlib
import importlib.util
import io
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
        src = 'view! { <b aria-label="Close dialog" aria-hidden="true" title="Open the menu">{n}</b> }'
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

    def test_html_fragment_filter(self):
        # markup built in Rust is not prose; the text around it is
        src = 'const A: &str = "<div class=x>{items}</div>"; const B: &str = "Kept text";'
        self.assertEqual(self.scan(src), ["Kept text"])

    def test_camel_case_single_token_filter(self):
        # an internal capital marks a key or type name; plain capitalised words stay
        src = 'const A: [&str; 4] = ["MostCoinsPaid", "HTMLCanvasElement", "Boolean", "Heroes"];'
        self.assertEqual(self.scan(src), ["Boolean", "Heroes"])

    def test_css_declaration_filter_is_narrow(self):
        src = (
            'const A: &str = "--s: 4px; color: red"; const B: &str = "800 26px Big, serif";'
            'const C: &str = "sign-in required: retry"; const D: &str = "no-data here";'
        )
        self.assertEqual(self.scan(src), ["sign-in required: retry", "no-data here"])

    def test_format_only_filter(self):
        src = 'const A: &str = "{} · {}"; const B: &str = "{:.1}%"; const C: &str = "{} kills"; const D: &str = "{} · {}g";'
        self.assertEqual(self.scan(src), ["{} kills", "{} · {}g"])

    def test_path_and_url_token_filter(self):
        # a single route or URL token is navigation data; a phrase or bare word is not
        src = 'const A: [&str; 4] = ["/live", "https://example.com/x", "/live now", "live"];'
        self.assertEqual(self.scan(src), ["/live now", "live"])

    def test_vec_and_matches_brackets_keep_their_strings(self):
        self.assertEqual(self.scan('fn f() { let _ = vec!["network error".to_string()]; }'), ["network error"])
        self.assertEqual(self.scan('fn f() { let _ = matches!["Some text"]; }'), ["Some text"])

    def test_format_macro_literal_is_collected(self):
        self.assertEqual(self.scan('fn f() { let _ = format!("literal {}", x); }'), ["literal {}"])

    def test_non_prose_macro_is_not_collected(self):
        self.assertEqual(self.scan('fn f() { println!("some text"); }'), [])
        self.assertEqual(self.scan('fn f() { println!["some text"]; }'), [])

    def test_expect_call_is_not_collected(self):
        self.assertEqual(self.scan('fn f() { x.expect("some text"); }'), [])

    def test_attributes_are_not_collected(self):
        self.assertEqual(self.scan('#[doc = "some text"]\nfn f() {}'), [])
        self.assertEqual(self.scan('#![doc = "some text"]\nfn f() {}'), [])

    def test_lowercase_single_words_are_prose(self):
        src = 'view! { <button class="pill">"skip"</button> <span>"bans"</span> }'
        self.assertEqual(self.scan(src), ["skip", "bans"])

    def test_variable_named_like_a_log_macro_hides_nothing(self):
        src = 'fn f(error: bool) { if error { x("recent heroes unavailable (error)") } else if info { y("other text") } }'
        self.assertEqual(self.scan(src), ["recent heroes unavailable (error)", "other text"])

    def test_non_prose_macros_and_calls_are_skipped(self):
        src = 'fn f() { info!("log line here"); x.expect("must exist here"); let _ = "Shown text"; }'
        self.assertEqual(self.scan(src), ["Shown text"])


class InventoryTest(unittest.TestCase):
    def test_inventory_is_unique_and_sorted(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "a.rs").write_text('const A: &str = "Zebra crossing"; const B: &str = "Apple pie";')
            (Path(tmp) / "b.rs").write_text('const A: &str = "Apple pie";')
            self.assertEqual(prose_scan.inventory([Path(tmp)]), ["Apple pie", "Zebra crossing"])

    def test_main_prints_one_string_per_line_with_newlines_escaped(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "a.rs").write_text(r'const A: &str = "First line\nsecond line"; const B: &str = "Apple pie";')
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(prose_scan.main(["--mode", "inventory", tmp]), 0)
        self.assertEqual(out.getvalue().splitlines(), ["Apple pie", r"First line\nsecond line"])


if __name__ == "__main__":
    unittest.main()
