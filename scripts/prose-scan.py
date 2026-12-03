#!/usr/bin/env python3
"""Inventory of the English prose reachable from the Rust front-end source.

`literals(path)` returns the double-quoted Rust string literals of one file that look like UI prose.
`inventory(dirs)` unions them over directories (unique, sorted). The CLI prints that inventory, one
raw string per line, which is the committed text baseline (web-rs/tests/prose-baseline.txt).

This is a heuristic lexer, not a Rust parser. It is meant to back a lint: a false positive is fixed
by an allowlist and a false negative by a later pass, so it is deliberately not chasing perfection.

Usage: python3 scripts/prose-scan.py --mode inventory <dir>...
       python3 scripts/prose-scan.py --mode lint <dir>... --catalog en.json --translation fr.json --allowlist FILE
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
# so it is neither reported as prose nor exempt from the en.json / fr.json key checks.
LOOKUP_FNS = ("t", "t_args", "t_key")


def _is_key(toks, idx: int) -> bool:
    """True when toks[idx] is the literal first argument of a `t(..)` / `t_args(..)` / `t_key(..)` call.

    A method call (`row.t(..)`) and a definition (`fn t(..)`) are not lookups.
    """
    if idx < 2 or toks[idx - 1][1] != "(" or toks[idx - 2][0] != "ident" or toks[idx - 2][1] not in LOOKUP_FNS:
        return False
    return (toks[idx - 3][1] if idx >= 3 else None) not in (".", "fn")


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
        if kind == "str" and not suppressed and not _in_attribute_position(toks, idx) and not _is_key(toks, idx) and _is_prose(text):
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


def lint(dirs, catalog, translation, allowlist) -> tuple[int, list[str]]:
    """Run the seven independent i18n checks; returns (exit code, messages). Never stops at the first.

    1. A prose literal in a source file that matches no allowlist prefix (it is not wrapped in a lookup).
    2. A `t()`/`t_args()` key used in source (outside tests) that `catalog` (en.json) does not define.
    3. A key of `catalog` that `translation` (fr.json) does not define.
    4. A work-queue (non-permanent) allowlist entry that matches no scanned file, or only files with no
       prose literal left: the area is done, so the line must go. This is what makes the queue shrink.
    5. A hardcoded BCP 47 tag (`"en-GB"`, `"fr-FR"`) in any scanned file but `core/src/i18n.rs`: formatting
       must take its locale from `active().bcp47()`. Literals inside `#[cfg(test)]` blocks are ignored.
    6. A key whose `{name}` placeholders (as a multiset) differ between `catalog` and `translation`: a value
       that drops `{count}` renders a sentence without its number, one that adds `{foo}` renders `{foo}`
       literally, because `t_args` leaves an unmatched placeholder as written. An empty translation (`""`) is
       exempt: it means "not translated yet" and renders the English string, so a PR can add a key without
       translating it.
    7. A plural sibling key without its partner, in `catalog` or `translation`: `x.one` needs `x.other` and
       the reverse. Plural keys are built at runtime (`format!("{base}.{}", plural(n, loc))`), so check 2 cannot
       see them and `t` would render the bare key for a missing sibling.
    Scan directories that are missing, or a scan that finds no file, are reported too.
    """
    messages: list[str] = []
    entries = read_allowlist(allowlist)
    en = json.loads(Path(catalog).read_text(encoding="utf-8"))
    fr = json.loads(Path(translation).read_text(encoding="utf-8"))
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
        for key in dict.fromkeys(catalog_keys(path)):
            if key not in en:
                messages.append(f"{name}: key {key!r} is used but missing from {Path(catalog).as_posix()}")
    for key in en:
        if key not in fr:
            messages.append(f"{Path(translation).as_posix()}: key {key!r} is in {Path(catalog).as_posix()} but missing here")
    for key, value in en.items():
        # An empty value is "not translated yet": the runtime renders the English string for it, so its
        # placeholders are never used. Only the exact empty string; the runtime renders " ".
        if key in fr and fr[key] != "":
            wanted, got = _placeholders(value), _placeholders(fr[key])
            if wanted != got:
                messages.append(
                    f"{Path(translation).as_posix()}: key {key!r} has placeholders {_show(got)} "
                    f"but {Path(catalog).as_posix()} has {_show(wanted)}"
                )
    for label, cat in ((catalog, en), (translation, fr)):
        for key in cat:
            partner = _plural_partner(key)
            if partner is not None and partner not in cat:
                messages.append(f"{Path(label).as_posix()}: plural key {key!r} has no sibling {partner!r}")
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
    parser.add_argument("--catalog", type=Path, help="lint: the English catalog (en.json)")
    parser.add_argument("--translation", type=Path, help="lint: a translated catalog that must cover every English key")
    parser.add_argument("--allowlist", type=Path, help="lint: path prefixes whose files are not linted")
    parser.add_argument("dirs", nargs="+", type=Path)
    args = parser.parse_args(argv)
    if args.mode == "lint":
        if not (args.catalog and args.translation and args.allowlist):
            parser.error("--mode lint needs --catalog, --translation and --allowlist")
        code, messages = lint(args.dirs, args.catalog, args.translation, args.allowlist)
        for message in messages:
            print(message)
        print(f"i18n lint: {len(messages)} problem(s)" if messages else "i18n lint: ok")
        return code
    for line in inventory(args.dirs):
        # One string per line: a newline inside a string is written as the two characters \\n so the
        # file stays line-oriented. Those lines are not corruption.
        print(line.replace("\n", "\\n"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
