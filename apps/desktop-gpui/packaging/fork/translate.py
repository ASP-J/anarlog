#!/usr/bin/env python3
"""Rewrites the app's interface strings with a language pack while it is built.

The Rust sources stay in English, so the fork follows upstream without conflicts; the
pack (pt-BR.json) is the only file to maintain. build-fork.sh keeps a copy of src/,
runs `translate.py apply`, builds, and puts the copy back.

  translate.py apply <src> <pack.json>     rewrite literals in place
  translate.py missing <src> <pack.json>   list interface strings the pack lacks

What is rewritten: whole string literals outside test modules, on lines that do not
look like data (SQL, JSON, logging, comparisons with stored values). A line ending in
`// i18n:keep` is never touched. When a literal of a file also sits on a data line,
that file keeps it in English everywhere, so labels and the code that compares them
stay in step. "everywhere" entries are replaced on every line of their file ("*" is
all files), for labels whose logic lives beside them.
"""

import json
import os
import re
import sys

LITERAL = re.compile(r'"((?:[^"\\\n]|\\.)*)"')
DATA_LINE = (
    "execute(", "statement(", "sqlx::", "tracing::", "SELECT ", "INSERT ", "UPDATE ",
    "include_bytes", "include_str", "debug_assert", "expect(", "unreachable!", "panic!",
    "#[", "json!(", ".bind(", "env!", "cfg!", "starts_with(", "ends_with(",
    "strip_prefix(", "contains(", "Regex", ".header(", "key ==", "key.as_str()",
    "keystroke", '"type"',
)
KEEP = "i18n:keep"
TESTS = "#[cfg(test)]\nmod tests"


def files(src):
    for folder, _, names in os.walk(src):
        for name in sorted(names):
            path = os.path.join(folder, name)
            relative = os.path.relpath(path, src)
            if name.endswith(".rs") and "test" not in name and "/tests/" not in path:
                yield path, relative


def split(text):
    cut = text.find(TESTS)
    return (text, "") if cut < 0 else (text[:cut], text[cut:])


def is_data(line):
    stripped = line.strip()
    return stripped.startswith("//") or any(token in line for token in DATA_LINE)


def looks_like_text(literal):
    if len(literal) < 2 or len(literal) > 200 or not re.search(r"[A-Za-z]{2}", literal):
        return False
    if not re.match(r'^[A-Z“"(]', literal):
        return False
    if re.fullmatch(r"[A-Za-z0-9_\-./:]+", literal) and (
        literal.upper() == literal
        or any(c in literal for c in "_/.")
        or re.search(r"[a-z][A-Z]", literal)
    ):
        return False
    return True


def apply(src, pack):
    strings, everywhere = pack["strings"], pack.get("everywhere", {})
    skipped = set(pack.get("skip_files", []))
    changed = 0
    for path, relative in files(src):
        if relative in skipped:
            continue
        code, tests = split(open(path, encoding="utf-8").read())
        lines = code.split("\n")
        forced = dict(everywhere.get("*", {}), **everywhere.get(relative, {}))
        # Literals also used on a data line stay as they are in this file.
        pinned = set()
        for line in lines:
            if KEEP not in line and not line.strip().startswith("//") and is_data(line):
                pinned.update(m.group(1) for m in LITERAL.finditer(line))
        for index, line in enumerate(lines):
            if KEEP in line or line.strip().startswith("//"):
                continue
            data = is_data(line)

            def replace(match):
                literal = match.group(1)
                if literal in forced:
                    return '"' + forced[literal] + '"'
                if not data and literal not in pinned and literal in strings:
                    return '"' + strings[literal] + '"'
                return match.group(0)

            lines[index] = LITERAL.sub(replace, line)
        translated = "\n".join(lines)
        if translated != code:
            open(path, "w", encoding="utf-8").write(translated + tests)
            changed += 1
    print(f"translated {changed} files")


def missing(src, pack):
    known = set(pack["strings"])
    skipped = set(pack.get("skip_files", []))
    found = set()
    for path, relative in files(src):
        if relative in skipped:
            continue
        code, _ = split(open(path, encoding="utf-8").read())
        for line in code.split("\n"):
            if KEEP in line or is_data(line):
                continue
            found.update(
                m.group(1) for m in LITERAL.finditer(line) if looks_like_text(m.group(1))
            )
    for literal in sorted(found - known):
        print(literal)


if __name__ == "__main__":
    command, src, pack_path = sys.argv[1:4]
    pack = json.load(open(pack_path, encoding="utf-8"))
    {"apply": apply, "missing": missing}[command](src, pack)
