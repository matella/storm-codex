#!/usr/bin/env python3
"""Generate the `qps` pseudo-locale catalog from the English one, for manual layout checks.

Every ASCII letter outside a `{placeholder}` is replaced by an accented look-alike, the text is padded
by about 30% with repeated vowels (French runs 15-20% longer than English, so 130% is the margin) and
wrapped in brackets. A clipped bracket then shows truncation, an unaccented glyph shows a hardcoded
string, and a stretched label shows a fixed width.

`qps` is a debug-only locale: the `Locale::Qps` variant exists only under `debug_assertions`, and the
output file is git-ignored. Run `python3 scripts/gen-pseudo-locale.py`, then open the app with `?lang=qps`.
Delete `web-rs/app/i18n/qps.json` before a release build: Trunk copies that whole folder into `dist`.
"""

import json
import math
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "web-rs/core/i18n/en.json"
OUTPUT = ROOT / "web-rs/app/i18n/qps.json"

# Substituted by name at runtime: must reach the output byte for byte.
PLACEHOLDER = re.compile(r"(\{[^{}]*\})")

PLAIN = "AaBbCcDdEeFfGgHhIiJjKkLlMmNnOoPpQqRrSsTtUuVvWwXxYyZz"
ACCENTED = "ÅåƁƀÇçÐđÉéƑƒĜĝĤĥÎîĴĵĶķĻļḾḿÑñÖöÞþǪǫŘřŠšŤťÛûṼṽŴŵẊẋÝýŽž"
assert len(PLAIN) == len(ACCENTED)
TABLE = str.maketrans(PLAIN, ACCENTED)

PAD_VOWELS = "áéíóú"
PAD_RATIO = 0.30


def pseudo(s: str) -> str:
    """Accent, pad to ~130% and bracket `s`, leaving `{placeholders}` untouched."""
    parts = PLACEHOLDER.split(s)
    # Odd indexes are the captured placeholders.
    body = "".join(p if i % 2 else p.translate(TABLE) for i, p in enumerate(parts))
    prose_len = sum(len(p) for i, p in enumerate(parts) if i % 2 == 0)
    pad = math.ceil(prose_len * PAD_RATIO) if prose_len else 0
    padding = "".join(PAD_VOWELS[i % len(PAD_VOWELS)] for i in range(pad))
    return f"[{body}{padding}]"


def generate(source: Path, output: Path) -> int:
    """Write the pseudo catalog for `source` to `output` and return the number of keys."""
    catalog = json.loads(source.read_text(encoding="utf-8"))
    out = {key: pseudo(value) for key, value in catalog.items()}
    output.write_text(json.dumps(out, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return len(out)


def main() -> int:
    n = generate(SOURCE, OUTPUT)
    print(f"wrote {n} keys to {OUTPUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
