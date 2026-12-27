#!/bin/sh
# Selective extraction and listing (-i), overwrite control (-f) and quiet (-q).
set -eu
BIN=${1:-bin/crush}
case "$BIN" in /*) ;; *) BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")" ;; esac
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/src/sub"
printf 'alpha\n' > "$T/src/a.txt"
printf 'beta\n' > "$T/src/sub/b.txt"
printf 'gamma\n' > "$T/src/sub/c.txt"
ln -s a.txt "$T/src/link"
(cd "$T" && "$BIN" a src -o tree.cr -q)
[ -f "$T/tree.cr" ]

# 1. -i on l: only the matching entries are listed.
"$BIN" l -i src/sub "$T/tree.cr" > "$T/l1.txt"
grep -q '  src/sub/b.txt$' "$T/l1.txt"
grep -q '  src/sub/c.txt$' "$T/l1.txt"
grep -q '^dir   src/sub$' "$T/l1.txt"
if grep -q 'src/a.txt\|src/link\|^dir   src$' "$T/l1.txt"; then echo "-i listed a non-matching entry" >&2; exit 1; fi
"$BIN" l -i src/a.txt "$T/tree.cr" > "$T/l2.txt"
grep -q '  src/a.txt$' "$T/l2.txt"
[ "$(wc -l < "$T/l2.txt")" -eq 1 ]
"$BIN" l -i src/a.txt -i src/sub "$T/tree.cr" > "$T/l3.txt"
grep -q '  src/a.txt$' "$T/l3.txt"
grep -q '  src/sub/b.txt$' "$T/l3.txt"
grep -q '^dir   src/sub$' "$T/l3.txt"

# 2. -i on x: only the matching entries are extracted, and nothing else is
# written.
mkdir "$T/out1"
"$BIN" x "$T/tree.cr" -o "$T/out1" -i src/sub -q
[ -f "$T/out1/src/sub/b.txt" ]
[ -f "$T/out1/src/sub/c.txt" ]
[ ! -e "$T/out1/src/a.txt" ]
[ ! -e "$T/out1/src/link" ]
cmp "$T/src/sub/b.txt" "$T/out1/src/sub/b.txt"
mkdir "$T/out2"
"$BIN" x "$T/tree.cr" -o "$T/out2" -i src/a.txt -i src/link -q
[ -f "$T/out2/src/a.txt" ]
[ "$(readlink "$T/out2/src/link")" = "a.txt" ]
[ ! -e "$T/out2/src/sub" ]
mkdir "$T/out3"
"$BIN" x "$T/tree.cr" -o "$T/out3" -i nope -q
[ -z "$(ls -A "$T/out3")" ]

# 3. -f on a: refuses to overwrite an existing archive without -f, overwrites
# with it.
if "$BIN" a "$T/src" -o "$T/tree.cr" -q 2>/dev/null; then
  echo "crush a overwrote an existing archive without -f" >&2
  exit 1
fi
"$BIN" a "$T/src" -o "$T/tree.cr" -f -q
"$BIN" t "$T/tree.cr" -q

# 4. -f on x: refuses to overwrite an existing file without -f, overwrites
# with it.
printf 'changed\n' > "$T/out1/src/sub/b.txt"
if "$BIN" x "$T/tree.cr" -o "$T/out1" -i src/sub -q 2>/dev/null; then
  echo "crush x overwrote an existing file without -f" >&2
  exit 1
fi
[ "$(cat "$T/out1/src/sub/b.txt")" = "changed" ]
"$BIN" x "$T/tree.cr" -o "$T/out1" -i src/sub -f -q
cmp "$T/src/sub/b.txt" "$T/out1/src/sub/b.txt"

# 5. -f on z: refuses to overwrite an existing output without -f.
python3 - "$T" <<'PY'
import sys, gzip, os
t = sys.argv[1]
text = (b"the quick brown fox jumps over the lazy dog. " * 200)
open(os.path.join(t, 'in.gz'), 'wb').write(gzip.compress(text, compresslevel=1, mtime=0))
PY
"$BIN" z "$T/in.gz" -o "$T/out.gz" -q
[ -f "$T/out.gz" ]
if "$BIN" z "$T/in.gz" -o "$T/out.gz" -q 2>/dev/null; then
  echo "crush z overwrote an existing output without -f" >&2
  exit 1
fi
"$BIN" z "$T/in.gz" -o "$T/out.gz" -f -q

# 6. -q: no summary lines on a, x, t and z; without -q the summary is printed.
[ -z "$("$BIN" a "$T/src" -o "$T/quiet.cr" -q)" ]
[ -z "$("$BIN" t "$T/quiet.cr" -q)" ]
mkdir "$T/outq"
[ -z "$("$BIN" x "$T/quiet.cr" -o "$T/outq" -q)" ]
[ -z "$("$BIN" z "$T/in.gz" -o "$T/quiet.gz" -q)" ]
[ -n "$("$BIN" t "$T/quiet.cr")" ]

# 7. -- ends the flags: a path that starts with - is still a path.
printf 'dash\n' > "$T/-dash.txt"
(cd "$T" && "$BIN" a -o dash.cr -q -- -dash.txt)
"$BIN" l "$T/dash.cr" | grep -q '  -dash.txt$'

echo "select ok: $(stat -c %s "$T/tree.cr") bytes"
