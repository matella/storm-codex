"""Tests for scripts/build-pages.py. Run: python3 -m unittest discover -s scripts -p 'test_build_pages.py'"""

import base64
import contextlib
import importlib.util
import io
import json
import re
import struct
import sys
import tempfile
import unittest
import urllib.error
import xml.etree.ElementTree as ET
from pathlib import Path
from email.message import Message
from unittest import mock

_SPEC = importlib.util.spec_from_file_location("build_pages", Path(__file__).with_name("build-pages.py"))
assert _SPEC is not None and _SPEC.loader is not None
bp = importlib.util.module_from_spec(_SPEC)
sys.modules["build_pages"] = bp  # dataclasses resolve annotations through sys.modules
_SPEC.loader.exec_module(bp)

REPO = "matella/storm-codex"
BASE = "https://github.com/matella/storm-codex/releases/download/desktop-v0.1.2/"
URL = BASE + "StormCodex_0.1.2_x64-setup.exe"
MAC_DMG_URL = BASE + "StormCodex_0.1.2_universal.dmg"
MAC_TAR_URL = BASE + "StormCodex_0.1.2_universal.app.tar.gz"


def valid_signature(seed: int = 0) -> str:
    return base64.b64encode(
        b"\n".join(
            [
                b"untrusted comment: fixture",
                base64.b64encode(b"ED" + bytes([seed]) * 72),
                b"trusted comment: fixture",
                base64.b64encode(bytes([seed]) * 64),
            ]
        )
    ).decode()


def release(with_macos: bool = False, **over):
    assets = [
        {"name": "StormCodex_0.1.2_x64-setup.exe", "size": 52_400_000, "browser_download_url": URL},
        {"name": "StormCodex_0.1.2_x64-setup.exe.sig", "size": 400, "browser_download_url": URL + ".sig"},
        {"name": "latest.json", "size": 600, "browser_download_url": BASE + "latest.json"},
    ]
    if with_macos:
        assets.extend(
            [
                {"name": "StormCodex_0.1.2_universal.dmg", "size": 98_200_000, "browser_download_url": MAC_DMG_URL},
                {"name": "StormCodex_0.1.2_universal.app.tar.gz", "size": 96_000_000, "browser_download_url": MAC_TAR_URL},
                {"name": "StormCodex_0.1.2_universal.app.tar.gz.sig", "size": 400, "browser_download_url": MAC_TAR_URL + ".sig"},
            ]
        )
    r = {
        "tag_name": "desktop-v0.1.2",
        "draft": False,
        "prerelease": False,
        "published_at": "2026-11-20T10:00:00Z",
        "html_url": "https://github.com/matella/storm-codex/releases/tag/desktop-v0.1.2",
        "assets": assets,
    }
    r.update(over)
    return r


class BuildPagesTest(unittest.TestCase):
    def build(self, rel):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d)
            msg = bp.build(REPO, out, rel)
            page = (out / "index.html").read_text(encoding="utf-8")
            locale_pages = {
                code: (out / code / "index.html").read_text(encoding="utf-8")
                for code, _ in bp.LOCALES
                if code != "en"
            }
            files = sorted(p.name for p in out.iterdir())
        return msg, page, locale_pages, files

    def test_stable_release_offers_the_installer(self):
        msg, page, locale_pages, files = self.build(release())
        self.assertIn("offering 0.1.2", msg)
        self.assertIn(f'class="download" href="{URL}"', page)
        self.assertIn("Version 0.1.2 · 2026-11-20 · 52 MB", page)
        self.assertIn("releases/tag/desktop-v0.1.2", page)
        self.assertIn('href="https://buymeacoffee.com/matella"', page)
        self.assertNotIn("has-dual", page)
        self.assertNotIn("cta-dual", page)
        self.assertIn('data-root="1"', page)
        self.assertNotIn("{{", page)
        expected_files = sorted(
            [
                ".nojekyll",
                "battleground.jpg",
                "icon.png",
                "index.html",
                "platform.js",
                "replay-preview",
                "robots.txt",
                "sitemap.xml",
                "style.css",
            ]
            + [code for code, _ in bp.LOCALES if code != "en"]
            + [spec["slug"] for spec in bp.SUBPAGES]
        )
        self.assertEqual(files, expected_files)
        self.assertEqual(len(locale_pages), 11)
        for code, html_doc in locale_pages.items():
            with self.subTest(locale=code):
                self.assertIn(f'<html lang="{code}">', html_doc)
                self.assertNotIn('data-root="1"', html_doc)
                self.assertIn('src="../platform.js"', html_doc)
                self.assertIn('href="../style.css"', html_doc)
                self.assertIn('src="../replay-preview/fight.jpg"', html_doc)
                self.assertIn(f'data-lang-pick="{code}" aria-current="page"', html_doc)
                self.assertNotIn("{{", html_doc)

    def test_dual_platform_release_offers_os_aware_windows_and_macos(self):
        msg, page, locale_pages, _ = self.build(release(with_macos=True))
        self.assertIn(URL, msg)
        self.assertIn(MAC_DMG_URL, msg)
        self.assertIn('class="hero-copy has-dual"', page)
        self.assertIn('class="cta cta-dual"', page)
        self.assertIn(f'class="download dl-win" href="{URL}">Download for Windows (x64)</a>', page)
        self.assertIn(f'class="download secondary dl-mac" href="{MAC_DMG_URL}">Download for macOS (Universal)</a>', page)
        self.assertIn("Version 0.1.2 · 2026-11-20 · Windows 52 MB · macOS 98 MB", page)
        self.assertIn('class="meta meta-win">Version 0.1.2 · 2026-11-20 · 52 MB', page)
        self.assertIn('class="meta meta-mac">Version 0.1.2 · 2026-11-20 · 98 MB', page)
        self.assertIn(f'class="alt-os alt-os-mac">Also available for <a href="{MAC_DMG_URL}">macOS (Universal, 98 MB)</a>', page)
        self.assertIn(f'class="alt-os alt-os-win">Also available for <a href="{URL}">Windows (x64, 52 MB)</a>', page)
        self.assertIn('class="install-requirements req-win"', page)
        self.assertIn('class="install-requirements req-mac"', page)
        self.assertIn("Télécharger pour macOS (Universel)", locale_pages["fr"])
        self.assertIn("하나무라 사원 · 폭풍 리그", locale_pages["ko"])
        self.assertIn("Le temple d’Hanamura · Ligue des tempêtes", locale_pages["fr"])

    def test_no_release_renders_no_button(self):
        msg, page, _, _ = self.build(None)
        self.assertIn("no published release", msg)
        self.assertIn("No stable desktop installer is published yet.", page)
        self.assertNotIn('class="download', page)

    def test_rejected_releases_render_no_button(self):
        cases = {
            "draft": release(draft=True),
            "prerelease": release(prerelease=True),
            "server tag": release(tag_name="v1.2.0"),
            "missing installer": release(assets=[]),
            "version mismatch": release(tag_name="desktop-v0.1.3"),
            "two installers": release(assets=release()["assets"][:1] * 2),
            "foreign url": release(
                assets=[{"name": "StormCodex_0.1.2_x64-setup.exe", "size": 1, "browser_download_url": "https://evil.example/x.exe"}]
            ),
            "foreign macos url": release(
                assets=[
                    {"name": "StormCodex_0.1.2_x64-setup.exe", "size": 1, "browser_download_url": URL},
                    {"name": "StormCodex_0.1.2_universal.dmg", "size": 1, "browser_download_url": "https://evil.example/x.dmg"},
                ]
            ),
            "bad date": release(published_at="soon"),
        }
        for name, rel in cases.items():
            with self.subTest(name):
                _, page, _, _ = self.build(rel)
                self.assertNotIn('class="download', page)
                self.assertIn("No stable desktop installer", page)

    def test_values_are_escaped(self):
        stable = bp.Stable(
            "0.1.2",
            URL + '?a="><script>',
            1,
            "2026-11-20",
            'https://github.com/x/"y',
            MAC_DMG_URL + '?b="><script>',
            2,
        )
        page = bp.render("{{DOWNLOAD}}", REPO, stable)
        self.assertNotIn("<script>", page)
        self.assertIn("&quot;&gt;&lt;script&gt;", page)

    def test_catalog_validation_rejects_key_mismatch(self):
        catalogs = bp.load_catalogs()
        self.assertEqual(len(catalogs), 12)
        with tempfile.TemporaryDirectory() as d:
            tmp = Path(d)
            for code, data in catalogs.items():
                payload = dict(data)
                if code == "fr":
                    payload.pop("title")
                (tmp / f"{code}.json").write_text(json.dumps(payload), encoding="utf-8")
            with self.assertRaises(bp.BuildError):
                bp.load_catalogs(tmp)

    def test_desktop_release_ignores_newer_server_releases_and_prereleases(self):
        def response(items, link=""):
            stream = io.BytesIO(json.dumps(items).encode())
            stream.headers = {"Link": link}
            return stream

        first = response([
            release(tag_name="v5.1.0"),
            release(tag_name="desktop-v0.1.99", prerelease=True),
            release(tag_name="desktop-v0.1.9"),
            release(tag_name="desktop-v0.09.99"),
        ], '<https://api.github.com/example?page=2>; rel="next"')
        second = response([release(tag_name="desktop-v0.1.12"), release(tag_name="desktop-v0.1.22", draft=True)])
        with mock.patch.object(bp.urllib.request, "urlopen", side_effect=[first, second]) as api:
            choice = bp.fetch_latest(REPO, None)
            self.assertEqual(choice["tag_name"], "desktop-v0.1.12")
            self.assertTrue(api.call_args.args[0].full_url.endswith("page=2"))

    def test_manifest_matches_published_signature_and_installer(self):
        signature = valid_signature(1)
        manifest = {"version": "0.1.2", "platforms": {"windows-x86_64": {"signature": signature, "url": URL}}}
        stable, _ = bp.select_stable(release())
        with mock.patch.object(bp, "read_asset", side_effect=[signature.encode(), json.dumps(manifest).encode()]):
            self.assertEqual(bp.fetch_manifest(REPO, release(), stable), manifest)
        with self.assertRaises(bp.BuildError):
            bp.validate_manifest({**manifest, "version": "0.1.1"}, stable, signature)
        with self.assertRaises(bp.BuildError):
            bp.validate_manifest(manifest, stable, "wrong")
        platform = manifest["platforms"]["windows-x86_64"]
        for field, wrong in (("url", URL + ".old"), ("signature", "stale")):
            with self.subTest(field=field), self.assertRaises(bp.BuildError):
                bp.validate_manifest({**manifest, "platforms": {
                    "windows-x86_64": platform, "windows-x86_64-nsis": {**platform, field: wrong},
                }}, stable, signature)
        incomplete = base64.b64encode(b"untrusted comment: header only").decode()
        with self.assertRaises(bp.BuildError):
            bp.validate_manifest({**manifest, "platforms": {"windows-x86_64": {
                **platform, "signature": incomplete,
            }}}, stable, incomplete)
        with tempfile.TemporaryDirectory() as d:
            bp.build(REPO, Path(d), release(), manifest)
            self.assertEqual(json.loads((Path(d) / "desktop" / "latest.json").read_text()), manifest)

    def test_dual_platform_manifest_validates_both_darwin_targets(self):
        win_sig = valid_signature(1)
        mac_sig = valid_signature(2)
        manifest = {
            "version": "0.1.2",
            "platforms": {
                "windows-x86_64": {"signature": win_sig, "url": URL},
                "darwin-aarch64": {"signature": mac_sig, "url": MAC_TAR_URL},
                "darwin-x86_64": {"signature": mac_sig, "url": MAC_TAR_URL},
            },
        }
        rel = release(with_macos=True)
        stable, _ = bp.select_stable(rel)
        with mock.patch.object(
            bp,
            "read_asset",
            side_effect=[win_sig.encode(), mac_sig.encode(), json.dumps(manifest).encode()],
        ):
            self.assertEqual(bp.fetch_manifest(REPO, rel, stable), manifest)
        # Missing darwin-x86_64 must fail
        missing_intel = {
            "version": "0.1.2",
            "platforms": {
                "windows-x86_64": {"signature": win_sig, "url": URL},
                "darwin-aarch64": {"signature": mac_sig, "url": MAC_TAR_URL},
            },
        }
        with self.assertRaises(bp.BuildError):
            bp.validate_manifest(missing_intel, stable, win_sig, MAC_TAR_URL, mac_sig)
        # Wrong macOS signature must fail
        with self.assertRaises(bp.BuildError):
            bp.validate_manifest(manifest, stable, win_sig, MAC_TAR_URL, win_sig)

    def test_other_api_errors_fail_the_build(self):
        for err in (urllib.error.HTTPError("u", 404, "Not Found", Message(), None),
                    urllib.error.HTTPError("u", 503, "Unavailable", Message(), None), urllib.error.URLError("down")):
            with self.subTest(str(err)), mock.patch.object(bp.urllib.request, "urlopen", side_effect=err):
                with self.assertRaises(bp.BuildError):
                    bp.fetch_latest(REPO, None)


class SiteSeoTest(unittest.TestCase):
    JSON_LD_RE = re.compile(r'<script type="application/ld\+json">(.*?)</script>', re.DOTALL)

    @staticmethod
    def _extract_json_ld(html_doc: str) -> list[dict]:
        blocks = SiteSeoTest.JSON_LD_RE.findall(html_doc)
        return [json.loads(block) for block in blocks]

    def test_robots_and_sitemap_valid_for_all_locales(self):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d)
            bp.build(REPO, out, release(with_macos=True))
            robots = (out / "robots.txt").read_text(encoding="utf-8")
            sitemap_xml = (out / "sitemap.xml").read_text(encoding="utf-8")

        self.assertIn("User-agent: *", robots)
        self.assertIn("Allow: /", robots)
        self.assertIn("Sitemap: https://matella.github.io/storm-codex/sitemap.xml", robots)

        root = ET.fromstring(sitemap_xml)
        ns = {
            "sm": "http://www.sitemaps.org/schemas/sitemap/0.9",
            "xhtml": "http://www.w3.org/1999/xhtml",
        }
        urls = root.findall("sm:url", ns)
        self.assertEqual(len(urls), len(bp.LOCALES) + len(bp.SUBPAGES))

        locale_locs = {
            "https://matella.github.io/storm-codex/" if code == "en"
            else f"https://matella.github.io/storm-codex/{code}/"
            for code, _ in bp.LOCALES
        }
        subpage_locs = {
            f"https://matella.github.io/storm-codex/{spec['slug']}/"
            for spec in bp.SUBPAGES
        }
        found_locs = set()
        expected_hreflangs = {code for code, _ in bp.LOCALES} | {"x-default"}
        for url_el in urls:
            loc = url_el.findtext("sm:loc", namespaces=ns)
            lastmod = url_el.findtext("sm:lastmod", namespaces=ns)
            found_locs.add(loc)
            self.assertEqual(lastmod, "2026-11-20")
            links = url_el.findall("xhtml:link", ns)
            if loc in locale_locs:
                self.assertEqual({link.attrib["hreflang"] for link in links}, expected_hreflangs)
            else:
                self.assertEqual(links, [])
        self.assertEqual(found_locs, locale_locs | subpage_locs)

    def test_sitemap_uses_build_date_without_release_and_supports_subpages(self):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d)
            bp.build(REPO, out, None, build_date="2027-02-03")
            sitemap_xml = (out / "sitemap.xml").read_text(encoding="utf-8")

        root = ET.fromstring(sitemap_xml)
        ns = {"sm": "http://www.sitemaps.org/schemas/sitemap/0.9"}
        lastmods = {el.text for el in root.findall("sm:url/sm:lastmod", ns)}
        self.assertEqual(lastmods, {"2027-02-03"})

        with_subpage = bp.render_sitemap(bp.DEFAULT_BASE_URL, "2027-02-03", extra_paths=("guide/",))
        sub_root = ET.fromstring(with_subpage)
        locs = [el.text for el in sub_root.findall("sm:url/sm:loc", ns)]
        self.assertIn("https://matella.github.io/storm-codex/guide/", locs)

    def test_canonical_opengraph_twitter_and_json_ld_across_all_locales(self):
        catalogs = bp.load_catalogs()
        with tempfile.TemporaryDirectory() as d:
            out = Path(d)
            bp.build(REPO, out, release(with_macos=True))
            pages = {
                code: (out / ("index.html" if code == "en" else f"{code}/index.html")).read_text(encoding="utf-8")
                for code, _ in bp.LOCALES
            }
            self.assertTrue((out / bp.OG_IMAGE_PATH).is_file())

        expected_image = f"{bp.DEFAULT_BASE_URL}{bp.OG_IMAGE_PATH}"
        for code, html_doc in pages.items():
            with self.subTest(locale=code):
                expected_url = bp.DEFAULT_BASE_URL if code == "en" else f"{bp.DEFAULT_BASE_URL}{code}/"
                self.assertIn(f'<link rel="canonical" href="{expected_url}">', html_doc)
                self.assertIn('<meta property="og:type" content="website">', html_doc)
                self.assertIn(f'<meta property="og:url" content="{expected_url}">', html_doc)
                self.assertIn(f'<meta property="og:image" content="{expected_image}">', html_doc)
                self.assertIn(f'<meta property="og:image:width" content="{bp.OG_IMAGE_WIDTH}">', html_doc)
                self.assertIn(f'<meta property="og:image:height" content="{bp.OG_IMAGE_HEIGHT}">', html_doc)
                self.assertIn(f'<meta property="og:locale" content="{bp.OG_LOCALES[code]}">', html_doc)
                self.assertIn('<meta name="twitter:card" content="summary_large_image">', html_doc)
                self.assertIn(f'<meta name="twitter:image" content="{expected_image}">', html_doc)
                for anchor in ('id="capabilities"', 'id="replay-analyzer"', 'id="replay-2d"',
                               'id="obs-overlays"', 'id="live-companion"', 'id="faq"'):
                    self.assertIn(anchor, html_doc)

                ld_blocks = self._extract_json_ld(html_doc)
                self.assertEqual(len(ld_blocks), 2)
                app_ld = next(obj for obj in ld_blocks if obj.get("@type") == "SoftwareApplication")
                faq_ld = next(obj for obj in ld_blocks if obj.get("@type") == "FAQPage")

                self.assertEqual(app_ld["@context"], "https://schema.org")
                self.assertEqual(app_ld["name"], "Storm Codex")
                self.assertEqual(app_ld["applicationCategory"], "GameApplication")
                self.assertEqual(app_ld["operatingSystem"], "Windows, macOS")
                self.assertEqual(app_ld["softwareVersion"], "0.1.2")
                self.assertEqual(app_ld["datePublished"], "2026-11-20")
                self.assertEqual(app_ld["downloadUrl"], URL)
                self.assertEqual(app_ld["url"], expected_url)
                self.assertEqual(app_ld["image"], expected_image)
                self.assertEqual(app_ld["description"], catalogs[code]["description"])
                self.assertEqual(app_ld["offers"]["price"], "0")

                self.assertEqual(faq_ld["@context"], "https://schema.org")
                self.assertEqual(faq_ld["inLanguage"], code)
                self.assertEqual(len(faq_ld["mainEntity"]), 5)
                self.assertEqual(faq_ld["mainEntity"][0]["name"], catalogs[code]["faq_1_q"])
                self.assertEqual(faq_ld["mainEntity"][0]["acceptedAnswer"]["text"], catalogs[code]["faq_1_a"])

    def test_json_ld_without_release_falls_back_to_releases_url(self):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d)
            bp.build(REPO, out, None)
            html_doc = (out / "index.html").read_text(encoding="utf-8")
        ld_blocks = self._extract_json_ld(html_doc)
        app_ld = next(obj for obj in ld_blocks if obj.get("@type") == "SoftwareApplication")
        self.assertNotIn("softwareVersion", app_ld)
        self.assertEqual(app_ld["downloadUrl"], f"https://github.com/{REPO}/releases")

    def test_json_ld_escapes_script_closing_sequences(self):
        catalog = dict(bp.load_catalogs()["en"])
        catalog["description"] = 'Safe </script><script>alert(1)</script> & test'
        rendered = bp.render("{{JSON_LD}}", REPO, None, locale="en", catalog=catalog)
        self.assertNotIn("</script><script>", rendered)
        self.assertIn("\\u003c/script\\u003e", rendered)
        ld_blocks = self._extract_json_ld(rendered)
        app_ld = next(obj for obj in ld_blocks if obj.get("@type") == "SoftwareApplication")
        self.assertEqual(app_ld["description"], catalog["description"])

    def test_cli_base_url_flag_default_and_custom_override(self):
        with tempfile.TemporaryDirectory() as d:
            tmp = Path(d)
            rel_file = tmp / "release.json"
            rel_file.write_text(json.dumps(release()), encoding="utf-8")

            out_default = tmp / "out-default"
            with contextlib.redirect_stdout(io.StringIO()):
                rc = bp.main(["--repo", REPO, "--out", str(out_default), "--release-json", str(rel_file)])
            self.assertEqual(rc, 0)
            self.assertIn(
                '<link rel="canonical" href="https://matella.github.io/storm-codex/">',
                (out_default / "index.html").read_text(encoding="utf-8"),
            )

            out_custom = tmp / "out-custom"
            with contextlib.redirect_stdout(io.StringIO()):
                rc = bp.main([
                    "--repo", REPO,
                    "--out", str(out_custom),
                    "--release-json", str(rel_file),
                    "--base-url", "https://stormcodex.example",
                ])
            self.assertEqual(rc, 0)
            custom_html = (out_custom / "index.html").read_text(encoding="utf-8")
            custom_fr = (out_custom / "fr" / "index.html").read_text(encoding="utf-8")
            custom_robots = (out_custom / "robots.txt").read_text(encoding="utf-8")
            custom_sitemap = (out_custom / "sitemap.xml").read_text(encoding="utf-8")

            self.assertIn('<link rel="canonical" href="https://stormcodex.example/">', custom_html)
            self.assertIn('<meta property="og:image" content="https://stormcodex.example/replay-preview/fight.jpg">', custom_html)
            self.assertIn('<link rel="canonical" href="https://stormcodex.example/fr/">', custom_fr)
            self.assertIn("Sitemap: https://stormcodex.example/sitemap.xml", custom_robots)
            self.assertIn("<loc>https://stormcodex.example/fr/</loc>", custom_sitemap)

            out_bad = tmp / "out-bad"
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc_bad = bp.main([
                    "--repo", REPO,
                    "--out", str(out_bad),
                    "--release-json", str(rel_file),
                    "--base-url", "ftp://invalid.example/",
                ])
            self.assertEqual(rc_bad, 1)
            self.assertIn("base URL must start with", stderr.getvalue())

    def test_og_image_matches_actual_jpeg_dimensions(self):
        img_bytes = (bp.SITE_DIR / bp.OG_IMAGE_PATH).read_bytes()
        i = 2
        width = height = None
        while i < len(img_bytes):
            marker = img_bytes[i + 1]
            length = struct.unpack(">H", img_bytes[i + 2 : i + 4])[0]
            if marker in (0xC0, 0xC1, 0xC2):
                height, width = struct.unpack(">HH", img_bytes[i + 5 : i + 9])
                break
            i += 2 + length
        self.assertEqual((width, height), (bp.OG_IMAGE_WIDTH, bp.OG_IMAGE_HEIGHT))

    def test_platform_js_has_no_auto_redirect_for_crawlers(self):
        js = (bp.SITE_DIR / "platform.js").read_text(encoding="utf-8")
        for forbidden in ("location.replace", "location.assign", "location.href", "window.location"):
            self.assertNotIn(forbidden, js)
        self.assertIn("data-lang-pick", js)
        self.assertIn("lang-banner", js)
        self.assertIn("doc.dataset.os", js)

    def test_all_12_locale_catalogs_complete_and_distinct(self):
        catalogs = bp.load_catalogs()
        self.assertEqual(set(catalogs), {code for code, _ in bp.LOCALES})
        self.assertEqual(set(bp.OG_LOCALES), {code for code, _ in bp.LOCALES})
        en_keys = set(catalogs["en"])
        required_new_keys = {
            "link_capabilities", "link_faq",
            "link_replay_analyzer", "link_obs_overlays", "link_self_hosting",
            "cap_title", "cap_lead",
            "cap_analyzer_title", "cap_analyzer_body",
            "cap_replay2d_title", "cap_replay2d_body",
            "cap_obs_title", "cap_obs_body",
            "cap_companion_title", "cap_companion_body",
            "faq_title",
            "faq_1_q", "faq_1_a",
            "faq_2_q", "faq_2_a",
            "faq_3_q", "faq_3_a",
            "faq_4_q", "faq_4_a",
            "faq_5_q", "faq_5_a",
        }
        self.assertTrue(required_new_keys.issubset(en_keys))
        for code, cat in catalogs.items():
            with self.subTest(locale=code):
                self.assertEqual(set(cat), en_keys)
                if code != "en":
                    self.assertNotEqual(cat["cap_title"], catalogs["en"]["cap_title"])
                    self.assertNotEqual(cat["faq_title"], catalogs["en"]["faq_title"])
                    self.assertNotEqual(cat["link_self_hosting"], catalogs["en"]["link_self_hosting"])

    def test_seo_subpages_metadata_content_and_json_ld(self):
        expected_content = {
            "replay-analyzer": (
                "talent builder",
                "hero matchups",
                "Death heatmaps",
                "Party stack tracking",
                "Storm League rank chart",
                "WebM",
            ),
            "obs-overlays": (
                "/queue",
                "/ticker",
                "/recap",
                "/goal",
                "/nemesis",
                "/overlay-builder",
                "/cast",
                "/companion",
            ),
            "self-hosting": (
                "docker compose -f docker-compose.yml -f docker-compose.low-ram.yml up -d",
                "ghcr.io/matella/storm-codex:latest",
                "ADMIN_TOKEN",
                "Caddy",
                "Cloudflare Tunnel",
                "X-Robots-Tag",
                "noindex",
            ),
        }
        custom_base = "https://stormcodex.example/"
        with tempfile.TemporaryDirectory() as d:
            out = Path(d)
            bp.build(REPO, out, release(with_macos=True), base_url=custom_base)
            sitemap_xml = (out / "sitemap.xml").read_text(encoding="utf-8")
            for spec in bp.SUBPAGES:
                slug = spec["slug"]
                with self.subTest(slug=slug):
                    page_path = out / slug / "index.html"
                    self.assertTrue(page_path.is_file())
                    doc = page_path.read_text(encoding="utf-8")
                    canonical = f"{custom_base}{slug}/"
                    og_image = f"{custom_base}{spec['og_image']}"

                    self.assertIn('<html lang="en">', doc)
                    self.assertNotIn("{{", doc)
                    self.assertNotIn('data-root="1"', doc)
                    for forbidden in ("location.replace", "location.assign", "location.href", "window.location", "<script src="):
                        self.assertNotIn(forbidden, doc)
                    self.assertIn("Content-Security-Policy", doc)
                    self.assertIn(f'<link rel="canonical" href="{canonical}">', doc)
                    self.assertIn(f'<meta property="og:url" content="{canonical}">', doc)
                    self.assertIn(f'<meta property="og:image" content="{og_image}">', doc)
                    self.assertIn('<meta property="og:image:width" content="640">', doc)
                    self.assertIn('<meta property="og:image:height" content="443">', doc)
                    self.assertIn('<meta name="twitter:card" content="summary_large_image">', doc)
                    self.assertIn(f'<meta name="twitter:image" content="{og_image}">', doc)
                    self.assertIn(f"<loc>{canonical}</loc>", sitemap_xml)

                    ld_blocks = self._extract_json_ld(doc)
                    self.assertEqual(len(ld_blocks), 2)
                    bc = next(obj for obj in ld_blocks if obj.get("@type") == "BreadcrumbList")
                    self.assertEqual(bc["@context"], "https://schema.org")
                    self.assertEqual(len(bc["itemListElement"]), 2)
                    self.assertEqual(bc["itemListElement"][0]["item"], custom_base)
                    self.assertEqual(bc["itemListElement"][1]["item"], canonical)
                    self.assertEqual(bc["itemListElement"][1]["name"], spec["crumb"])

                    primary = next(obj for obj in ld_blocks if obj.get("@type") == spec["kind"])
                    self.assertEqual(primary["@context"], "https://schema.org")
                    if spec["kind"] == "SoftwareApplication":
                        self.assertEqual(primary["softwareVersion"], "0.1.2")
                        self.assertEqual(primary["downloadUrl"], URL)
                    else:
                        self.assertEqual(primary["dateModified"], "2026-11-20")

                    for phrase in expected_content[slug]:
                        self.assertIn(phrase, doc)

    def test_no_broken_relative_links_or_assets_across_all_pages(self):
        attr_re = re.compile(r'\b(?:href|src)="([^"]+)"')
        id_re = re.compile(r'\bid="([^"]+)"')
        with tempfile.TemporaryDirectory() as d:
            out = Path(d)
            bp.build(REPO, out, release(with_macos=True))
            html_files = [out / "index.html"]
            html_files.extend(out / code / "index.html" for code, _ in bp.LOCALES if code != "en")
            html_files.extend(out / spec["slug"] / "index.html" for spec in bp.SUBPAGES)

            page_ids: dict[Path, set[str]] = {}
            for path in html_files:
                page_ids[path.resolve()] = set(id_re.findall(path.read_text(encoding="utf-8")))

            for path in html_files:
                doc = path.read_text(encoding="utf-8")
                with self.subTest(page=str(path.relative_to(out))):
                    if path.name == "index.html" and path.parent.name not in {s["slug"] for s in bp.SUBPAGES}:
                        prefix = "" if path.parent == out else "../"
                        for spec in bp.SUBPAGES:
                            self.assertIn(f'href="{prefix}{spec["slug"]}/"', doc)
                    for target in attr_re.findall(doc):
                        if target.startswith(("https://", "http://", "mailto:", "data:")):
                            continue
                        rel, _, frag = target.partition("#")
                        if not rel:
                            self.assertIn(frag, page_ids[path.resolve()], f"missing #{frag} in {path}")
                            continue
                        resolved = (path.parent / rel).resolve()
                        if resolved.is_dir():
                            resolved = resolved / "index.html"
                        self.assertTrue(resolved.exists(), f"broken local link {target!r} from {path.relative_to(out)}")
                        if frag:
                            self.assertIn(frag, page_ids[resolved], f"missing #{frag} in {resolved.relative_to(out)}")


if __name__ == "__main__":
    unittest.main()
