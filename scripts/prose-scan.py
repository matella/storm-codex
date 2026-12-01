#!/usr/bin/env python3
"""Inventory of the English prose reachable from the Rust front-end source.

`literals(path)` returns the double-quoted Rust string literals of one file that look like UI prose.
`inventory(dirs)` unions them over directories (unique, sorted). The CLI prints that inventory, one
raw string per line, which is the committed text baseline (web-rs/tests/prose-baseline.txt).

This is a heuristic lexer, not a Rust parser. It is meant to back a lint: a false positive is fixed
by an allowlist and a false negative by a later pass, so it is deliberately not chasing perfection.

Usage: python3 scripts/prose-scan.py --mode inventory <dir>...
"""

import argparse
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
    """True when a literal is kept: it has a letter and falls in none of the five filter classes."""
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


def literals(path) -> list[str]:
    """Prose string literals of one Rust file, in source order (duplicates kept)."""
    toks = list(_tokenize(Path(path).read_text(encoding="utf-8")))
    stack: list[bool] = []  # one flag per open bracket: does it suppress the strings inside?
    found: list[str] = []
    pending_test = False
    for idx, (kind, text) in enumerate(toks):
        prev = toks[idx - 1] if idx else (None, None)
        if kind == "punct" and text in "([{":
            stack.append(_suppresses(toks, idx, pending_test))
            if text == "{":
                pending_test = False
        elif kind == "punct" and text in ")]}":
            if stack:
                stack.pop()
        elif kind == "punct" and text == ";":
            pending_test = False
        elif kind == "ident" and text == "test" and prev[1] == "(" and idx >= 2 and toks[idx - 2][1] == "cfg":
            pending_test = True  # #[cfg(test)] -> the next `{` opens a test-only block
        elif kind == "str":
            if any(stack) or _in_attribute_position(toks, idx):
                continue
            if _is_prose(text):
                found.append(text)
    return found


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


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--mode", choices=["inventory"], default="inventory")
    parser.add_argument("dirs", nargs="+", type=Path)
    args = parser.parse_args(argv)
    for line in inventory(args.dirs):
        # One string per line: a newline inside a string is written as the two characters \\n so the
        # file stays line-oriented. Those lines are not corruption.
        print(line.replace("\n", "\\n"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
