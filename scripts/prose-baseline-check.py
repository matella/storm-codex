#!/usr/bin/env python3
"""Check that no English string was lost while extracting prose into the catalog.

A baseline string is reachable if it still appears in the live source inventory (prose-scan.py --mode
inventory) or as a value in en.json. One that is in neither was dropped or reworded: reported, exit 1.
A string the scanner no longer calls prose (a filter was added since the baseline was captured, for
example the CSS edge names in core/src/route.rs) is reclassified, and a reclassification is only valid when
the string is listed, with a reason, in web-rs/tests/prose-reclassified.txt (one `string<TAB>reason` per
line). An unlisted one fails like a lost string: otherwise a filter that wrongly drops a real UI string would
make it vanish from the lint and be excused here. The listing is the visible diff of every such decision.
The reverse direction (inventory lines the baseline lacks) is expected and never fails.

Usage: python3 scripts/prose-baseline-check.py [--inventory FILE]
Without --inventory the scanner is run over the four front-end crates.
"""
import argparse
import importlib.util
import json
import re
import subprocess
import sys
from pathlib import Path

_PLACEHOLDER_RE = re.compile(r"\{[^{}]*\}")


def _norm_placeholders(s: str) -> str:
    return _PLACEHOLDER_RE.sub("{}", s)

ROOT = Path(__file__).resolve().parent.parent
SCAN_DIRS = [f"web-rs/{c}/src" for c in ("app", "core", "sources", "overlay")]


def _scanner():
    spec = importlib.util.spec_from_file_location("prose_scan", ROOT / "scripts/prose-scan.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def lines(text: str) -> list[str]:
    # One raw string per line; spaces are significant, so only the line break is removed.
    return [l for l in text.split("\n") if l != ""]


def read_accepted(text: str) -> tuple[dict[str, str], list[str]]:
    """Parse `string<TAB>reason` lines; `#` lines and blanks are ignored. Returns (accepted, problems);
    a line without a tab or with an empty reason is a problem, so every entry carries its why."""
    accepted: dict[str, str] = {}
    problems: list[str] = []
    for n, line in enumerate(text.split("\n"), 1):
        if not line.strip() or (line.startswith("#") and "\t" not in line):
            continue
        string, tab, reason = line.partition("\t")
        if not tab or not reason.strip():
            problems.append(f"line {n}: {line!r} needs `string<TAB>reason`")
        else:
            accepted[string] = reason.strip()
    return accepted, problems


def classify(baseline, live, catalog, accepted, is_prose):
    """Split baseline strings that are in neither source nor catalog into (lost, listed_reclassified,
    unlisted_reclassified, stale_listing).

    A baseline format string (`format!("{} games", n)` or `"{h} was unstoppable"`) extracted to `en.json`
    with named placeholders (`"{count} games"`, `"{hero} was unstoppable"`) counts as moved to catalog
    when the surrounding text and placeholder count match after normalising placeholder names to `{}`.

    A missing string explicitly listed in `accepted` (with a reviewed reason in prose-reclassified.txt)
    counts as listed_reclassified whether it was dropped by shape (`not is_prose`) or by location
    (non-prose function/attribute suppression). Any unlisted missing string still fails."""
    catalog_norm = {_norm_placeholders(v) for v in catalog if "{" in v}
    in_catalog = lambda s: s in catalog or ("{" in s and _norm_placeholders(s) in catalog_norm)
    missing = [s for s in baseline if s not in live and not in_catalog(s)]
    listed = [s for s in missing if s in accepted]
    unlisted = [s for s in missing if s not in accepted and not is_prose(s)]
    lost = [s for s in missing if s not in accepted and is_prose(s)]
    stale = [s for s in accepted if s not in missing]
    return lost, listed, unlisted, stale


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--baseline", default="web-rs/tests/prose-baseline.txt")
    ap.add_argument("--catalog", default="web-rs/i18n/en.json")
    ap.add_argument("--reclassified", default="web-rs/tests/prose-reclassified.txt")
    ap.add_argument("--inventory", help="saved inventory file; default: run prose-scan.py")
    args = ap.parse_args()

    baseline = lines((ROOT / args.baseline).read_text(encoding="utf-8"))
    if args.inventory:
        live_text = Path(args.inventory).read_text(encoding="utf-8")
    else:
        live_text = subprocess.run(
            [sys.executable, str(ROOT / "scripts/prose-scan.py"), "--mode", "inventory", *SCAN_DIRS],
            cwd=ROOT, check=True, capture_output=True, text=True,
        ).stdout
    live = set(lines(live_text))
    catalog = set(json.loads((ROOT / args.catalog).read_text(encoding="utf-8")).values())

    accepted, problems = read_accepted((ROOT / args.reclassified).read_text(encoding="utf-8"))
    lost, listed, unlisted, stale = classify(baseline, live, catalog, accepted, _scanner()._is_prose)
    catalog_norm = {_norm_placeholders(v) for v in catalog if "{" in v}
    in_catalog = lambda s: s in catalog or ("{" in s and _norm_placeholders(s) in catalog_norm)
    print(f"baseline: {len(baseline)}  in source: {sum(s in live for s in baseline)}  "
          f"moved to catalog: {sum(s not in live and in_catalog(s) for s in baseline)}")
    print(f"reclassified, listed in {args.reclassified}: {json.dumps(listed, ensure_ascii=False)}")
    print(f"reclassified, NOT listed (fails): {json.dumps(unlisted, ensure_ascii=False)}")
    print(f"lost (fails): {json.dumps(lost, ensure_ascii=False)}")
    if stale:
        print(f"note: listed but no longer reclassified, safe to delete: {json.dumps(stale, ensure_ascii=False)}")
    for p in problems:
        print(f"{args.reclassified}: {p}")
    return 1 if (lost or unlisted or problems) else 0


if __name__ == "__main__":
    sys.exit(main())
