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
# Macros / calls whose string arguments are developer-facing or non-UI, never prose.
NON_PROSE_CALLS = {
    "println", "eprintln", "print", "eprint", "panic", "assert", "assert_eq", "assert_ne",
    "debug_assert", "debug_assert_eq", "debug_assert_ne", "unreachable", "todo", "unimplemented",
    "trace", "debug", "info", "warn", "error", "include_str", "include_bytes", "include",
    "concat", "env", "option_env", "stringify", "cfg", "cfg_attr", "derive", "expect",
    "get_element_by_id", "query_selector", "query_selector_all", "set_attribute",
    "remove_attribute", "get_attribute", "get_item", "set_item", "remove_item", "add_event_listener_with_callback",
    "from_str", "from_static", "new_with_str", "dispatch_event",
}

# A single token with no whitespace is prose only if it reads like a capitalised word.
_WORD = re.compile(r"^[A-Z][A-Za-z'’…\-.!?:%+&/]*$")
# A multi-word value made only of css/ident-looking tokens (ds-btn ds-btn--primary) is not prose.
_CSS_TOKEN = re.compile(r"^[a-z0-9_\-:\[\]./#%()]+$")
_FORMAT_ONLY = re.compile(r"^(\{[^}]*\}|[\s.,:;/()\-%])*$")

_CAMEL = re.compile(r"[a-z][A-Z]|[A-Z]{2,}[a-z]")
_CSS_DECL = re.compile(r"(^|;)\s*-{0,2}[a-z][\w-]*\s*:\s*\S.*(;|$)")
_CSS_FONT = re.compile(r"\b\d+px\b.*,")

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
    if not any(ch.isalpha() for ch in text):
        return False
    if text.lstrip().startswith("<"):  # an HTML fragment, markup rather than prose
        return False
    if _CSS_DECL.search(text) or _CSS_FONT.search(text):  # CSS declarations and font shorthands
        return False
    if not re.search(r"\s", text) and _CAMEL.search(text):  # PascalCase/camelCase key or type name
        return False
    if _FORMAT_ONLY.match(text):  # a bare format specifier or punctuation
        return False
    if re.search(r"\s", text):
        words = text.split()
        # css-class-like or ident-like lists: every word lowercase/ident-ish and one carries - _ : /
        if all(_CSS_TOKEN.match(w) for w in words) and any(re.search(r"[-_:/]", w) for w in words):
            return False
        return True
    return len(text) >= 3 and bool(_WORD.match(text))


def literals(path) -> list[str]:
    """Prose string literals of one Rust file, in source order (duplicates kept)."""
    toks = list(_tokenize(Path(path).read_text(encoding="utf-8")))
    stack: list[str | None] = []  # head of each open bracket: macro/call name, '#', '__test__', or None
    found: list[str] = []
    pending_test = False
    for idx, (kind, text) in enumerate(toks):
        prev = toks[idx - 1] if idx else (None, None)
        if kind == "punct" and text in "([{":
            head = None
            if prev[0] == "ident":
                head = prev[1]
            elif prev[1] == "!" and idx >= 2 and toks[idx - 2][0] == "ident":
                head = toks[idx - 2][1]
            elif prev[1] == "[" and idx >= 2 and toks[idx - 2][1] == "#":
                head = "#"
            if text == "[" and prev[1] in ("#", "!") and head is None:
                head = "#"  # #[...] and #![...]
            if text == "{" and pending_test:
                head, pending_test = "__test__", False
            stack.append(head)
        elif kind == "punct" and text in ")]}":
            if stack:
                stack.pop()
        elif kind == "punct" and text == ";":
            pending_test = False
        elif kind == "ident" and text == "test" and prev[1] == "(" and idx >= 2 and toks[idx - 2][1] == "cfg":
            pending_test = True  # #[cfg(test)] -> the next `{` opens a test-only block
        elif kind == "str":
            if any(h in NON_PROSE_CALLS or h in ("#", "__test__") for h in stack if h):
                continue
            if _in_attribute_position(toks, idx):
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
