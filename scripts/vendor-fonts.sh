#!/bin/sh
# Vendors the self-hosted app fonts and regenerates web-rs/app/fonts.css.
#
#   sh scripts/vendor-fonts.sh            download missing files, verify every checksum, regenerate fonts.css
#   sh scripts/vendor-fonts.sh --update   same, but re-fetch any file whose pin changed in the table and
#                                         (re)write fonts/SHA256SUMS (hashes of what is on disk) and fonts/SOURCES (pins)
#
# Plain mode makes no request when every file is present, and fails when a table pin differs from the
# one recorded in fonts/SOURCES (a version bump needs --update, it can never pass silently).
#
# fonts.css is generated from the table below: edit the table, never the CSS.
# Adding a script is a data change: add rows (and a range) here and run the script.
# Each script is declared under the existing font-family names with a unicode-range, so the
# browser only downloads a file when a page actually contains characters in that range.
# Files with source "-" are the pre-existing latin/latin-ext faces: they are verified
# against the manifest but not downloaded. Fonts come from Fontsource (SIL OFL) via jsDelivr.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
DIR="$ROOT/web-rs/app/fonts"
CSS="$ROOT/web-rs/app/fonts.css"
SUMS="$DIR/SHA256SUMS"
SRCS="$DIR/SOURCES"
CDN="https://cdn.jsdelivr.net/fontsource/fonts"

UPDATE=0
[ "${1:-}" = "--update" ] && UPDATE=1

R_LATIN_EXT='U+0100-02BA,U+02BD-02C5,U+02C7-02CC,U+02CE-02D7,U+02DD-02FF,U+0304,U+0308,U+0329,U+1D00-1DBF,U+1E00-1E9F,U+1EF2-1EFF,U+2020,U+20A0-20AB,U+20AD-20C0,U+2113,U+2C60-2C7F,U+A720-A7FF'
R_LATIN='U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+0304,U+0308,U+0329,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215,U+FEFF,U+FFFD'
R_CYRILLIC='U+0301,U+0400-045F,U+0490-0491,U+04B0-04B1,U+2116'

# family|weight|subset|file|source (fontsource id@version/subset-weight-style, or -)
# Versions are the @fontsource npm versions that jsDelivr serves; Fontsource metadata calls the same
# releases noto-sans v42, oswald v57, jetbrains-mono v24 (the "v" form is not a valid CDN path).
# Cyrillic faces: Noto Sans for Figtree, Oswald (condensed) for Big Shoulders Display
# (Oswald tops out at 700, so 800 and 900 both use it), JetBrains Mono for itself.
TABLE='Big Shoulders Display|600|latin-ext|big-shoulders-display-latin-ext-600-normal.woff2|-
Big Shoulders Display|600|latin|big-shoulders-display-latin-600-normal.woff2|-
Big Shoulders Display|600|cyrillic|oswald-cyrillic-600-normal.woff2|oswald@5.3.0/cyrillic-600-normal
Big Shoulders Display|800|latin-ext|big-shoulders-display-latin-ext-800-normal.woff2|-
Big Shoulders Display|800|latin|big-shoulders-display-latin-800-normal.woff2|-
Big Shoulders Display|800|cyrillic|oswald-cyrillic-700-normal.woff2|oswald@5.3.0/cyrillic-700-normal
Big Shoulders Display|900|latin-ext|big-shoulders-display-latin-ext-900-normal.woff2|-
Big Shoulders Display|900|latin|big-shoulders-display-latin-900-normal.woff2|-
Big Shoulders Display|900|cyrillic|oswald-cyrillic-700-normal.woff2|oswald@5.3.0/cyrillic-700-normal
Figtree|400|latin-ext|figtree-latin-ext-400-normal.woff2|-
Figtree|400|latin|figtree-latin-400-normal.woff2|-
Figtree|400|cyrillic|noto-sans-cyrillic-400-normal.woff2|noto-sans@5.3.0/cyrillic-400-normal
Figtree|500|latin-ext|figtree-latin-ext-500-normal.woff2|-
Figtree|500|latin|figtree-latin-500-normal.woff2|-
Figtree|500|cyrillic|noto-sans-cyrillic-500-normal.woff2|noto-sans@5.3.0/cyrillic-500-normal
Figtree|600|latin-ext|figtree-latin-ext-600-normal.woff2|-
Figtree|600|latin|figtree-latin-600-normal.woff2|-
Figtree|600|cyrillic|noto-sans-cyrillic-600-normal.woff2|noto-sans@5.3.0/cyrillic-600-normal
JetBrains Mono|400|latin-ext|jetbrains-mono-latin-ext-400-normal.woff2|-
JetBrains Mono|400|latin|jetbrains-mono-latin-400-normal.woff2|-
JetBrains Mono|400|cyrillic|jetbrains-mono-cyrillic-400-normal.woff2|jetbrains-mono@5.3.0/cyrillic-400-normal
JetBrains Mono|600|latin-ext|jetbrains-mono-latin-ext-600-normal.woff2|-
JetBrains Mono|600|latin|jetbrains-mono-latin-600-normal.woff2|-
JetBrains Mono|600|cyrillic|jetbrains-mono-cyrillic-600-normal.woff2|jetbrains-mono@5.3.0/cyrillic-600-normal'

sha() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

mkdir -p "$DIR"
FILES=$(printf '%s\n' "$TABLE" | awk -F'|' '{print $4}' | sort -u)

# Unique (file|source) rows of the vendored (non-"-") faces.
VENDORED=$(printf '%s\n' "$TABLE" | awk -F'|' '$5 != "-" {print $4 "|" $5}' | sort -u)
# recorded SOURCES entry for a file, empty when none
recorded() { if [ -f "$SRCS" ]; then awk -v f="$1" '$1 == f {print $2}' "$SRCS"; fi; }

# 1. Download the vendored files that are missing. A file whose pin changed in the table is only
# re-fetched with --update; plain mode reports it in step 2 instead of passing silently.
printf '%s\n' "$VENDORED" | while IFS='|' read -r file src; do
  if [ -f "$DIR/$file" ]; then
    if [ "$UPDATE" -eq 1 ] && [ "$(recorded "$file")" != "$src" ]; then rm -f "$DIR/$file"; else continue; fi
  fi
  font=${src%%/*}
  rest=${src#*/}
  echo "fetch $file ($src)"
  curl -fsSL --retry 3 -o "$DIR/$file.tmp" "$CDN/$font/$rest.woff2"
  mv "$DIR/$file.tmp" "$DIR/$file"
done

# 2. Verify (or, with --update, write) the manifests.
if [ "$UPDATE" -eq 1 ]; then
  for f in $FILES; do
    [ -f "$DIR/$f" ] || { echo "missing $f" >&2; exit 1; }
    printf '%s  %s\n' "$(sha "$DIR/$f")" "$f"
  done > "$SUMS.tmp"
  printf '%s\n' "$VENDORED" | tr '|' ' ' > "$SRCS.tmp"
  mv "$SUMS.tmp" "$SUMS"
  mv "$SRCS.tmp" "$SRCS"
  echo "SHA256SUMS and SOURCES written"
else
  [ -f "$SUMS" ] || { echo "no $SUMS: run with --update once" >&2; exit 1; }
  printf '%s\n' "$VENDORED" | while IFS='|' read -r file src; do
    rec=$(recorded "$file")
    [ "$rec" = "$src" ] || { echo "FAIL $file: table pins ${src}, SOURCES records ${rec:-nothing} (run with --update to re-fetch)" >&2; exit 1; }
  done
  for f in $FILES; do
    want=$(awk -v f="$f" '$2 == f {print $1}' "$SUMS")
    [ -n "$want" ] || { echo "FAIL $f not in SHA256SUMS" >&2; exit 1; }
    [ -f "$DIR/$f" ] || { echo "FAIL $f missing" >&2; exit 1; }
    [ "$(sha "$DIR/$f")" = "$want" ] || { echo "FAIL checksum mismatch: $f" >&2; exit 1; }
  done
  echo "checksums and pins OK"
fi

# 3. Regenerate fonts.css.
{
  cat <<'HDR'
/* Self-hosted fonts (Fontsource, SIL OFL), same set and weights as web/src/fonts.ts: the app runs on the LAN and in OBS,
   no request leaves for Google Fonts. Subsets: latin, latin-ext and cyrillic (woff2), each under the same font-family
   with a unicode-range, so a script's files are only fetched when the page uses it.
   GENERATED by scripts/vendor-fonts.sh: do not edit, change the table in the script. */
HDR
  printf '%s\n' "$TABLE" | while IFS='|' read -r family weight subset file _src; do
    case $subset in
      latin-ext) range=$R_LATIN_EXT ;;
      latin) range=$R_LATIN ;;
      cyrillic) range=$R_CYRILLIC ;;
      *) echo "unknown subset $subset" >&2; exit 1 ;;
    esac
    printf "\n@font-face {\n  font-family: '%s';\n  font-style: normal;\n  font-display: swap;\n  font-weight: %s;\n  src: url(fonts/%s) format('woff2');\n  unicode-range: %s;\n}\n" "$family" "$weight" "$file" "$range"
  done
} > "$CSS.tmp"
mv "$CSS.tmp" "$CSS"
echo "fonts.css regenerated"
