"""Tests for scripts/prose-scan.py. Run: python3 -m unittest discover -s scripts -p 'test_prose_scan.py'"""

import contextlib
import importlib.util
import io
import json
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

    def test_css_edge_and_template_filter_is_narrow(self):
        src = (
            'const A: [&str; 6] = ["top", "left", "{k}:{v}px", "Top", "{name}: unavailable", "{k}: {v}px"];'
        )
        self.assertEqual(self.scan(src), ["Top", "{name}: unavailable", "{k}: {v}px"])

    def test_t_key_marks_a_table_key_but_is_not_a_method_or_definition(self):
        src = 'const A: [(&str, &str); 1] = [("/x", t_key("nav.x"))]; fn f(r: R) { r.t_key("some prose"); }'
        self.assertEqual(self.scan(src), ["some prose"])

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


class LintTest(unittest.TestCase):
    """lint() returns (exit_code, messages); each test builds a throwaway tree."""

    def run_lint(self, files: dict[str, str], en: dict, fr: dict, allow: list[str] | None = None,
                 permanent: list[str] | None = None):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name, source in files.items():
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(source)
            (root / "en.json").write_text(json.dumps(en))
            (root / "fr.json").write_text(json.dumps(fr))
            lines = ["# comment line", ""]
            lines += [f"{root.as_posix()}/{a}  # area" for a in (allow or [])]
            lines += [f"{root.as_posix()}/{a}  @permanent  # data" for a in (permanent or [])]
            (root / "allow.txt").write_text("\n".join(lines))
            return prose_scan.lint([root], root / "en.json", root / "fr.json", root / "allow.txt")

    UNWRAPPED = 'view! { <p>"Hello world"</p> }'

    def test_lint_passes_when_the_file_is_allowlisted(self):
        code, messages = self.run_lint({"a.rs": self.UNWRAPPED}, {"k": "x"}, {"k": "y"}, allow=["a.rs"])
        self.assertEqual((code, messages), (0, []))

    def test_lint_fails_on_an_unwrapped_literal_outside_the_allowlist(self):
        code, messages = self.run_lint({"a.rs": self.UNWRAPPED, "b.rs": self.UNWRAPPED}, {}, {}, allow=["b.rs"])
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1)
        self.assertIn("a.rs", messages[0])
        self.assertIn("Hello world", messages[0])

    def test_lint_fails_on_a_key_used_in_a_view_but_absent_from_en(self):
        src = 'view! { <p>{i18n::t("nav.gone")}</p> <b>{t_args("also.gone", &[])}</b> }'
        code, messages = self.run_lint({"a.rs": src}, {"k": "x"}, {"k": "y"})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 2)
        self.assertTrue(all("missing from" in m for m in messages))

    def test_lint_fails_on_a_key_in_en_but_missing_from_fr(self):
        code, messages = self.run_lint({"a.rs": "// none"}, {"a": "x", "b": "y"}, {"a": "x"})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1)
        self.assertIn("'b'", messages[0])

    def test_lint_fails_on_a_hardcoded_locale_tag_outside_i18n_rs(self):
        src = 'fn f() { let _ = d.to_locale_string("en-GB", &o); }'
        code, messages = self.run_lint({"a.rs": src}, {}, {}, allow=["a.rs"])
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1)
        self.assertIn("a.rs", messages[0])
        self.assertIn("'en-GB'", messages[0])
        self.assertIn("active().bcp47()", messages[0])

    def test_locale_tag_in_i18n_rs_comments_prose_and_test_blocks_is_not_reported(self):
        defs = 'fn tag() -> &\'static str { "fr-FR" }'
        code, messages = self.run_lint({"core/src/i18n.rs": defs}, {}, {}, permanent=["core/src/i18n.rs"])
        self.assertEqual((code, messages), (0, []))
        other = '// "en-GB" here\n/// `"fr-FR"`\nfn f() { let _ = "see en-GB docs"; }\n#[cfg(test)]\nmod t { fn g() { let _ = "en-US"; } }'
        code, messages = self.run_lint({"a.rs": other}, {}, {}, allow=["a.rs"])
        self.assertEqual((code, messages), (0, []))

    def test_check6_flags_a_translation_that_drops_or_adds_a_placeholder(self):
        en = {"a": "{count} matches", "b": "Hello", "c": "{n} of {total}"}
        fr = {"a": "des parties", "b": "Bonjour {foo}", "c": "{n} sur {total}"}
        code, messages = self.run_lint({"a.rs": "// none"}, en, fr)
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 2, messages)
        self.assertTrue(any("'a'" in m and "[]" in m and "[{count}]" in m for m in messages), messages)
        self.assertTrue(any("'b'" in m and "[{foo}]" in m for m in messages), messages)

    def test_check6_compares_multisets_not_sets(self):
        code, messages = self.run_lint({"a.rs": "// none"}, {"a": "{n} / {n}"}, {"a": "{n}"})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1, messages)

    def test_check6_passes_on_reordered_placeholders(self):
        code, messages = self.run_lint({"a.rs": "// none"}, {"a": "{x} then {y}"}, {"a": "{y} puis {x}"})
        self.assertEqual((code, messages), (0, []))

    def test_check6_accepts_an_empty_translation_as_not_yet_translated(self):
        # An empty French value renders the English string at runtime (per-key fallback), so its placeholders are
        # never used. Requiring them would force every PR that adds an interpolated string to translate it
        # before it can merge, which the spec lists as an anti-goal.
        code, messages = self.run_lint({"a.rs": "// none"}, {"a": "{count} matches on {map}"}, {"a": ""})
        self.assertEqual((code, messages), (0, []))

    def test_check6_still_checks_a_whitespace_value(self):
        # Only the exact empty string is "not translated"; the runtime renders " ", so its placeholders count.
        code, messages = self.run_lint({"a.rs": "// none"}, {"a": "{count} matches"}, {"a": " "})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1, messages)

    def test_check7_flags_a_plural_key_without_its_sibling_in_either_catalog(self):
        en = {"matches.one": "{count} match", "matches.other": "{count} matches", "maps.one": "{count} map"}
        fr = {"matches.other": "{count} parties", "maps.other": "{count} cartes", "maps.one": "{count} carte"}
        code, messages = self.run_lint({"a.rs": "// none"}, en, fr)
        self.assertEqual(code, 1)
        self.assertTrue(any("en.json" in m and "'maps.one'" in m and "'maps.other'" in m for m in messages), messages)
        self.assertTrue(any("fr.json" in m and "'matches.other'" in m and "'matches.one'" in m for m in messages), messages)

    def test_check7_passes_on_complete_pairs_and_ignores_other_keys(self):
        en = {"x.one": "{n} a", "x.other": "{n} b", "one": "z", "nav.other_things": "y"}
        code, messages = self.run_lint({"a.rs": "// none"}, en, dict(en))
        self.assertEqual((code, messages), (0, []))

    def test_lint_reports_every_failure_not_just_the_first(self):
        src = 'view! { <p>"Hello world"</p> <b>{t("nav.gone")}</b> }'
        code, messages = self.run_lint({"a.rs": src}, {"only.en": "x"}, {})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 3)

    def test_keys_in_tests_methods_and_definitions_are_not_checked(self):
        src = (
            "fn t(key: &str) -> String { key.to_string() }\n"
            'fn f(r: Row) { let _ = r.t("not.a.key"); let _ = t("real.key"); }\n'
            '#[cfg(test)] mod tests { fn g() { t("test.only"); } }'
        )
        # "not.a.key" is prose-shaped, so allowlist the file: only the key check is under test here
        code, messages = self.run_lint({"a.rs": src}, {"real.key": "x"}, {"real.key": "y"}, allow=["a.rs"])
        self.assertEqual((code, messages), (0, []))

    def test_t_key_keys_are_checked_against_both_catalogs(self):
        src = 'const A: [&str; 2] = [t_key("a.b"), t_key("a.missing")];'
        code, messages = self.run_lint({"a.rs": src}, {"a.b": "x"}, {"a.b": "y"})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1)
        self.assertIn("'a.missing'", messages[0])

    def test_stale_work_queue_entry_matching_no_file_fails(self):
        code, messages = self.run_lint({"a.rs": self.UNWRAPPED}, {}, {}, allow=["a.rs", "gone.rs"])
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1)
        self.assertIn("stale allowlist entry", messages[0])
        self.assertIn("gone.rs", messages[0])

    def test_stale_work_queue_entry_whose_file_has_no_literals_fails(self):
        code, messages = self.run_lint({"a.rs": "// clean"}, {}, {}, allow=["a.rs"])
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1)
        self.assertIn("stale allowlist entry", messages[0])
        self.assertIn("delete this line", messages[0])

    def test_permanent_entry_without_literals_does_not_fire(self):
        code, messages = self.run_lint({"a.rs": "// clean", "b.rs": "// clean"}, {}, {}, permanent=["a.rs", "gone.rs"])
        self.assertEqual((code, messages), (0, []))

    def test_missing_scan_directory_and_empty_scan_fail(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "en.json").write_text("{}")
            (root / "fr.json").write_text("{}")
            (root / "allow.txt").write_text("")
            code, messages = prose_scan.lint(
                [root / "nope"], root / "en.json", root / "fr.json", root / "allow.txt"
            )
        self.assertEqual(code, 1)
        self.assertTrue(any("not a directory" in m for m in messages))
        self.assertTrue(any("no .rs files" in m for m in messages))

    def test_main_lint_mode_prints_problems_and_returns_nonzero(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "a.rs").write_text(self.UNWRAPPED)
            (root / "en.json").write_text("{}")
            (root / "fr.json").write_text("{}")
            (root / "allow.txt").write_text("")
            out = io.StringIO()
            argv = ["--mode", "lint", str(root), "--catalog", str(root / "en.json"),
                    "--translation", str(root / "fr.json"), "--allowlist", str(root / "allow.txt")]
            with contextlib.redirect_stdout(out):
                self.assertEqual(prose_scan.main(argv), 1)
        self.assertIn("1 problem(s)", out.getvalue())


if __name__ == "__main__":
    unittest.main()
