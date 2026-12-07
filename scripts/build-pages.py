#!/usr/bin/env python3
"""Build the GitHub Pages download site (docs/specs/2026-11-19-github-pages-download.md,
extended by docs/specs/2026-12-07-macos-universal-app-design.md).

Selects the highest published stable desktop version from GitHub Releases, renders
site/index.html, and mirrors the release's desktop updater manifest. If the download
or manifest metadata is inconsistent, the live build fails before publishing anything.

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
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE_DIR = ROOT / "site"
ICON = ROOT / "desktop" / "icons" / "128x128.png"
BATTLEGROUND = ROOT / "assets" / "minimaps" / "dragon-shire.jpg"
VERSION_PART = r"(?:0|[1-9][0-9]*)"
TAG_RE = re.compile(rf"desktop-v({VERSION_PART}\.{VERSION_PART}\.{VERSION_PART})")
API_TIMEOUT_S = 30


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


def render(template: str, repo: str, stable: Stable | None) -> str:
    esc = html.escape
    repo_url = f"https://github.com/{repo}"
    releases_url = f"{repo_url}/releases"
    if stable is None:
        block = (
            '<p class="status">No stable desktop installer is published yet.</p>\n'
            f'      <p class="meta">Follow <a href="{esc(releases_url)}">GitHub Releases</a> '
            "for the first public build.</p>"
        )
    else:
        win_mb = stable.size_bytes / 1_000_000
        notes = stable.notes_url if stable.notes_url.startswith("https://github.com/") else releases_url
        if stable.macos_url is not None and stable.macos_size_bytes is not None:
            mac_mb = stable.macos_size_bytes / 1_000_000
            block = (
                '<div class="cta-buttons">\n'
                f'        <a class="download" href="{esc(stable.url)}">Download for Windows (x64)</a>\n'
                f'        <a class="download secondary" href="{esc(stable.macos_url)}">Download for macOS (Universal)</a>\n'
                "      </div>\n"
                f'      <p class="meta">Version {esc(stable.version)} · {esc(stable.published)} · '
                f'Windows {win_mb:.0f} MB · macOS {mac_mb:.0f} MB · '
                f'<a href="{esc(notes)}">Release notes</a></p>'
            )
        else:
            block = (
                f'<a class="download" href="{esc(stable.url)}">Download for Windows (x64)</a>\n'
                f'      <p class="meta">Version {esc(stable.version)} · {esc(stable.published)} · {win_mb:.0f} MB · '
                f'<a href="{esc(notes)}">Release notes</a></p>'
            )
    return (
        template.replace("{{DOWNLOAD}}", block)
        .replace("{{REPO_URL}}", esc(repo_url))
        .replace("{{RELEASES_URL}}", esc(releases_url))
    )


def build(repo: str, out: Path, release: dict | None, manifest: dict | None = None) -> str:
    stable, reason = select_stable(release)
    template = (SITE_DIR / "index.html").read_text(encoding="utf-8")
    if "{{DOWNLOAD}}" not in template:
        raise BuildError("site/index.html has no {{DOWNLOAD}} placeholder")
    out.mkdir(parents=True, exist_ok=True)
    (out / "index.html").write_text(render(template, repo, stable), encoding="utf-8")
    shutil.copyfile(SITE_DIR / "style.css", out / "style.css")
    shutil.copyfile(ICON, out / "icon.png")
    shutil.copyfile(BATTLEGROUND, out / "battleground.jpg")
    shutil.copytree(SITE_DIR / "replay-preview", out / "replay-preview", dirs_exist_ok=True)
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
        return f"offering {stable.version}: {stable.url} + {stable.macos_url}"
    return f"offering {stable.version}: {stable.url}"


def main(argv: list[str]) -> int:
    p = argparse.ArgumentParser(description="Build the GitHub Pages download site.")
    p.add_argument("--repo", required=True)
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--release-json", type=Path, help="render from a saved API response (testing)")
    a = p.parse_args(argv)
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", a.repo):
        print(f"invalid --repo {a.repo!r}", file=sys.stderr)
        return 2
    try:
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
        print(build(a.repo, a.out, release, manifest))
    except BuildError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
