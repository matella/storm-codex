#!/usr/bin/env python3
"""Check that no English string was lost while extracting prose into the catalog.

A baseline string is reachable if it still appears in the live source inventory (prose-scan.py --mode
inventory) or as a value in en.json. One that is in neither was dropped or reworded: reported, exit 1.
A string the scanner no longer calls prose (a filter was added since the baseline was captured, for
example the CSS edge names in core/src/route.rs) is not a lost string: it is listed as reclassified.
The reverse direction (inventory lines the baseline lacks) is expected and never fails.

Usage: python3 scripts/prose-baseline-check.py [--inventory FILE]
Without --inventory the scanner is run over the four front-end crates.
"""
import argparse
import importlib.util
import json
import subprocess
import sys
from pathlib import Path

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


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--baseline", default="web-rs/tests/prose-baseline.txt")
    ap.add_argument("--catalog", default="web-rs/core/i18n/en.json")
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

    missing = [s for s in baseline if s not in live and s not in catalog]
    is_prose = _scanner()._is_prose
    reclassified = [s for s in missing if not is_prose(s)]
    lost = [s for s in missing if is_prose(s)]
    print(f"baseline: {len(baseline)}  in source: {sum(s in live for s in baseline)}  "
          f"moved to catalog: {sum(s not in live and s in catalog for s in baseline)}")
    print(f"reclassified as non-prose: {json.dumps(reclassified, ensure_ascii=False)}")
    print(f"lost: {json.dumps(lost, ensure_ascii=False)}")
    return 1 if lost else 0


if __name__ == "__main__":
    sys.exit(main())
