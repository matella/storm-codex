#!/usr/bin/env python3
"""Build the GitHub Pages download site (docs/specs/2026-11-19-github-pages-download.md,
extended by docs/specs/2026-12-07-macos-universal-app-design.md).

Selects the highest published stable desktop version from GitHub Releases, renders
localized static pages for all 12 supported locales from site/index.html and site/i18n/,
and mirrors the release's desktop updater manifest. If the download, catalog, or manifest
metadata is inconsistent, the live build fails before publishing anything.

Usage: build-pages.py --repo OWNER/NAME --out DIR [--release-json FILE]
Env: GITHUB_TOKEN (optional, raises the API rate limit).
Python standard library only.
"""

from __future__ import annotations

import argparse
import base64
import html
import json
import os
import re
import shutil
import sys
import urllib.error
import urllib.request
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Sequence
from xml.sax.saxutils import escape as xml_escape

ROOT = Path(__file__).resolve().parent.parent
SITE_DIR = ROOT / "site"
I18N_DIR = SITE_DIR / "i18n"
ICON = ROOT / "desktop" / "icons" / "128x128.png"
BATTLEGROUND = SITE_DIR / "battleground.jpg"
VERSION_PART = r"(?:0|[1-9][0-9]*)"
TAG_RE = re.compile(rf"desktop-v({VERSION_PART}\.{VERSION_PART}\.{VERSION_PART})")
PLACEHOLDER_RE = re.compile(r"\{\{[A-Z0-9_]+\}\}")
API_TIMEOUT_S = 30
SUPPORT_URL = "https://buymeacoffee.com/matella"
DEFAULT_BASE_URL = "https://matella.github.io/storm-codex/"
OG_IMAGE_PATH = "replay-preview/fight.jpg"
OG_IMAGE_WIDTH = 640
OG_IMAGE_HEIGHT = 443

# Mirrors web-rs/i18n/manifest.json in order. English is served at root (/);
# the other 11 locales are pre-rendered under /<locale>/.
LOCALES: tuple[tuple[str, str], ...] = (
    ("en", "English"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("es-MX", "Español (Latinoamérica)"),
    ("it", "Italiano"),
    ("pl", "Polski"),
    ("pt-BR", "Português (Brasil)"),
    ("ru", "Русский"),
    ("ko", "한국어"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
)

OG_LOCALES: dict[str, str] = {
    "en": "en_US",
    "fr": "fr_FR",
    "de": "de_DE",
    "es": "es_ES",
    "es-MX": "es_MX",
    "it": "it_IT",
    "pl": "pl_PL",
    "pt-BR": "pt_BR",
    "ru": "ru_RU",
    "ko": "ko_KR",
    "zh-Hans": "zh_CN",
    "zh-Hant": "zh_TW",
}

SUBPAGES: tuple[dict[str, str], ...] = (
    {
        "slug": "replay-analyzer",
        "template": "pages/replay-analyzer.html",
        "title": "HotS Replay Analyzer & 2D Viewer — Storm Codex",
        "description": (
            "Analyze Heroes of the Storm .StormReplay files locally with a native Rust parser, "
            "interactive 2D replay viewer, per-tier talent builder, hero matchups, death heatmaps, "
            "party stack tracking, Storm League rank chart, and WebM clip export."
        ),
        "crumb": "Replay Analyzer",
        "og_type": "website",
        "kind": "SoftwareApplication",
        "og_image": "replay-preview/fight.jpg",
        "og_alt": "Replay 2D showing both teams clashing on Hanamura Temple",
    },
    {
        "slug": "obs-overlays",
        "template": "pages/obs-overlays.html",
        "title": "HotS OBS Overlays & Cast Control Room — Storm Codex",
        "description": (
            "Add built-in Heroes of the Storm OBS Studio browser sources including /queue, /ticker, "
            "/recap, /goal, /nemesis, a visual /overlay-builder, /cast control room, and /companion "
            "pre-game party stacks."
        ),
        "crumb": "OBS Overlays",
        "og_type": "website",
        "kind": "SoftwareApplication",
        "og_image": "replay-preview/takedown.jpg",
        "og_alt": "Replay 2D on Hanamura Temple showing live takedown tracking for Heroes of the Storm",
    },
    {
        "slug": "self-hosting",
        "template": "pages/self-hosting.html",
        "title": "Self-Hosting Storm Codex & Low-RAM VPS Guide",
        "description": (
            "Self-host Storm Codex on Linux or a 1–2 GB RAM VPS using Docker Compose, prebuilt GHCR "
            "images, ADMIN_TOKEN auth, Caddy or Cloudflare Tunnel HTTPS, and X-Robots-Tag noindex "
            "privacy headers."
        ),
        "crumb": "Self-Hosting Guide",
        "og_type": "article",
        "kind": "TechArticle",
        "og_image": "replay-preview/start.jpg",
        "og_alt": "Storm Codex Heroes of the Storm replay viewer overview on Hanamura Temple",
    },
)


class BuildError(Exception):
    """A failure that must stop the deployment (never rendered as the empty state)."""


@dataclass(frozen=True)
class Stable:
    version: str
    url: str
    size_bytes: int
    published: str  # YYYY-MM-DD
    notes_url: str
    macos_url: str | None = None
    macos_size_bytes: int | None = None


def load_catalogs(i18n_dir: Path = I18N_DIR) -> dict[str, dict[str, str]]:
    """Load and validate all 12 locale catalogs against en.json."""
    catalogs: dict[str, dict[str, str]] = {}
    for code, _ in LOCALES:
        path = i18n_dir / f"{code}.json"
        if not path.is_file():
            raise BuildError(f"missing site i18n catalog {path.name}")
        try:
            raw = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError) as error:
            raise BuildError(f"invalid site i18n catalog {path.name}: {error}") from error
        if not isinstance(raw, dict) or not all(
            isinstance(k, str) and isinstance(v, str) and v.strip() for k, v in raw.items()
        ):
            raise BuildError(f"site i18n catalog {path.name} must map keys to non-empty strings")
        catalogs[code] = raw

    en_keys = set(catalogs["en"])
    for code, cat in catalogs.items():
        if code == "en":
            continue
        keys = set(cat)
        missing = sorted(en_keys - keys)
        extra = sorted(keys - en_keys)
        if missing or extra:
            raise BuildError(
                f"site i18n catalog {code}.json key mismatch (missing={missing}, extra={extra})"
            )
    return catalogs


def fetch_latest(repo: str, token: str | None) -> dict | None:
    """Select by desktop version, independent of whichever GitHub release is marked Latest."""
    headers = {"Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    candidates: list[tuple[tuple[int, ...], dict]] = []
    page = 1
    while True:
        req = urllib.request.Request(
            f"https://api.github.com/repos/{repo}/releases?per_page=100&page={page}",
            headers=headers,
        )
        try:
            with urllib.request.urlopen(req, timeout=API_TIMEOUT_S) as resp:
                releases = json.load(resp)
                more = 'rel="next"' in resp.headers.get("Link", "")
        except (urllib.error.URLError, TimeoutError, ValueError) as e:
            raise BuildError(f"cannot read GitHub releases: {e}") from e
        if not isinstance(releases, list):
            raise BuildError("expected a GitHub release list")
        for release in releases:
            if release.get("draft") or release.get("prerelease") or not release.get("published_at"):
                continue
            tag = TAG_RE.fullmatch(str(release.get("tag_name", "")))
            if tag:
                candidates.append((tuple(map(int, tag[1].split("."))), release))
        if not more:
            break
        page += 1
    return max(candidates, key=lambda pair: pair[0])[1] if candidates else None


def read_asset(url: str, cap: int) -> bytes:
    request = urllib.request.Request(url, headers={"User-Agent": "Storm-Codex-Pages"})
    try:
        with urllib.request.urlopen(request, timeout=API_TIMEOUT_S) as response:
            if not response.geturl().startswith("https://"):
                raise BuildError("release asset must be served over HTTPS")
            data = response.read(cap + 1)
    except (urllib.error.URLError, TimeoutError) as error:
        raise BuildError(f"cannot retrieve desktop release metadata: {error}") from error
    if len(data) > cap:
        raise BuildError("desktop release metadata exceeds the size limit")
    return data


def _validate_minisign(signature: str) -> None:
    try:
        header, payload, comment, seal = base64.b64decode(signature, validate=True).splitlines()
        packet = base64.b64decode(payload, validate=True)
        global_signature = base64.b64decode(seal, validate=True)
    except ValueError as error:
        raise BuildError("installer signature is malformed") from error
    if (
        not header.startswith(b"untrusted comment: ")
        or not comment.startswith(b"trusted comment: ")
        or len(packet) != 74
        or packet[:2] not in (b"ED", b"Ed")
        or len(global_signature) != 64
    ):
        raise BuildError("installer signature is malformed")


def validate_manifest(
    manifest: dict,
    stable: Stable,
    signature: str,
    macos_tar_url: str | None = None,
    macos_signature: str | None = None,
) -> None:
    if manifest.get("version") != stable.version:
        raise BuildError("updater manifest does not match the installer version")
    platforms = manifest.get("platforms")
    if not isinstance(platforms, dict) or "windows-x86_64" not in platforms:
        raise BuildError("updater manifest is missing the Windows installer")
    # Tauri's NSIS client prefers the installer-specific entry when both are present.
    for target in ("windows-x86_64", "windows-x86_64-nsis"):
        if target in platforms:
            platform = platforms[target]
            if (
                not isinstance(platform, dict)
                or platform.get("url") != stable.url
                or platform.get("signature") != signature
            ):
                raise BuildError(f"updater target {target} does not match the published installer and signature")
    _validate_minisign(signature)

    has_macos_platform = any(t in platforms for t in ("darwin-aarch64", "darwin-x86_64"))
    if stable.macos_url is not None or has_macos_platform:
        if not macos_tar_url or not macos_signature:
            raise BuildError("updater manifest or release is missing macOS updater metadata")
        for target in ("darwin-aarch64", "darwin-x86_64"):
            if target not in platforms:
                raise BuildError(f"updater manifest is missing {target}")
            platform = platforms[target]
            if (
                not isinstance(platform, dict)
                or platform.get("url") != macos_tar_url
                or platform.get("signature") != macos_signature
            ):
                raise BuildError(f"updater target {target} does not match the published macOS archive and signature")
        _validate_minisign(macos_signature)


def fetch_manifest(repo: str, release: dict, stable: Stable) -> dict:
    base = f"https://github.com/{repo}/releases/download/desktop-v{stable.version}/"
    win_name = f"StormCodex_{stable.version}_x64-setup.exe"
    assets = release.get("assets") or []
    required = [win_name, win_name + ".sig", "latest.json"]
    macos_tar_name: str | None = None
    if stable.macos_url is not None:
        macos_tar_name = f"StormCodex_{stable.version}_universal.app.tar.gz"
        required.extend(
            [
                f"StormCodex_{stable.version}_universal.dmg",
                macos_tar_name,
                macos_tar_name + ".sig",
            ]
        )
    for asset_name in required:
        urls = [asset.get("browser_download_url") for asset in assets if asset.get("name") == asset_name]
        if urls != [base + asset_name]:
            raise BuildError(f"unexpected or missing release asset {asset_name}")
    try:
        signature = read_asset(base + win_name + ".sig", 8192).decode("ascii").strip()
        macos_tar_url = (base + macos_tar_name) if macos_tar_name else None
        macos_sig = (
            read_asset(base + macos_tar_name + ".sig", 8192).decode("ascii").strip()
            if macos_tar_name
            else None
        )
        manifest = json.loads(read_asset(base + "latest.json", 65536))
        validate_manifest(manifest, stable, signature, macos_tar_url, macos_sig)
    except (UnicodeError, ValueError, AttributeError) as error:
        raise BuildError("invalid desktop updater metadata") from error
    return manifest


def select_stable(release: dict | None) -> tuple[Stable | None, str]:
    """The installer(s) to offer, or None with the reason it is not offered."""
    if release is None:
        return None, "no published release"
    if release.get("draft") or release.get("prerelease"):
        return None, "latest release is a draft or prerelease"
    m = TAG_RE.fullmatch(str(release.get("tag_name", "")))
    if not m:
        return None, f"latest release tag {release.get('tag_name')!r} is not desktop-vX.Y.Z"
    version = m.group(1)
    all_assets = release.get("assets") or []
    win_name = f"StormCodex_{version}_x64-setup.exe"
    win_assets = [a for a in all_assets if a.get("name") == win_name]
    if len(win_assets) != 1:
        return None, f"expected exactly one asset {win_name}, found {len(win_assets)}"
    win = win_assets[0]
    url = str(win.get("browser_download_url", ""))
    if not url.startswith("https://github.com/"):
        return None, f"unexpected installer URL {url!r}"

    mac_name = f"StormCodex_{version}_universal.dmg"
    mac_assets = [a for a in all_assets if a.get("name") == mac_name]
    if len(mac_assets) > 1:
        return None, f"expected at most one asset {mac_name}, found {len(mac_assets)}"
    macos_url: str | None = None
    macos_size: int | None = None
    if len(mac_assets) == 1:
        mac = mac_assets[0]
        candidate = str(mac.get("browser_download_url", ""))
        if not candidate.startswith("https://github.com/"):
            return None, f"unexpected macOS installer URL {candidate!r}"
        macos_url = candidate
        macos_size = int(mac.get("size") or 0)

    published = str(release.get("published_at") or "")
    try:
        day = datetime.strptime(published[:10], "%Y-%m-%d").strftime("%Y-%m-%d")
    except ValueError:
        return None, f"invalid published_at {published!r}"
    return (
        Stable(
            version=version,
            url=url,
            size_bytes=int(win.get("size") or 0),
            published=day,
            notes_url=str(release.get("html_url") or ""),
            macos_url=macos_url,
            macos_size_bytes=macos_size,
        ),
        "ok",
    )


def _fmt_escaped(template: str, **values: str) -> str:
    """Format a catalog template with every argument HTML-escaped."""
    return html.escape(template).format(**{k: html.escape(v) for k, v in values.items()})


def _fmt_strong(template: str, **strong_values: str) -> str:
    """Format a catalog template wrapping named values in <strong> after HTML-escaping."""
    return html.escape(template).format(
        **{k: f"<strong>{html.escape(v)}</strong>" for k, v in strong_values.items()}
    )


def _default_base_url(repo: str) -> str:
    owner, _, name = repo.partition("/")
    if not owner or not name:
        return DEFAULT_BASE_URL
    return f"https://{owner.lower()}.github.io/{name}/"


def normalize_base_url(base_url: str) -> str:
    cleaned = base_url.strip()
    if not cleaned or not cleaned.startswith(("https://", "http://")):
        raise BuildError(f"base URL must start with https:// or http:// (got {base_url!r})")
    if any(ch in cleaned for ch in ("\r", "\n", " ", "\t")):
        raise BuildError(f"base URL contains whitespace (got {base_url!r})")
    return cleaned if cleaned.endswith("/") else cleaned + "/"


def _locale_url(base_url: str, locale: str) -> str:
    return base_url if locale == "en" else f"{base_url}{locale}/"


def _render_hreflang(base_url: str) -> str:
    esc = html.escape
    lines = []
    for code, _ in LOCALES:
        href = _locale_url(base_url, code)
        lines.append(f'  <link rel="alternate" hreflang="{esc(code)}" href="{esc(href)}">')
    lines.append(f'  <link rel="alternate" hreflang="x-default" href="{esc(base_url)}">')
    return "\n".join(lines)


def _render_og_locale_alternates(active: str) -> str:
    esc = html.escape
    lines = []
    for code, _ in LOCALES:
        if code == active:
            continue
        lines.append(f'  <meta property="og:locale:alternate" content="{esc(OG_LOCALES[code])}">')
    return "\n".join(lines)


def _json_ld_script(payload: dict) -> str:
    encoded = (
        json.dumps(payload, ensure_ascii=False)
        .replace("<", "\\u003c")
        .replace(">", "\\u003e")
        .replace("&", "\\u0026")
    )
    return f'  <script type="application/ld+json">{encoded}</script>'


def _render_json_ld(
    repo_url: str,
    releases_url: str,
    canonical_url: str,
    og_image_url: str,
    stable: Stable | None,
    locale: str,
    catalog: dict[str, str],
) -> str:
    app_data: dict = {
        "@context": "https://schema.org",
        "@type": "SoftwareApplication",
        "name": "Storm Codex",
        "applicationCategory": "GameApplication",
        "applicationSubCategory": "UtilitiesApplication",
        "operatingSystem": "Windows, macOS",
        "url": canonical_url,
        "description": catalog["description"],
        "inLanguage": locale,
        "image": og_image_url,
        "isAccessibleForFree": True,
        "license": "https://opensource.org/licenses/MIT",
        "offers": {
            "@type": "Offer",
            "price": "0",
            "priceCurrency": "USD",
        },
        "publisher": {
            "@type": "Organization",
            "name": "Storm Codex",
            "url": repo_url,
        },
        "sameAs": [repo_url],
    }
    if stable is not None:
        notes = stable.notes_url if stable.notes_url.startswith("https://github.com/") else releases_url
        app_data["softwareVersion"] = stable.version
        app_data["datePublished"] = stable.published
        app_data["downloadUrl"] = stable.url
        app_data["releaseNotes"] = notes
    else:
        app_data["downloadUrl"] = releases_url

    faq_entities = [
        {
            "@type": "Question",
            "name": catalog[f"faq_{idx}_q"],
            "acceptedAnswer": {
                "@type": "Answer",
                "text": catalog[f"faq_{idx}_a"],
            },
        }
        for idx in range(1, 6)
    ]
    faq_data = {
        "@context": "https://schema.org",
        "@type": "FAQPage",
        "inLanguage": locale,
        "mainEntity": faq_entities,
    }
    return "\n".join((_json_ld_script(app_data), _json_ld_script(faq_data)))


def _render_subpage_json_ld(
    spec: dict[str, str],
    repo_url: str,
    releases_url: str,
    base_url: str,
    canonical_url: str,
    og_image_url: str,
    stable: Stable | None,
    lastmod: str,
) -> str:
    breadcrumb = {
        "@context": "https://schema.org",
        "@type": "BreadcrumbList",
        "itemListElement": [
            {
                "@type": "ListItem",
                "position": 1,
                "name": "Storm Codex",
                "item": base_url,
            },
            {
                "@type": "ListItem",
                "position": 2,
                "name": spec["crumb"],
                "item": canonical_url,
            },
        ],
    }
    if spec["kind"] == "TechArticle":
        primary: dict = {
            "@context": "https://schema.org",
            "@type": "TechArticle",
            "headline": spec["title"],
            "description": spec["description"],
            "url": canonical_url,
            "image": og_image_url,
            "dateModified": lastmod,
            "inLanguage": "en",
            "author": {
                "@type": "Organization",
                "name": "Storm Codex",
                "url": repo_url,
            },
            "publisher": {
                "@type": "Organization",
                "name": "Storm Codex",
                "url": repo_url,
            },
            "mainEntityOfPage": canonical_url,
        }
    else:
        primary = {
            "@context": "https://schema.org",
            "@type": "SoftwareApplication",
            "name": "Storm Codex",
            "applicationCategory": "GameApplication",
            "applicationSubCategory": "UtilitiesApplication",
            "operatingSystem": "Windows, macOS",
            "url": canonical_url,
            "description": spec["description"],
            "inLanguage": "en",
            "image": og_image_url,
            "isAccessibleForFree": True,
            "license": "https://opensource.org/licenses/MIT",
            "offers": {
                "@type": "Offer",
                "price": "0",
                "priceCurrency": "USD",
            },
            "publisher": {
                "@type": "Organization",
                "name": "Storm Codex",
                "url": repo_url,
            },
            "sameAs": [repo_url],
        }
        if stable is not None:
            notes = stable.notes_url if stable.notes_url.startswith("https://github.com/") else releases_url
            primary["softwareVersion"] = stable.version
            primary["datePublished"] = stable.published
            primary["downloadUrl"] = stable.url
            primary["releaseNotes"] = notes
        else:
            primary["downloadUrl"] = releases_url
    return "\n".join((_json_ld_script(breadcrumb), _json_ld_script(primary)))


def render_subpage(
    template: str,
    spec: dict[str, str],
    repo: str,
    stable: Stable | None,
    base_url: str,
    lastmod: str,
) -> str:
    esc = html.escape
    normalized_base = normalize_base_url(base_url)
    canonical_url = f"{normalized_base}{spec['slug']}/"
    og_image_url = f"{normalized_base}{spec['og_image']}"
    repo_url = f"https://github.com/{repo}"
    releases_url = f"{repo_url}/releases"
    version_suffix = f" (v{stable.version})" if stable is not None else ""
    replacements = {
        "{{TITLE}}": esc(spec["title"]),
        "{{DESCRIPTION}}": esc(spec["description"]),
        "{{CANONICAL_URL}}": esc(canonical_url),
        "{{OG_TYPE}}": esc(spec["og_type"]),
        "{{OG_IMAGE_URL}}": esc(og_image_url),
        "{{OG_IMAGE_WIDTH}}": str(OG_IMAGE_WIDTH),
        "{{OG_IMAGE_HEIGHT}}": str(OG_IMAGE_HEIGHT),
        "{{OG_IMAGE_ALT}}": esc(spec["og_alt"]),
        "{{JSON_LD}}": _render_subpage_json_ld(
            spec,
            repo_url,
            releases_url,
            normalized_base,
            canonical_url,
            og_image_url,
            stable,
            lastmod,
        ),
        "{{ASSET_PREFIX}}": "../",
        "{{VERSION_SUFFIX}}": esc(version_suffix),
        "{{REPO_URL}}": esc(repo_url),
        "{{RELEASES_URL}}": esc(releases_url),
        "{{SUPPORT_URL}}": esc(SUPPORT_URL),
    }
    out = template
    for key, val in replacements.items():
        out = out.replace(key, val)
    leftover = PLACEHOLDER_RE.findall(out)
    if leftover:
        raise BuildError(f"unreplaced template placeholders for {spec['slug']}: {sorted(set(leftover))}")
    return out


def render_robots(base_url: str) -> str:
    normalized = normalize_base_url(base_url)
    return f"User-agent: *\nAllow: /\n\nSitemap: {normalized}sitemap.xml\n"


def render_sitemap(
    base_url: str,
    lastmod: str,
    extra_paths: Sequence[str] = (),
) -> str:
    normalized = normalize_base_url(base_url)
    esc = lambda value: xml_escape(value, {'"': "&quot;"})
    alt_links = [
        f'    <xhtml:link rel="alternate" hreflang="{esc(code)}" href="{esc(_locale_url(normalized, code))}"/>'
        for code, _ in LOCALES
    ]
    alt_links.append(f'    <xhtml:link rel="alternate" hreflang="x-default" href="{esc(normalized)}"/>')

    url_blocks: list[str] = []
    for code, _ in LOCALES:
        loc = _locale_url(normalized, code)
        block_lines = [
            "  <url>",
            f"    <loc>{esc(loc)}</loc>",
            f"    <lastmod>{esc(lastmod)}</lastmod>",
            *alt_links,
            "  </url>",
        ]
        url_blocks.append("\n".join(block_lines))

    for rel_path in extra_paths:
        clean_path = rel_path.lstrip("/")
        loc = f"{normalized}{clean_path}"
        block_lines = [
            "  <url>",
            f"    <loc>{esc(loc)}</loc>",
            f"    <lastmod>{esc(lastmod)}</lastmod>",
            "  </url>",
        ]
        url_blocks.append("\n".join(block_lines))

    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"\n'
        '        xmlns:xhtml="http://www.w3.org/1999/xhtml">\n'
        + "\n".join(url_blocks)
        + "\n</urlset>\n"
    )


def _render_lang_switcher(active: str, asset_prefix: str, label: str) -> str:
    esc = html.escape
    active_name = dict(LOCALES)[active]
    items = []
    for code, native_name in LOCALES:
        href = (asset_prefix or "./") if code == "en" else f"{asset_prefix}{code}/"
        current = ' aria-current="page"' if code == active else ""
        items.append(
            f'<li><a href="{esc(href)}" lang="{esc(code)}" data-lang-pick="{esc(code)}"{current}>'
            f"{esc(native_name)}</a></li>"
        )
    return (
        f'<details class="lang-menu">'
        f'<summary aria-label="{esc(label)}">{esc(active_name)}</summary>'
        f'<ul class="lang-list">{"".join(items)}</ul>'
        f"</details>"
    )


def render(
    template: str,
    repo: str,
    stable: Stable | None,
    locale: str = "en",
    catalog: dict[str, str] | None = None,
    base_url: str | None = None,
) -> str:
    esc = html.escape
    if catalog is None:
        catalog = load_catalogs()[locale]
    normalized_base = normalize_base_url(base_url if base_url is not None else _default_base_url(repo))
    canonical_url = _locale_url(normalized_base, locale)
    og_image_url = f"{normalized_base}{OG_IMAGE_PATH}"
    repo_url = f"https://github.com/{repo}"
    releases_url = f"{repo_url}/releases"
    asset_prefix = "" if locale == "en" else "../"
    root_attr = ' data-root="1"' if locale == "en" else ""
    has_dual = bool(stable is not None and stable.macos_url is not None and stable.macos_size_bytes is not None)

    if stable is None:
        empty_meta = html.escape(catalog["empty_meta"]).format(
            releases_link=f'<a href="{esc(releases_url)}">{esc(catalog["github_releases"])}</a>'
        )
        block = (
            f'<p class="status">{esc(catalog["empty_status"])}</p>\n'
            f'      <p class="meta">{empty_meta}</p>'
        )
    else:
        win_mb = f"{stable.size_bytes / 1_000_000:.0f}"
        notes = stable.notes_url if stable.notes_url.startswith("https://github.com/") else releases_url
        notes_link = f'<a href="{esc(notes)}">{esc(catalog["release_notes"])}</a>'
        if has_dual:
            assert stable.macos_url is not None and stable.macos_size_bytes is not None
            mac_mb = f"{stable.macos_size_bytes / 1_000_000:.0f}"
            meta_all = _fmt_escaped(
                catalog["meta_dual"],
                version=stable.version,
                published=stable.published,
                win_mb=win_mb,
                mac_mb=mac_mb,
            )
            meta_win = _fmt_escaped(
                catalog["meta_single"],
                version=stable.version,
                published=stable.published,
                size_mb=win_mb,
            )
            meta_mac = _fmt_escaped(
                catalog["meta_single"],
                version=stable.version,
                published=stable.published,
                size_mb=mac_mb,
            )
            alt_mac = html.escape(catalog["alt_for_macos"]).format(
                link=f'<a href="{esc(stable.macos_url)}">{_fmt_escaped(catalog["alt_macos_link"], mac_mb=mac_mb)}</a>'
            )
            alt_win = html.escape(catalog["alt_for_windows"]).format(
                link=f'<a href="{esc(stable.url)}">{_fmt_escaped(catalog["alt_windows_link"], win_mb=win_mb)}</a>'
            )
            block = (
                '<div class="cta-buttons">\n'
                f'        <a class="download dl-win" href="{esc(stable.url)}">{esc(catalog["download_windows"])}</a>\n'
                f'        <a class="download secondary dl-mac" href="{esc(stable.macos_url)}">{esc(catalog["download_macos"])}</a>\n'
                "      </div>\n"
                f'      <p class="meta meta-all">{meta_all} · {notes_link}</p>\n'
                f'      <p class="meta meta-win">{meta_win} · {notes_link}</p>\n'
                f'      <p class="meta meta-mac">{meta_mac} · {notes_link}</p>\n'
                f'      <p class="alt-os alt-os-mac">{alt_mac}</p>\n'
                f'      <p class="alt-os alt-os-win">{alt_win}</p>'
            )
        else:
            meta_single = _fmt_escaped(
                catalog["meta_single"],
                version=stable.version,
                published=stable.published,
                size_mb=win_mb,
            )
            block = (
                f'<a class="download" href="{esc(stable.url)}">{esc(catalog["download_windows"])}</a>\n'
                f'      <p class="meta">{meta_single} · {notes_link}</p>'
            )

    req_all = _fmt_strong(
        catalog["req_all"],
        win_steps=catalog["req_win_steps"],
        mac_steps=catalog["req_mac_steps"],
    )
    if has_dual:
        req_win = _fmt_strong(catalog["req_win"], win_steps=catalog["req_win_steps"])
        req_mac = _fmt_strong(catalog["req_mac"], mac_steps=catalog["req_mac_steps"])
        install_req = (
            f'<p class="install-requirements req-all">{req_all}</p>\n'
            f'        <p class="install-requirements req-win">{req_win}</p>\n'
            f'        <p class="install-requirements req-mac">{req_mac}</p>'
        )
    else:
        install_req = f'<p class="install-requirements req-all">{req_all}</p>'

    replacements = {
        "{{LANG}}": esc(locale),
        "{{ROOT_ATTR}}": root_attr,
        "{{TITLE}}": esc(catalog["title"]),
        "{{DESCRIPTION}}": esc(catalog["description"]),
        "{{CANONICAL_URL}}": esc(canonical_url),
        "{{OG_IMAGE_URL}}": esc(og_image_url),
        "{{OG_IMAGE_WIDTH}}": str(OG_IMAGE_WIDTH),
        "{{OG_IMAGE_HEIGHT}}": str(OG_IMAGE_HEIGHT),
        "{{OG_LOCALE}}": esc(OG_LOCALES[locale]),
        "{{OG_LOCALE_ALTERNATES}}": _render_og_locale_alternates(locale),
        "{{HREFLANG_LINKS}}": _render_hreflang(normalized_base),
        "{{JSON_LD}}": _render_json_ld(
            repo_url,
            releases_url,
            canonical_url,
            og_image_url,
            stable,
            locale,
            catalog,
        ),
        "{{ASSET_PREFIX}}": esc(asset_prefix),
        "{{HOME_HREF}}": "./",
        "{{NAV_LABEL}}": esc(catalog["nav_label"]),
        "{{NAV_RELEASES}}": esc(catalog["nav_releases"]),
        "{{NAV_SUPPORT}}": esc(catalog["nav_support"]),
        "{{LANG_SWITCHER}}": _render_lang_switcher(locale, asset_prefix, catalog["lang_label"]),
        "{{DUAL_CLASS}}": " has-dual" if has_dual else "",
        "{{CTA_DUAL_CLASS}}": " cta-dual" if has_dual else "",
        "{{HERO_KICKER}}": esc(catalog["hero_kicker"]),
        "{{HERO_TITLE}}": esc(catalog["hero_title"]),
        "{{HERO_LEAD}}": esc(catalog["hero_lead"]),
        "{{DOWNLOAD}}": block,
        "{{INSTALL_REQUIREMENTS}}": install_req,
        "{{LINK_SAMPLE}}": esc(catalog["link_sample"]),
        "{{LINK_CAPABILITIES}}": esc(catalog["link_capabilities"]),
        "{{LINK_FAQ}}": esc(catalog["link_faq"]),
        "{{LINK_REPLAY_ANALYZER}}": esc(catalog["link_replay_analyzer"]),
        "{{LINK_OBS_OVERLAYS}}": esc(catalog["link_obs_overlays"]),
        "{{LINK_SELF_HOSTING}}": esc(catalog["link_self_hosting"]),
        "{{LINK_OTHER_PLATFORMS}}": esc(catalog["link_other_platforms"]),
        "{{HERO_ART_ALT}}": esc(catalog["hero_art_alt"]),
        "{{HERO_ART_CAPTION}}": esc(catalog["hero_art_caption"]),
        "{{FEAT_1_TITLE}}": esc(catalog["feat_1_title"]),
        "{{FEAT_1_BODY}}": esc(catalog["feat_1_body"]),
        "{{FEAT_2_TITLE}}": esc(catalog["feat_2_title"]),
        "{{FEAT_2_BODY}}": esc(catalog["feat_2_body"]),
        "{{FEAT_3_TITLE}}": esc(catalog["feat_3_title"]),
        "{{FEAT_3_BODY}}": esc(catalog["feat_3_body"]),
        "{{SAMPLE_TITLE}}": esc(catalog["sample_title"]),
        "{{SAMPLE_SUBTITLE}}": esc(catalog["sample_subtitle"]),
        "{{SAMPLE_LEAD}}": esc(catalog["sample_lead"]),
        "{{SAMPLE_LEGEND}}": esc(catalog["sample_legend"]),
        "{{SAMPLE_M1_LABEL}}": esc(catalog["sample_m1_label"]),
        "{{SAMPLE_M2_LABEL}}": esc(catalog["sample_m2_label"]),
        "{{SAMPLE_M3_LABEL}}": esc(catalog["sample_m3_label"]),
        "{{SAMPLE_M1_ALT}}": esc(catalog["sample_m1_alt"]),
        "{{SAMPLE_M1_CAPTION}}": esc(catalog["sample_m1_caption"]),
        "{{SAMPLE_M2_ALT}}": esc(catalog["sample_m2_alt"]),
        "{{SAMPLE_M2_CAPTION}}": esc(catalog["sample_m2_caption"]),
        "{{SAMPLE_M3_ALT}}": esc(catalog["sample_m3_alt"]),
        "{{SAMPLE_M3_CAPTION}}": esc(catalog["sample_m3_caption"]),
        "{{CAP_TITLE}}": esc(catalog["cap_title"]),
        "{{CAP_LEAD}}": esc(catalog["cap_lead"]),
        "{{CAP_ANALYZER_TITLE}}": esc(catalog["cap_analyzer_title"]),
        "{{CAP_ANALYZER_BODY}}": esc(catalog["cap_analyzer_body"]),
        "{{CAP_REPLAY2D_TITLE}}": esc(catalog["cap_replay2d_title"]),
        "{{CAP_REPLAY2D_BODY}}": esc(catalog["cap_replay2d_body"]),
        "{{CAP_OBS_TITLE}}": esc(catalog["cap_obs_title"]),
        "{{CAP_OBS_BODY}}": esc(catalog["cap_obs_body"]),
        "{{CAP_COMPANION_TITLE}}": esc(catalog["cap_companion_title"]),
        "{{CAP_COMPANION_BODY}}": esc(catalog["cap_companion_body"]),
        "{{FAQ_TITLE}}": esc(catalog["faq_title"]),
        "{{FAQ_1_Q}}": esc(catalog["faq_1_q"]),
        "{{FAQ_1_A}}": esc(catalog["faq_1_a"]),
        "{{FAQ_2_Q}}": esc(catalog["faq_2_q"]),
        "{{FAQ_2_A}}": esc(catalog["faq_2_a"]),
        "{{FAQ_3_Q}}": esc(catalog["faq_3_q"]),
        "{{FAQ_3_A}}": esc(catalog["faq_3_a"]),
        "{{FAQ_4_Q}}": esc(catalog["faq_4_q"]),
        "{{FAQ_4_A}}": esc(catalog["faq_4_a"]),
        "{{FAQ_5_Q}}": esc(catalog["faq_5_q"]),
        "{{FAQ_5_A}}": esc(catalog["faq_5_a"]),
        "{{SELFHOST_TITLE}}": esc(catalog["selfhost_title"]),
        "{{SELFHOST_BODY}}": esc(catalog["selfhost_body"]),
        "{{SELFHOST_LINK}}": esc(catalog["selfhost_link"]),
        "{{FOOTER_RELEASES}}": esc(catalog["footer_releases"]),
        "{{FOOTER_SOURCE}}": esc(catalog["footer_source"]),
        "{{FOOTER_SUPPORT}}": esc(catalog["footer_support"]),
        "{{FOOTER_LICENSE}}": esc(catalog["footer_license"]),
        "{{FOOTER_TRADEMARK}}": esc(catalog["footer_trademark"]),
        "{{REPO_URL}}": esc(repo_url),
        "{{RELEASES_URL}}": esc(releases_url),
        "{{SUPPORT_URL}}": esc(SUPPORT_URL),
    }

    out = template
    for key, val in replacements.items():
        out = out.replace(key, val)
    leftover = PLACEHOLDER_RE.findall(out)
    if leftover:
        raise BuildError(f"unreplaced template placeholders for {locale}: {sorted(set(leftover))}")
    return out


def build(
    repo: str,
    out: Path,
    release: dict | None,
    manifest: dict | None = None,
    base_url: str | None = None,
    build_date: str | None = None,
) -> str:
    stable, reason = select_stable(release)
    normalized_base = normalize_base_url(base_url if base_url is not None else _default_base_url(repo))
    lastmod = stable.published if stable is not None else (
        build_date or datetime.now(timezone.utc).strftime("%Y-%m-%d")
    )
    template = (SITE_DIR / "index.html").read_text(encoding="utf-8")
    if "{{DOWNLOAD}}" not in template:
        raise BuildError("site/index.html has no {{DOWNLOAD}} placeholder")
    catalogs = load_catalogs()
    out.mkdir(parents=True, exist_ok=True)
    for code, _ in LOCALES:
        rendered = render(
            template,
            repo,
            stable,
            locale=code,
            catalog=catalogs[code],
            base_url=normalized_base,
        )
        if code == "en":
            (out / "index.html").write_text(rendered, encoding="utf-8")
        else:
            locale_dir = out / code
            locale_dir.mkdir(parents=True, exist_ok=True)
            (locale_dir / "index.html").write_text(rendered, encoding="utf-8")
    for spec in SUBPAGES:
        sub_template_path = SITE_DIR / spec["template"]
        if not sub_template_path.is_file():
            raise BuildError(f"missing site sub-page template {spec['template']}")
        sub_rendered = render_subpage(
            sub_template_path.read_text(encoding="utf-8"),
            spec,
            repo,
            stable,
            normalized_base,
            lastmod,
        )
        sub_dir = out / spec["slug"]
        sub_dir.mkdir(parents=True, exist_ok=True)
        (sub_dir / "index.html").write_text(sub_rendered, encoding="utf-8")
    shutil.copyfile(SITE_DIR / "style.css", out / "style.css")
    shutil.copyfile(SITE_DIR / "platform.js", out / "platform.js")
    shutil.copyfile(ICON, out / "icon.png")
    shutil.copyfile(BATTLEGROUND, out / "battleground.jpg")
    shutil.copytree(SITE_DIR / "replay-preview", out / "replay-preview", dirs_exist_ok=True)
    subpage_paths = tuple(f"{spec['slug']}/" for spec in SUBPAGES)
    (out / "robots.txt").write_text(render_robots(normalized_base), encoding="utf-8")
    (out / "sitemap.xml").write_text(
        render_sitemap(normalized_base, lastmod, extra_paths=subpage_paths),
        encoding="utf-8",
    )
    feed = out / "desktop" / "latest.json"
    if manifest is not None:
        feed.parent.mkdir(exist_ok=True)
        feed.write_text(json.dumps(manifest, ensure_ascii=False) + "\n", encoding="utf-8")
    else:
        feed.unlink(missing_ok=True)
    (out / ".nojekyll").write_text("", encoding="utf-8")
    if not stable:
        return f"no download button: {reason}"
    if stable.macos_url:
        return f"offering {stable.version} ({len(LOCALES)} locales): {stable.url} + {stable.macos_url}"
    return f"offering {stable.version} ({len(LOCALES)} locales): {stable.url}"


def main(argv: list[str]) -> int:
    p = argparse.ArgumentParser(description="Build the GitHub Pages download site.")
    p.add_argument("--repo", required=True)
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--release-json", type=Path, help="render from a saved API response (testing)")
    p.add_argument(
        "--base-url",
        default=DEFAULT_BASE_URL,
        help=f"canonical public site base URL (default: {DEFAULT_BASE_URL})",
    )
    a = p.parse_args(argv)
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", a.repo):
        print(f"invalid --repo {a.repo!r}", file=sys.stderr)
        return 2
    try:
        normalized_base = normalize_base_url(a.base_url)
        manifest = None
        if a.release_json:
            text = a.release_json.read_text(encoding="utf-8").strip()
            release = json.loads(text) if text and text != "null" else None
        else:
            release = fetch_latest(a.repo, os.environ.get("GITHUB_TOKEN"))
            if release is not None:
                stable, reason = select_stable(release)
                if stable is None:
                    raise BuildError(f"latest desktop release is incomplete: {reason}")
                manifest = fetch_manifest(a.repo, release, stable)
        print(build(a.repo, a.out, release, manifest, base_url=normalized_base))
    except BuildError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
