#!/usr/bin/env python3
"""Inventory of the English prose reachable from the Rust front-end source.

`literals(path)` returns the double-quoted Rust string literals of one file that look like UI prose.
`inventory(dirs)` unions them over directories (unique, sorted). The CLI prints that inventory, one
raw string per line, which is the committed text baseline (web-rs/tests/prose-baseline.txt).

This is a heuristic lexer, not a Rust parser. It is meant to back a lint: a false positive is fixed
by an allowlist and a false negative by a later pass, so it is deliberately not chasing perfection.

Usage: python3 scripts/prose-scan.py --mode inventory <dir>...
       python3 scripts/prose-scan.py --mode lint <dir>... --manifest web-rs/i18n/manifest.json --allowlist FILE
"""

import argparse
import collections
import json
import re
import sys
from pathlib import Path

# Attributes whose value is UI prose; every other attribute value is markup plumbing.
PROSE_ATTRS = {"aria-label", "title", "placeholder", "alt"}
# Plain attribute names whose string value is not prose. aria-* and data-* are handled by prefix.
NON_PROSE_ATTRS = {
    "class", "href", "id", "node_ref", "src", "type", "style", "name", "for", "value", "target",
    "rel", "role", "d", "viewBox", "fill", "stroke", "width", "height", "xmlns", "action",
    "method", "autocomplete", "lang", "key", "loading", "inputmode", "enctype", "download",
}
# Macros whose string arguments are developer-facing or non-UI, never prose. A name counts only
# when written as a macro (`name!`), so a variable called `error` or `info` never hides anything.
NON_PROSE_MACROS = {
    "println", "eprintln", "print", "eprint", "panic", "assert", "assert_eq", "assert_ne",
    "debug_assert", "debug_assert_eq", "debug_assert_ne", "unreachable", "todo", "unimplemented",
    "trace", "debug", "info", "warn", "error", "include_str", "include_bytes", "include",
    "concat", "env", "option_env", "stringify", "cfg", "cfg_attr", "derive",
}
# Plain calls whose string argument is a DOM id, storage key, selector or similar. Applied only to
# the `(` of a call, never to a `{` or `[` block that merely follows a same-named variable.
NON_PROSE_FNS = {
    "expect", "get_element_by_id", "query_selector", "query_selector_all", "set_attribute",
    "remove_attribute", "get_attribute", "get_item", "set_item", "remove_item",
    "add_event_listener_with_callback", "from_str", "from_static", "new_with_str", "dispatch_event",
    "query_value", "map_art",
}

# Filter class 1: an HTML fragment (a literal starting with `<`) is markup, not prose.
# Filter class 2: a single token with an internal capital (MostCoinsPaid, HTMLCanvasElement) is a key
# or type name. A plain capitalised or lowercase word ("Heroes", "skip") is kept: it is UI text.
_CAMEL = re.compile(r"[a-z][A-Z]|[A-Z]{2,}[a-z]")
# Filter class 3: a CSS declaration ("--s: 4px; color: red") or font shorthand ("800 26px 'X', serif").
# Only genuine property names match, so prose such as "sign-in required: retry" never does.
_CSS_PROPS = (
    r"--[\w-]+|color|background(?:-[a-z]+)?|width|height|(?:min|max)-(?:width|height)|margin(?:-[a-z]+)?|"
    r"padding(?:-[a-z]+)?|font(?:-[a-z]+)?|line-height|letter-spacing|text-[a-z]+|display|position|"
    r"top|left|right|bottom|border(?:-[a-z-]+)?|opacity|transform|transition|animation(?:-[a-z]+)?|"
    r"flex(?:-[a-z]+)?|grid(?:-[a-z-]+)?|gap|z-index|overflow(?:-[xy])?|cursor|box-shadow|content|"
    r"pointer-events|visibility|justify-[a-z]+|align-[a-z]+|fill|stroke(?:-[a-z]+)?"
)
_CSS_DECL = re.compile(r"(?:^|;)\s*(?:" + _CSS_PROPS + r")\s*:\s*\S")
_CSS_FONT = re.compile(r"^\d{3}\s+\d+px\s")
# Filter class 4: nothing but {..} placeholders and punctuation ("{} · {}") has no translatable prose.
# A letter outside a placeholder ("{} · {}g", a unit) is text and is kept.
# Filter class 6: a CSS edge keyword written in lowercase ("top", "left") or a "{name}:{value}px" declaration
# template is style plumbing (core/src/route.rs builds an inline `top:8px;left:8px` style). Only the four
# lowercase edge names match: "Top" or "Left" capitalised stays UI text, and a template needs two bare
# placeholders around the colon, so "{name}: unavailable" is untouched.
_CSS_EDGE = re.compile(r"top|left|right|bottom")
_CSS_TEMPLATE = re.compile(r"\{\w+\}:\{\w+\}(?:px|%|em|rem)?")
_FORMAT_ONLY = re.compile(r"^(\{[^}]*\}|[\s.,:;/()\-%·×])*$")

_IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*(?:-[A-Za-z][A-Za-z0-9_]*)*")
_ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}


def _unescape(body: str) -> str:
    out, i = [], 0
    while i < len(body):
        c = body[i]
        if c != "\\":
            out.append(c)
            i += 1
            continue
        i += 1
        nxt = body[i] if i < len(body) else ""
        if nxt == "u" and body[i + 1 : i + 2] == "{":
            end = body.index("}", i)
            out.append(chr(int(body[i + 2 : end], 16)))
            i = end + 1
        elif nxt == "x":
            out.append(chr(int(body[i + 1 : i + 3], 16)))
            i += 3
        elif nxt == "\n":  # line continuation: drop the newline and the next line's indent
            i += 1
            while i < len(body) and body[i] in " \t\n\r":
                i += 1
        else:
            out.append(_ESCAPES.get(nxt, nxt))
            i += 1
    return "".join(out)


def _tokenize(src: str):
    """Yield (kind, text) with kind in ident|str|punct. Comments, chars and byte strings are dropped."""
    i, n = 0, len(src)
    while i < n:
        c = src[i]
        if c.isspace():
            i += 1
        elif src.startswith("//", i):
            j = src.find("\n", i)
            i = n if j < 0 else j
        elif src.startswith("/*", i):  # block comments nest in Rust
            depth, i = 1, i + 2
            while i < n and depth:
                if src.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif src.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
        elif c == '"' or (c == "r" and re.match(r'r#*"', src[i : i + 40])) or (
            c == "b" and re.match(r'b(r#*)?"', src[i : i + 40])
        ):
            is_byte = c == "b"
            j = i + (1 if is_byte else 0)
            raw = src[j] == "r"
            if raw:
                hashes = len(re.match(r"r(#*)", src[j:]).group(1))
                j += 1 + hashes
                end = src.index('"' + "#" * hashes, j + 1)
                body, i = src[j + 1 : end], end + 1 + hashes
            else:
                k = j + 1
                while src[k] != '"':
                    k += 2 if src[k] == "\\" else 1
                body, i = _unescape(src[j + 1 : k]), k + 1
            if not is_byte:
                yield "str", body
        elif c == "'":
            m = re.match(r"'(\\.[^']*|[^\\'])'", src[i:])  # a char literal; otherwise a lifetime
            if m:
                i += m.end()
            else:
                i += 1
        elif c.isalpha() or c == "_":
            m = _IDENT.match(src, i)
            yield "ident", m.group()
            i = m.end()
        else:
            yield "punct", c
            i += 1


def _is_prose(text: str) -> bool:
    """True when a literal is kept: it has a letter and falls in none of the six filter classes."""
    if not any(ch.isalpha() for ch in text):
        return False
    # Filter class 5: a single token that is a route or URL ("/live", "https://x") is navigation
    # data, not UI text. A phrase containing spaces or a bare word is never caught by this.
    if not re.search(r"\s", text) and (text.startswith("/") or "://" in text):
        return False
    if text.lstrip().startswith("<"):
        return False
    if _CSS_DECL.search(text) or _CSS_FONT.search(text):
        return False
    if not re.search(r"\s", text) and _CAMEL.search(text):
        return False
    if _CSS_EDGE.fullmatch(text) or _CSS_TEMPLATE.fullmatch(text):
        return False
    return not _FORMAT_ONLY.match(text)


def _suppresses(toks, idx: int, test_block_pending: bool) -> bool:
    """True when the bracket at toks[idx] opens a block whose strings are not UI prose.

    This is the COMPLETE list of suppressing constructs; every other bracket suppresses nothing,
    whatever token precedes it (`vec![..]`, `if error {..}`, `view! {..}` all keep their strings):
      1. `name ! (..)`, `name ! [..]`, `name ! {..}` where name is in NON_PROSE_MACROS.
      2. `name (..)` where name is in NON_PROSE_FNS (call parentheses only).
      3. `#[..]` and `#![..]` attributes, recognised by the `#`.
      4. the `{` right after `#[cfg(test)]`, i.e. a test-only block.
    """
    open_ = toks[idx][1]
    one = toks[idx - 1] if idx >= 1 else (None, None)
    two = toks[idx - 2] if idx >= 2 else (None, None)
    if one[1] == "!" and two[0] == "ident" and two[1] in NON_PROSE_MACROS:
        return True
    if open_ == "(" and one[0] == "ident" and one[1] in NON_PROSE_FNS:
        return True
    if open_ == "[" and (one[1] == "#" or (one[1] == "!" and two[1] == "#")):
        return True
    return open_ == "{" and test_block_pending


# `t`/`t_args` look a key up at once. `t_key` is the identity marker for a key held in a const table
# (`("/live", t_key("nav.live"))`): the render site calls `t(key)`, but the lint still sees the literal,
# so it is neither reported as prose nor exempt from the en.json key check. `t_plural` takes a plural
# base (`t_plural("matches", n, &[])`), requiring `<base>.one` and `<base>.other` in en.json.
LOOKUP_FNS = ("t", "t_args", "t_key")
PLURAL_LOOKUP_FNS = ("t_plural",)


def _is_lookup(toks, idx: int, fns) -> bool:
    """True when toks[idx] is the literal first argument of a call to one of `fns`.

    A method call (`row.t(..)`) and a definition (`fn t(..)`) are not lookups.
    """
    if idx < 2 or toks[idx - 1][1] != "(" or toks[idx - 2][0] != "ident" or toks[idx - 2][1] not in fns:
        return False
    return (toks[idx - 3][1] if idx >= 3 else None) not in (".", "fn")


def _is_key(toks, idx: int) -> bool:
    """True when toks[idx] is the literal first argument of a `t(..)` / `t_args(..)` / `t_key(..)` call."""
    return _is_lookup(toks, idx, LOOKUP_FNS)


def _is_plural_key(toks, idx: int) -> bool:
    """True when toks[idx] is the literal base argument of a `t_plural(..)` call."""
    return _is_lookup(toks, idx, PLURAL_LOOKUP_FNS)


def _walk(toks):
    """Yield (idx, kind, text, suppressed, in_test) for every token.

    `suppressed` is true inside any suppressing construct (see `_suppresses`); `in_test` is true only
    inside a `#[cfg(test)]` block, the one region the key check also ignores.
    """
    stack: list[tuple[bool, bool]] = []  # one (suppresses, is_test) pair per open bracket
    pending_test = False
    for idx, (kind, text) in enumerate(toks):
        prev = toks[idx - 1] if idx else (None, None)
        if kind == "punct" and text in "([{":
            stack.append((_suppresses(toks, idx, pending_test), text == "{" and pending_test))
            if text == "{":
                pending_test = False
        elif kind == "punct" and text in ")]}":
            if stack:
                stack.pop()
        elif kind == "punct" and text == ";":
            pending_test = False
        elif kind == "ident" and text == "test" and prev[1] == "(" and idx >= 2 and toks[idx - 2][1] == "cfg":
            pending_test = True  # #[cfg(test)] -> the next `{` opens a test-only block
        yield idx, kind, text, any(f[0] for f in stack), any(f[1] for f in stack)


_LANG_TAG = re.compile(r"[a-z]{2,3}-[A-Z]{2}")
LANG_TAG_HOME = "core/src/i18n.rs"  # the one file that defines BCP 47 tags (Locale::bcp47) and tests them


def language_tags(path) -> list[str]:
    """String literals that are exactly a BCP 47 language-region tag (`en-GB`), outside `#[cfg(test)]` blocks.

    Comments are not tokens, so a tag in a doc comment is not reported. Only a whole literal matches, so
    prose that merely mentions a tag does not.
    """
    toks = list(_tokenize(Path(path).read_text(encoding="utf-8")))
    return [text for _i, kind, text, _s, in_test in _walk(toks)
            if kind == "str" and not in_test and _LANG_TAG.fullmatch(text)]


def literals(path) -> list[str]:
    """Prose string literals of one Rust file, in source order (duplicates kept)."""
    toks = list(_tokenize(Path(path).read_text(encoding="utf-8")))
    found: list[str] = []
    for idx, kind, text, suppressed, _in_test in _walk(toks):
        if (
            kind == "str"
            and not suppressed
            and not _in_attribute_position(toks, idx)
            and not _is_key(toks, idx)
            and not _is_plural_key(toks, idx)
            and _is_prose(text)
        ):
            found.append(text)
    return found


def catalog_keys(path) -> list[str]:
    """Literal keys of `t("..")` / `t_args("..", ..)` calls in one Rust file, outside test blocks.

    A method call (`row.t()`), a definition (`fn t(`) and a non-literal key are not matched: a key held
    in a variable is invisible to this check.
    """
    toks = list(_tokenize(Path(path).read_text(encoding="utf-8")))
    keys: list[str] = []
    for idx, kind, text, _suppressed, in_test in _walk(toks):
        if kind == "str" and not in_test and _is_key(toks, idx):
            keys.append(text)
    return keys


def plural_bases(path) -> list[str]:
    """Literal bases of `t_plural("..", ..)` calls in one Rust file, outside test blocks."""
    toks = list(_tokenize(Path(path).read_text(encoding="utf-8")))
    bases: list[str] = []
    for idx, kind, text, _suppressed, in_test in _walk(toks):
        if kind == "str" and not in_test and _is_plural_key(toks, idx):
            bases.append(text)
    return bases


def _in_attribute_position(toks, idx: int) -> bool:
    """True for `name="..."` where name is a markup attribute that does not carry prose."""
    if idx < 2 or toks[idx - 1][1] != "=" or toks[idx - 2][0] != "ident":
        return False
    name = toks[idx - 2][1]
    if idx >= 3 and toks[idx - 3][1] in ("let", "mut", "const", "static"):
        return False  # `let value = "x"` is an ordinary assignment, not a markup attribute
    if idx >= 4 and toks[idx - 3][1] == ":" and toks[idx - 4][0] == "ident":
        return True  # on:click= / class:active= / prop:value=
    if name in PROSE_ATTRS:
        return False
    if name.startswith(("aria-", "data-")):
        return True
    return name in NON_PROSE_ATTRS


def inventory(dirs) -> list[str]:
    """Unique, sorted prose strings over every .rs file under the given directories."""
    seen: set[str] = set()
    for d in dirs:
        for path in sorted(Path(d).rglob("*.rs")):
            seen.update(literals(path))
    return sorted(seen)


def _rust_files(dirs):
    for d in dirs:
        yield from sorted(Path(d).rglob("*.rs"))


def read_allowlist(path) -> list[tuple[str, bool]]:
    """(path prefix, permanent) per line. `#` starts a comment; a `@permanent` tag before it marks an
    entry that holds data or developer text and is never extracted; blank lines are ignored."""
    entries = []
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        words = line.split("#", 1)[0].split()
        if words:
            entries.append((words[0], "@permanent" in words[1:]))
    return entries


_PLACEHOLDER = re.compile(r"\{[^{}]*\}")


def _placeholders(value) -> collections.Counter:
    """The multiset of `{name}` placeholders in a catalog value (non-strings have none)."""
    return collections.Counter(_PLACEHOLDER.findall(value if isinstance(value, str) else ""))


def _show(counter: collections.Counter) -> str:
    return "[" + ", ".join(sorted(counter.elements())) + "]"


def _plural_partner(key: str):
    """The sibling a plural key needs (`x.one` -> `x.other`, `x.other` -> `x.one`), else None."""
    for have, need in ((".one", ".other"), (".other", ".one")):
        if key.endswith(have) and len(key) > len(have):
            return key[: -len(have)] + need
    return None


_CATEGORIES = ("zero", "one", "two", "few", "many", "other")  # the CLDR plural categories
_TIERS = ("reference", "maintained", "best-effort")
_NOT_CATALOGS = ("manifest.json", "qps.json")  # JSON files in the catalog folder that are not catalogs


def _plural_form(key: str, en):
    """(base, category) when `key` is `base.<category>` and English has `base.one` and `base.other`, else None."""
    for cat in _CATEGORIES:
        suffix = "." + cat
        if key.endswith(suffix) and len(key) > len(suffix):
            base = key[: -len(suffix)]
            if f"{base}.one" in en and f"{base}.other" in en:
                return base, cat
    return None


def _english_plural_bases(en) -> list[str]:
    return sorted({b for k in en if k.endswith(".one") and (b := k[:-4]) and f"{b}.other" in en})


def _load_manifest(manifest) -> tuple[list[dict], list[str]]:
    """The manifest rows that are well formed, plus a message for each row that is not."""
    rows = json.loads(Path(manifest).read_text(encoding="utf-8"))
    problems: list[str] = []
    good: list[dict] = []
    shown = Path(manifest).as_posix()
    for row in rows:
        code = row.get("code") if isinstance(row, dict) else None
        if not isinstance(code, str) or not code:
            problems.append(f"{shown}: row {row!r} has no usable code")
        elif row.get("tier") not in _TIERS:
            problems.append(f"{shown}: {code!r} has tier {row.get('tier')!r}, expected one of {list(_TIERS)}")
        elif not isinstance(row.get("plurals"), list) or not set(row["plurals"]) <= set(_CATEGORIES):
            problems.append(f"{shown}: {code!r} has plurals {row.get('plurals')!r}, expected CLDR categories")
        else:
            good.append(row)
    return good, problems


def _read_catalogs(manifest, rows):
    """{code: catalog dict} for the rows whose `<manifest dir>/<code>.json` exists."""
    folder = Path(manifest).parent
    return {
        row["code"]: json.loads((folder / f"{row['code']}.json").read_text(encoding="utf-8"))
        for row in rows
        if (folder / f"{row['code']}.json").is_file()
    }


def coverage_lines(manifest) -> list[str]:
    """`coverage de: 169/169 (100%)` per best-effort catalog, in manifest order. An English key counts as
    covered when the catalog has it non-empty or, for an English plural form (`base.one`, `base.other`),
    when the catalog has every category of its own `plurals` for that base, non-empty."""
    rows, _ = _load_manifest(manifest)
    catalogs = _read_catalogs(manifest, rows)
    refs = [r for r in rows if r["tier"] == "reference"]
    if len(refs) != 1 or refs[0]["code"] not in catalogs:
        return []
    en = catalogs[refs[0]["code"]]
    lines = []
    for row in rows:
        if row["tier"] != "best-effort" or row["code"] not in catalogs:
            continue
        cat = catalogs[row["code"]]
        covered = 0
        for key in en:
            form = _plural_form(key, en)
            if form is not None and form[1] in ("one", "other"):
                keys = [f"{form[0]}.{c}" for c in row["plurals"]]
            else:
                keys = [key]
            covered += all(isinstance(cat.get(k), str) and cat[k] != "" for k in keys)
        percent = 100 * covered // len(en) if en else 100
        lines.append(f"coverage {row['code']}: {covered}/{len(en)} ({percent}%)")
    return lines


def lint(dirs, manifest, allowlist) -> tuple[int, list[str]]:
    """Run the independent i18n checks; returns (exit code, messages). Never stops at the first.

    Catalogs are `<manifest dir>/<code>.json`, one per row of `manifest` (`code`, `tier`, `plurals`); the
    `reference` row is the English catalog, called `en` below. `manifest.json` and the debug `qps.json` are not
    catalogs.

    1. A prose literal in a source file that matches no allowlist prefix (it is not wrapped in a lookup).
    2. A `t()`/`t_args()` key used in source (outside tests) that `en` does not define.
    3. A key of `en` that a `maintained` catalog does not define (`""` counts as defined). A plural form
       counts as defined when the catalog has every category of its own `plurals` for that base. A
       `best-effort` catalog is never a failure here: `coverage_lines` reports how much of `en` it covers.
    4. A work-queue (non-permanent) allowlist entry that matches no scanned file, or only files with no
       prose literal left: the area is done, so the line must go. This is what makes the queue shrink.
    5. A hardcoded BCP 47 tag (`"en-GB"`, `"fr-FR"`) in any scanned file but `core/src/i18n.rs`: formatting
       must take its locale from `active().bcp47()`. Literals inside `#[cfg(test)]` blocks are ignored.
    6. In a non-reference catalog, a key whose `{name}` placeholders (as a multiset) differ from `en`'s: a
       value that drops `{count}` renders a sentence without its number, one that adds `{foo}` renders `{foo}`
       literally, because `t_args` leaves an unmatched placeholder as written. A plural form `base.<cat>` is
       compared with `en`'s `base.other`. An empty value (`""`) is exempt: it means "not translated yet" and
       renders the English string, so a PR can add a key without translating it.
    7. A plural base (`base.<cat>` where `en` has `base.one` and `base.other`) in a catalog that lacks a
       category of that catalog's `plurals`, or has one outside them (Polish needs `one`, `few` and `many`;
       Korean only `other`). Plural keys are built at runtime (`format!("{base}.{}", plural(n, loc))`), so
       check 2 cannot see them and `t` would render the bare key for a missing form. `en` itself keeps the
       one/other sibling rule: `x.one` needs `x.other` and the reverse.
    8. In a non-reference catalog, a key that is not in `en` (a typo, or a key that was removed from `en`).
       Plural forms of an English plural base are check 7's business, so they are not reported here.
    9. A `lang.<code>` key (`<code>` a manifest code) whose value differs from `en`'s: endonyms are never translated.
       Other `lang.*` keys (`lang.switch`, ...) are ordinary UI text and translated.
    10. A manifest row with no `<code>.json`, a catalog file with no manifest row, a manifest without exactly
       one `reference` row, or a `tier` outside `reference | maintained | best-effort`.
    Scan directories that are missing, or a scan that finds no file, are reported too.
    """
    messages: list[str] = []
    entries = read_allowlist(allowlist)
    folder = Path(manifest).parent
    rows, problems = _load_manifest(manifest)
    messages.extend(problems)
    refs = [r for r in rows if r["tier"] == "reference"]
    if len(refs) != 1:
        messages.append(f"{Path(manifest).as_posix()}: expected exactly one reference row, found {len(refs)}")
    for row in rows:
        if not (folder / f"{row['code']}.json").is_file():
            messages.append(f"{(folder / (row['code'] + '.json')).as_posix()}: catalog is listed in the manifest but the file is missing")
    listed = {f"{r['code']}.json" for r in rows}
    for path in sorted(folder.glob("*.json")):
        if path.name not in _NOT_CATALOGS and path.name not in listed:
            messages.append(f"{path.as_posix()}: catalog has no row in {Path(manifest).as_posix()}")
    catalogs = _read_catalogs(manifest, rows)
    en_row = refs[0] if len(refs) == 1 else None
    en = catalogs.get(en_row["code"]) if en_row else None
    en_path = (folder / f"{en_row['code']}.json").as_posix() if en_row else "the English catalog"
    for d in dirs:
        if not Path(d).is_dir():
            messages.append(f"{Path(d).as_posix()}: scan path is not a directory")
    files = list(_rust_files(dirs))
    if not files:
        messages.append("scan found no .rs files: check the directories passed to --mode lint")
    live: dict[str, int] = {}  # file name -> number of prose literals
    for path in files:
        name = path.as_posix()
        found = literals(path)
        live[name] = len(found)
        if not any(name.startswith(prefix) for prefix, _ in entries):
            for text in dict.fromkeys(found):  # unique per file, in source order
                shown = text.replace("\n", "\\n")
                messages.append(f"{name}: unwrapped string {shown!r}: wrap it in t()/t_args() or allowlist the file")
        if not name.endswith(LANG_TAG_HOME):
            for tag in dict.fromkeys(language_tags(path)):
                messages.append(f"{name}: hardcoded locale tag {tag!r}: use active().bcp47()")
        if en is not None:
            for key in dict.fromkeys(catalog_keys(path)):
                if key not in en:
                    messages.append(f"{name}: key {key!r} is used but missing from {en_path}")
            for base in dict.fromkeys(plural_bases(path)):
                for cat in ("one", "other"):
                    if f"{base}.{cat}" not in en:
                        messages.append(
                            f"{name}: plural key '{base}.{cat}' (from t_plural({base!r})) is missing from {en_path}"
                        )
    if en is not None:
        for key in en:  # the English one/other sibling rule
            partner = _plural_partner(key)
            if partner is not None and partner not in en:
                messages.append(f"{en_path}: plural key {key!r} has no sibling {partner!r}")
        others = [r for r in rows if r is not en_row and r["code"] in catalogs]
        for row in others:  # check 3, maintained catalogs only
            if row["tier"] != "maintained":
                continue
            cat, shown = catalogs[row["code"]], (folder / f"{row['code']}.json").as_posix()
            for key in en:
                if _plural_form(key, en) is None and key not in cat:
                    messages.append(f"{shown}: key {key!r} is in {en_path} but missing here")
            for base in _english_plural_bases(en):  # plural forms: this catalog's own categories
                gone = [f"{base}.{c}" for c in row["plurals"] if f"{base}.{c}" not in cat]
                if gone:
                    messages.append(f"{shown}: plural forms {gone} of {base!r} are in {en_path} but missing here")
        for row in others:
            cat, shown = catalogs[row["code"]], (folder / f"{row['code']}.json").as_posix()
            plurals = set(row["plurals"])
            codes = {r["code"] for r in rows}
            for key, value in cat.items():  # check 6: placeholders
                # An empty value is "not translated yet": the runtime renders the English string for it, so its
                # placeholders are never used. Only the exact empty string; the runtime renders " ".
                if value == "":
                    continue
                form = _plural_form(key, en)
                source = f"{form[0]}.other" if form else key
                if source in en:
                    wanted, got = _placeholders(en[source]), _placeholders(value)
                    if wanted != got:
                        messages.append(
                            f"{shown}: key {key!r} has placeholders {_show(got)} "
                            f"but {en_path} has {_show(wanted)}"
                        )
            for base in _english_plural_bases(en):  # check 7: the catalog's own plural categories
                present = [c for c in _CATEGORIES if f"{base}.{c}" in cat]
                if not present:
                    continue
                anchor = f"{base}.{present[0]}"
                for c in row["plurals"]:
                    if c not in present:
                        messages.append(f"{shown}: plural key {anchor!r} has no form '{base}.{c}'")
                for c in present:
                    if c not in plurals:
                        messages.append(
                            f"{shown}: plural key '{base}.{c}' is outside this locale's plurals {row['plurals']}"
                        )
            for key in cat:  # check 8: keys English does not have
                if key not in en and _plural_form(key, en) is None:
                    messages.append(f"{shown}: key {key!r} is not in {en_path}")
            for key, value in cat.items():  # check 9: endonyms
                if key.removeprefix("lang.") in codes and key.startswith("lang.") and key in en and value != en[key]:
                    messages.append(f"{shown}: key {key!r} is {value!r} but {en_path} has {en[key]!r}: endonyms are never translated")
    for prefix, permanent in entries:
        if permanent:
            continue
        counts = [n for name, n in live.items() if name.startswith(prefix)]
        if not counts:
            messages.append(f"stale allowlist entry {prefix!r}: it matches no scanned file, delete this line")
        elif not any(counts):
            messages.append(f"stale allowlist entry {prefix!r}: the file has no unwrapped strings left, delete this line")
    return (1 if messages else 0), messages


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--mode", choices=["inventory", "lint"], default="inventory")
    parser.add_argument("--manifest", type=Path, help="lint: web-rs/i18n/manifest.json; catalogs sit beside it as <code>.json")
    parser.add_argument("--allowlist", type=Path, help="lint: path prefixes whose files are not linted")
    parser.add_argument("dirs", nargs="+", type=Path)
    args = parser.parse_args(argv)
    if args.mode == "lint":
        if not (args.manifest and args.allowlist):
            parser.error("--mode lint needs --manifest and --allowlist")
        code, messages = lint(args.dirs, args.manifest, args.allowlist)
        for message in messages:
            print(message)
        for line in coverage_lines(args.manifest):
            print(line)
        print(f"i18n lint: {len(messages)} problem(s)" if messages else "i18n lint: ok")
        return code
    for line in inventory(args.dirs):
        # One string per line: a newline inside a string is written as the two characters \\n so the
        # file stays line-oriented. Those lines are not corruption.
        print(line.replace("\n", "\\n"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
