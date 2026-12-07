#!/usr/bin/env bash
# Verifies macOS Mach-O binaries for the universal desktop bundle (mirror of scripts/check-pe-imports.ps1):
# - Every checked Mach-O executable and dylib must be universal (contain both x86_64 and arm64 slices).
# - Every shared library dependency (otool -L) must be either:
#     * a macOS system library (/usr/lib/... or /System/Library/...), or
#     * an @rpath/... or @loader_path/... reference that resolves to an existing file in the bundle's lib/.
#   Any absolute reference into /opt/homebrew, /usr/local, /Library/PostgreSQL, or an unresolved @rpath fails.
#
# Usage:
#   bash scripts/check-macho-imports.sh --postgres-dir target/postgres-macos
#   bash scripts/check-macho-imports.sh --binary target/universal/storm-codex-server
set -euo pipefail

POSTGRES_DIR=""
EXTRA_BINS=()

while [ "$#" -gt 0 ]; do
  case "$1" in
    --postgres-dir)
      POSTGRES_DIR="${2:?--postgres-dir requires a path}"
      shift 2
      ;;
    --binary)
      EXTRA_BINS+=("${2:?--binary requires a path}")
      shift 2
      ;;
    *)
      echo "usage: check-macho-imports.sh [--postgres-dir DIR] [--binary FILE ...]" >&2
      exit 2
      ;;
  esac
done

python3 - "$POSTGRES_DIR" ${EXTRA_BINS[@]+"${EXTRA_BINS[@]}"} <<'PY'
import os
import pathlib
import subprocess
import sys

pg_dir = pathlib.Path(sys.argv[1]).resolve() if sys.argv[1] else None
extra_bins = [pathlib.Path(p).resolve() for p in sys.argv[2:]]

targets: list[tuple[pathlib.Path, pathlib.Path | None]] = []
if pg_dir is not None:
    lib_dir = pg_dir / "lib"
    for sub in ("bin", "lib"):
        base = pg_dir / sub
        if not base.is_dir():
            raise SystemExit(f"missing expected directory: {base}")
        for entry in sorted(base.rglob("*")):
            if entry.is_symlink() or not entry.is_file() or entry.suffix == ".a":
                continue
            targets.append((entry, lib_dir))

for b in extra_bins:
    if not b.is_file():
        raise SystemExit(f"missing binary: {b}")
    targets.append((b, None))

if not targets:
    raise SystemExit("no files to check")

checked = 0
problems: list[str] = []

for path, lib_dir in targets:
    # Fast Mach-O magic check (fat or 64-bit Mach-O) before spawning lipo/otool.
    with path.open("rb") as f:
        head = f.read(4)
    if head not in (
        b"\xca\xfe\xba\xbe",  # FAT_MAGIC
        b"\xbe\xba\xfe\xca",  # FAT_CIGAM
        b"\xca\xfe\xba\xbf",  # FAT_MAGIC_64
        b"\xbf\xba\xfe\xca",  # FAT_CIGAM_64
        b"\xcf\xfa\xed\xfe",  # MH_MAGIC_64
        b"\xfe\xed\xfa\xcf",  # MH_CIGAM_64
    ):
        continue

    checked += 1
    archs_out = subprocess.check_output(["lipo", "-archs", str(path)], text=True).strip()
    archs = set(archs_out.split())
    if not {"x86_64", "arm64"}.issubset(archs):
        problems.append(f"{path}: expected universal (x86_64 + arm64), found '{archs_out}'")

    # Check linked libraries across both slices (otool -L reports dependencies; -arch checks each slice).
    for arch in ("arm64", "x86_64"):
        if arch not in archs:
            continue
        otool_out = subprocess.check_output(
            ["otool", "-arch", arch, "-L", str(path)], text=True
        )
        lines = otool_out.splitlines()[1:]  # skip header line
        for line in lines:
            dep = line.strip().split(" (", 1)[0]
            if not dep:
                continue
            # Ignore a dylib's own install-name ID line (first entry for dylibs).
            if path.suffix in (".dylib", ".so") and pathlib.Path(dep).name == path.name:
                continue
            if dep.startswith("/usr/lib/") or dep.startswith("/System/Library/"):
                continue
            if dep.startswith("@rpath/"):
                rel = dep[len("@rpath/"):]
                if lib_dir is not None and (lib_dir / rel).exists():
                    continue
                problems.append(f"{path} ({arch}): unresolved @rpath dependency {dep}")
            elif dep.startswith("@loader_path/"):
                rel = dep[len("@loader_path/"):]
                resolved = (path.parent / rel).resolve()
                if resolved.exists():
                    continue
                problems.append(f"{path} ({arch}): unresolved @loader_path dependency {dep}")
            else:
                problems.append(f"{path} ({arch}): non-system absolute dependency {dep}")

if problems:
    for p in problems:
        print(f"FAIL: {p}", file=sys.stderr)
    raise SystemExit(f"check-macho-imports: {len(problems)} problem(s) across {checked} Mach-O files")

print(f"check-macho-imports: ok ({checked} universal Mach-O files verified)")
PY
