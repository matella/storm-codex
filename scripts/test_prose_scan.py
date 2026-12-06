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

    EN_FR = [
        {"code": "en", "tier": "reference", "plurals": ["one", "other"]},
        {"code": "fr", "tier": "maintained", "plurals": ["one", "other"]},
    ]

    def run_lint(self, files: dict[str, str], en: dict, fr: dict, allow: list[str] | None = None,
                 permanent: list[str] | None = None):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name, source in files.items():
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(source)
            (root / "en.json").write_text(json.dumps(en))
            (root / "fr.json").write_text(json.dumps(fr))
            (root / "manifest.json").write_text(json.dumps(self.EN_FR))
            lines = ["# comment line", ""]
            lines += [f"{root.as_posix()}/{a}  # area" for a in (allow or [])]
            lines += [f"{root.as_posix()}/{a}  @permanent  # data" for a in (permanent or [])]
            (root / "allow.txt").write_text("\n".join(lines))
            return prose_scan.lint([root], root / "manifest.json", root / "allow.txt")

    def run_catalogs(self, manifest, catalogs: dict, extra_files: dict | None = None):
        """Lint a folder holding manifest.json and one JSON file per entry of `catalogs`. The scanned
        source is a single clean `a.rs`. Returns (code, messages, coverage lines)."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "src").mkdir()
            (root / "src" / "a.rs").write_text("// clean")
            cat = root / "i18n"
            cat.mkdir()
            (cat / "manifest.json").write_text(json.dumps(manifest))
            for name, body in catalogs.items():
                (cat / f"{name}.json").write_text(json.dumps(body))
            for name, text in (extra_files or {}).items():
                (cat / name).write_text(text)
            (root / "allow.txt").write_text("")
            code, messages = prose_scan.lint([root / "src"], cat / "manifest.json", root / "allow.txt")
            return code, messages, prose_scan.coverage_lines(cat / "manifest.json")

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

    def test_t_plural_requires_one_and_other(self):
        src = 'view! { <p>{i18n::t_plural("items.count", n, &[("count", &s)])}</p> }'
        en = {"items.count.one": "{count} item", "items.count.other": "{count} items"}
        fr = {"items.count.one": "{count} objet", "items.count.other": "{count} objets"}
        code, messages = self.run_lint({"a.rs": src}, en, fr)
        self.assertEqual((code, messages), (0, []))

        code, messages = self.run_lint({"a.rs": src}, {}, {})
        self.assertEqual(code, 1)
        self.assertTrue(any("'items.count.one'" in m for m in messages), messages)
        self.assertTrue(any("'items.count.other'" in m for m in messages), messages)
        self.assertFalse(any("unwrapped string" in m for m in messages), messages)

        code, messages = self.run_lint(
            {"a.rs": src},
            {"items.count.one": "{count} item"},
            {"items.count.one": "{count} objet", "items.count.other": "{count} objets"},
        )
        self.assertEqual(code, 1)
        self.assertTrue(any("t_plural('items.count')" in m and "'items.count.other'" in m for m in messages), messages)

    def test_placeholder_names_are_suppressed_but_values_stay_linted(self):
        ok = 'fn f(n: &str) { let _ = t_args("hi", &[("name", n)]); let _ = tk_args(K, &[("hero", n)]); }'
        code, messages = self.run_lint({"a.rs": ok}, {"hi": "Hi {name}"}, {"hi": "Salut {name}"})
        self.assertEqual((code, messages), (0, []))

        bad = 'fn f() { let _ = t_args("hi", &[("name", "stranger")]); }'
        code, messages = self.run_lint({"a.rs": bad}, {"hi": "Hi {name}"}, {"hi": "Salut {name}"})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1, messages)
        self.assertIn("stranger", messages[0])

    def test_emit_bundle_catalogs_writes_only_used_keys_and_plurals(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            src = root / "src"
            src.mkdir()
            (src / "a.rs").write_text(
                'const K: Key = t_key("used.key"); fn f(n: i64) { let _ = t_plural("items", n, &[("count", "1")]); }'
            )
            cat = root / "i18n"
            cat.mkdir()
            manifest = [
                {"code": "en", "tier": "reference", "plurals": ["one", "other"]},
                {"code": "pl", "tier": "best-effort", "plurals": ["one", "few", "many"]},
            ]
            (cat / "manifest.json").write_text(json.dumps(manifest))
            (cat / "en.json").write_text(json.dumps({
                "used.key": "Used",
                "unused.key": "Unused",
                "items.one": "{count} item",
                "items.other": "{count} items",
            }))
            (cat / "pl.json").write_text(json.dumps({
                "used.key": "Użyty",
                "unused.key": "Nieużyty",
                "items.one": "{count} rzecz",
                "items.few": "{count} rzeczy",
                "items.many": "{count} rzeczy",
            }))
            out = root / "out"
            prose_scan.emit_bundle_catalogs([src], cat / "manifest.json", out)
            en_sub = json.loads((out / "en.json").read_text())
            pl_sub = json.loads((out / "pl.json").read_text())
            self.assertEqual(en_sub, {"used.key": "Used", "items.one": "{count} item", "items.other": "{count} items"})
            self.assertEqual(pl_sub, {"used.key": "Użyty", "items.one": "{count} rzecz", "items.few": "{count} rzeczy", "items.many": "{count} rzeczy"})

    def test_closure_computed_non_prose_attributes_are_suppressed_but_events_and_children_stay_linted(self):
        src = (
            'view! { <button class=move || if n > 1 { "ds-pill on" } else { "ds-pill" } '
            'style=format!("width: {}%", p) title="Visible tooltip" '
            'on:click=move |_| { confirm("Delete item?"); }>"Click me"</button> }'
        )
        code, messages = self.run_lint({"a.rs": src}, {}, {})
        self.assertEqual(code, 1)
        joined = "\n".join(messages)
        self.assertNotIn("ds-pill", joined)
        self.assertIn("Visible tooltip", joined)
        self.assertIn("Delete item?", joined)
        self.assertIn("Click me", joined)

    def test_i18n_ignore_line_comment_suppresses_only_that_line(self):
        src = (
            'const KEY: &str = "onboarding_done"; // i18n-ignore\n'
            'const LABEL: &str = "Still linted";\n'
        )
        code, messages = self.run_lint({"a.rs": src}, {}, {})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1, messages)
        self.assertIn("Still linted", messages[0])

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
            (root / "manifest.json").write_text(json.dumps(self.EN_FR))
            (root / "allow.txt").write_text("")
            code, messages = prose_scan.lint([root / "nope"], root / "manifest.json", root / "allow.txt")
        self.assertEqual(code, 1)
        self.assertTrue(any("not a directory" in m for m in messages))
        self.assertTrue(any("no .rs files" in m for m in messages))

    def test_main_lint_mode_prints_problems_and_returns_nonzero(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "a.rs").write_text(self.UNWRAPPED)
            (root / "en.json").write_text("{}")
            (root / "fr.json").write_text("{}")
            (root / "manifest.json").write_text(json.dumps(self.EN_FR))
            (root / "allow.txt").write_text("")
            out = io.StringIO()
            argv = ["--mode", "lint", str(root), "--manifest", str(root / "manifest.json"),
                    "--allowlist", str(root / "allow.txt")]
            with contextlib.redirect_stdout(out):
                self.assertEqual(prose_scan.main(argv), 1)
        self.assertIn("1 problem(s)", out.getvalue())


    # --- tiers and per-locale plurals, driven by the manifest ---

    @staticmethod
    def rows(*extra):
        base = [{"code": "en", "tier": "reference", "plurals": ["one", "other"]}]
        return base + [{"code": c, "tier": t, "plurals": p} for c, t, p in extra]

    BE = "best-effort"
    OO = ["one", "other"]
    OFM = ["one", "few", "many"]

    def test_best_effort_missing_key_reports_coverage_not_failure(self):
        m = self.rows(("de", self.BE, self.OO))
        code, messages, cov = self.run_catalogs(m, {"en": {"a": "x", "b": "y"}, "de": {"a": "x"}})
        self.assertEqual((code, messages), (0, []))
        self.assertEqual(cov, ["coverage de: 1/2 (50%)"])

    def test_empty_value_is_present_but_not_covered(self):
        m = self.rows(("de", self.BE, self.OO))
        code, messages, cov = self.run_catalogs(m, {"en": {"a": "x {n}", "b": "y"}, "de": {"a": "", "b": "z"}})
        self.assertEqual((code, messages), (0, []))
        self.assertEqual(cov, ["coverage de: 1/2 (50%)"])

    def test_coverage_main_prints_lines_in_manifest_order_after_messages(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "a.rs").write_text("// clean")
            m = self.rows(("de", self.BE, self.OO), ("ko", self.BE, ["other"]))
            (root / "manifest.json").write_text(json.dumps(m))
            (root / "en.json").write_text(json.dumps({"a": "x"}))
            (root / "de.json").write_text(json.dumps({"a": "x", "bad": "q"}))
            (root / "ko.json").write_text(json.dumps({}))
            (root / "allow.txt").write_text("")
            out = io.StringIO()
            argv = ["--mode", "lint", str(root), "--manifest", str(root / "manifest.json"),
                    "--allowlist", str(root / "allow.txt")]
            with contextlib.redirect_stdout(out):
                self.assertEqual(prose_scan.main(argv), 1)
        lines = out.getvalue().splitlines()
        self.assertEqual(lines[1:3], ["coverage de: 1/1 (100%)", "coverage ko: 0/1 (0%)"], lines)
        self.assertIn("'bad'", lines[0])

    def test_maintained_missing_key_fails(self):
        m = self.rows(("fr", "maintained", self.OO))
        code, messages, _ = self.run_catalogs(m, {"en": {"a": "x", "b": "y"}, "fr": {"a": "x"}})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1, messages)
        self.assertIn("'b'", messages[0])

    def test_maintained_empty_value_counts_as_present(self):
        m = self.rows(("fr", "maintained", self.OO))
        code, messages, _ = self.run_catalogs(m, {"en": {"a": "x"}, "fr": {"a": ""}})
        self.assertEqual((code, messages), (0, []))

    def test_best_effort_placeholder_mismatch_fails(self):
        m = self.rows(("de", self.BE, self.OO))
        code, messages, _ = self.run_catalogs(m, {"en": {"a": "{n} x"}, "de": {"a": "x"}})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1, messages)
        self.assertIn("de.json", messages[0])
        self.assertIn("'a'", messages[0])

    def test_plural_form_compared_to_english_other(self):
        en = {"x.one": "one match", "x.other": "{count} matches"}
        m = self.rows(("pl", self.BE, self.OFM))
        good = {"x.one": "{count} jeden", "x.few": "{count} few", "x.many": "{count} many"}
        code, messages, _ = self.run_catalogs(m, {"en": en, "pl": good})
        self.assertEqual((code, messages), (0, []))
        bad = dict(good, **{"x.few": "few"})
        code, messages, _ = self.run_catalogs(m, {"en": en, "pl": bad})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1, messages)
        self.assertIn("'x.few'", messages[0])

    def test_polish_forms_cover_both_english_plural_keys(self):
        en = {"x.one": "{count} match", "x.other": "{count} matches", "y": "z"}
        m = self.rows(("pl", self.BE, self.OFM))
        pl = {"x.one": "{count} a", "x.few": "{count} b", "x.many": "{count} c", "y": "z"}
        code, messages, cov = self.run_catalogs(m, {"en": en, "pl": pl})
        self.assertEqual((code, messages), (0, []))
        self.assertEqual(cov, ["coverage pl: 3/3 (100%)"])

    def test_polish_plural_needs_its_three_forms(self):
        en = {"x.one": "{count} match", "x.other": "{count} matches"}
        m = self.rows(("pl", self.BE, self.OFM))
        code, messages, _ = self.run_catalogs(m, {"en": en, "pl": {"x.one": "{count} a", "x.few": "{count} b"}})
        self.assertEqual(code, 1)
        self.assertTrue(any("'x.many'" in msg for msg in messages), messages)
        full = {"x.one": "{count} a", "x.few": "{count} b", "x.many": "{count} c", "x.other": "{count} d"}
        code, messages, _ = self.run_catalogs(m, {"en": en, "pl": full})
        self.assertEqual(code, 1)
        self.assertTrue(any("'x.other'" in msg and "plurals" in msg for msg in messages), messages)

    def test_korean_plural_base_needs_only_other(self):
        en = {"x.one": "{count} match", "x.other": "{count} matches"}
        m = self.rows(("ko", self.BE, ["other"]))
        code, messages, cov = self.run_catalogs(m, {"en": en, "ko": {"x.other": "{count}"}})
        self.assertEqual((code, messages), (0, []))
        self.assertEqual(cov, ["coverage ko: 2/2 (100%)"])
        code, messages, _ = self.run_catalogs(m, {"en": en, "ko": {"x.other": "{count}", "x.one": "{count}"}})
        self.assertEqual(code, 1)
        self.assertTrue(any("'x.one'" in msg for msg in messages), messages)

    def test_unknown_key_fails(self):
        m = self.rows(("de", self.BE, self.OO))
        code, messages, _ = self.run_catalogs(m, {"en": {"a": "x"}, "de": {"a": "x", "y.z": "q"}})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1, messages)
        self.assertIn("'y.z'", messages[0])

    def test_translated_endonym_fails(self):
        m = self.rows(("fr", "maintained", self.OO))
        en = {"lang.en": "English", "lang.switch": "Switch language"}
        fr = {"lang.en": "Anglais", "lang.switch": "Changer de langue"}
        code, messages, _ = self.run_catalogs(m, {"en": en, "fr": fr})
        self.assertEqual(code, 1)
        self.assertEqual(len(messages), 1, messages)
        self.assertIn("'lang.en'", messages[0])

    def test_catalog_without_manifest_row_fails(self):
        m = self.rows()
        code, messages, _ = self.run_catalogs(m, {"en": {}, "de": {}})
        self.assertEqual(code, 1)
        self.assertTrue(any("de.json" in msg and "manifest" in msg for msg in messages), messages)

    def test_manifest_row_without_catalog_fails(self):
        m = self.rows(("de", self.BE, self.OO))
        code, messages, _ = self.run_catalogs(m, {"en": {}})
        self.assertEqual(code, 1)
        self.assertTrue(any("de.json" in msg and "missing" in msg for msg in messages), messages)

    def test_qps_json_is_ignored(self):
        m = self.rows()
        code, messages, _ = self.run_catalogs(m, {"en": {"a": "x"}}, extra_files={"qps.json": "{}"})
        self.assertEqual((code, messages), (0, []))

    def test_manifest_needs_exactly_one_reference_and_a_known_tier(self):
        two = self.rows() + [{"code": "fr", "tier": "reference", "plurals": self.OO}]
        code, messages, _ = self.run_catalogs(two, {"en": {}, "fr": {}})
        self.assertEqual(code, 1)
        self.assertTrue(any("exactly one" in msg for msg in messages), messages)
        none = [{"code": "fr", "tier": "maintained", "plurals": self.OO}]
        code, messages, _ = self.run_catalogs(none, {"fr": {}})
        self.assertEqual(code, 1)
        self.assertTrue(any("exactly one" in msg for msg in messages), messages)
        odd = self.rows(("de", "beta", self.OO))
        code, messages, _ = self.run_catalogs(odd, {"en": {}, "de": {}})
        self.assertEqual(code, 1)
        self.assertTrue(any("'beta'" in msg for msg in messages), messages)

    def test_empty_string_in_earlier_arg_tuple_does_not_leak_later_placeholder_name(self):
        # Empty string literals inside an earlier tuple must not corrupt bracket depth for later keys.
        src = 'fn f() { let _ = tk_args(k, &[("hero", h), ("map", m.unwrap_or("")), ("count", &c)]); }'
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "a.rs"
            p.write_text(src, encoding="utf-8")
            self.assertEqual(prose_scan.literals(p), [])

    def test_standalone_i18n_ignore_comment_applies_to_next_line_only(self):
        src = 'fn f(ev: &str) {\n    // i18n-ignore\n    if ev == "match.parsed" {\n        let _ = "Visible";\n    }\n}\n'
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "a.rs"
            p.write_text(src, encoding="utf-8")
            self.assertEqual(prose_scan.literals(p), ["Visible"])


if __name__ == "__main__":
    unittest.main()
