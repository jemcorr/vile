#!/bin/sh
# Lists vitest cases in app/src that have no `/// vitest:` port in the Rust crates.
# A case is accounted for by `/// vitest: <file> "<title>"` on its Rust port, or by
# `// vitest-skip: <file> "<title>" <reason>` when it has no meaning outside the DOM.
# Usage: tools/vitest-coverage.sh [--all]   (--all also prints the mapped cases)
set -eu
cd "$(dirname "$0")/.."
exec python3 -I - "$@" <<'PY'
import re, sys, pathlib
root = pathlib.Path(".")
call = re.compile(r'\b(describe|it|test)(?:\.each\([^)]*\))?\s*\(\s*(["\'`])((?:\\.|(?!\2).)*)\2')
cases = []
for f in sorted((root / "app/src").rglob("*.test.ts")):
    rel = f.relative_to(root / "app/src").as_posix()
    stack = []  # (title, depth)
    depth = 0
    for line in f.read_text().splitlines():
        for m in call.finditer(line):
            kind, title = m.group(1), m.group(3)
            while stack and stack[-1][1] >= depth:
                stack.pop()
            if kind == "describe":
                stack.append((title, depth))
            else:
                cases.append((rel, " > ".join([t for t, _ in stack] + [title])))
        depth += line.count("{") - line.count("}")
        while stack and stack[-1][1] >= depth:
            stack.pop()
mapped = set()
for f in (root / "crates").rglob("*.rs"):
    if "target" in f.parts:
        continue
    for m in re.finditer(r'(?m)//[/!]?\s*vitest(?:-skip)?:\s*(\S+)\s+"(.*?)"(?=[ \t]|$)', f.read_text()):
        mapped.add((m.group(1).removeprefix("lib/").removeprefix("app/src/"), m.group(2)))
def key(rel): return rel.removeprefix("lib/")
def ported(rel, title):
    if (key(rel), title) in mapped:
        return True
    if "${" not in title:
        return False
    pat = re.compile(re.sub(r"\\\$\\\{[^}]*\\\}", ".+", re.escape(title)) + "$")
    return any(r == key(rel) and pat.match(t) for r, t in mapped)
missing = [(r, t) for r, t in cases if not ported(r, t)]
by_file = {}
for r, t in cases:
    by_file.setdefault(r, [0, 0])[0] += 1
for r, t in missing:
    by_file[r][1] += 1
for r, (n, miss) in by_file.items():
    print(f"{r}: {n - miss}/{n} ported")
print()
for r, t in missing:
    print(f'MISSING {r} "{t}"')
if "--all" in sys.argv:
    for r, t in cases:
        if (r, t) not in missing:
            print(f'ok {r} "{t}"')
print(f"\n{len(cases) - len(missing)}/{len(cases)} vitest cases ported")
PY
