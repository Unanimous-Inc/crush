#!/bin/sh
# Integrity reporting (crush t names the first bad entry) and the stdin/stdout
# streaming that lets crush sit in a pipe.
set -eu
BIN=${1:-bin/crush}
case "$BIN" in /*) ;; *) BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")" ;; esac
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/src/sub"
python3 - "$T/src/a.txt" <<'PY'
import sys
x = 7
out = []
n = 0
while n < 40000:
    x = (x * 1103515 + 12345) % 2147483648
    w = ["alpha", "beta", "gamma", "delta", "epsilon"][(x // 65536) % 5]
    out.append(w)
    out.append(" ")
    n += len(w) + 1
open(sys.argv[1], "w").write("".join(out))
PY
printf 'second file\n' > "$T/src/sub/b.txt"

# 1. crush t on a good archive names the counts.
(cd "$T" && "$BIN" a src -o tree.cr -q)
"$BIN" t "$T/tree.cr" > "$T/t.txt"
grep -q '^crush: ok (2 files,' "$T/t.txt"

# 2. A flipped byte inside the first block is refused, and the message names
# the block and the file that owns it.
python3 - "$T/tree.cr" "$T/bad.cr" <<'PY'
import sys
b = bytearray(open(sys.argv[1], 'rb').read())
b[40] ^= 0xFF
open(sys.argv[2], 'wb').write(bytes(b))
PY
if "$BIN" t "$T/bad.cr" > "$T/bad.txt" 2>&1; then
  echo "crush t accepted a corrupted archive" >&2
  exit 1
fi
grep -q 'block 0 (' "$T/bad.txt"
grep -q 'src/a.txt' "$T/bad.txt"

# 3. A truncated archive names the index.
head -c $(( $(stat -c %s "$T/tree.cr") - 40 )) "$T/tree.cr" > "$T/cut.cr"
if "$BIN" t "$T/cut.cr" > "$T/cut.txt" 2>&1; then
  echo "crush t accepted a truncated archive" >&2
  exit 1
fi

# 4. stdin: archive from a pipe and read it back.
(cd "$T/.." && true)
"$BIN" a - -o - < "$T/src/a.txt" > "$T/pipe.cr"
"$BIN" t "$T/pipe.cr" -q
"$BIN" l "$T/pipe.cr" > "$T/l.txt"
grep -q '  stdin$' "$T/l.txt"
mkdir "$T/out"
"$BIN" x "$T/pipe.cr" -o "$T/out" -q
cmp "$T/src/a.txt" "$T/out/stdin"

# 5. the same through pipes: l and t read the archive from stdin.
"$BIN" l - < "$T/pipe.cr" | grep -q '  stdin$'
"$BIN" t - < "$T/pipe.cr" -q

# 6. a whole pipeline: a file through the stream archive into a tree.
"$BIN" a "$T/src" -o - -q | "$BIN" x - -o "$T/out2" -q
cmp "$T/src/a.txt" "$T/out2/src/a.txt"
cmp "$T/src/sub/b.txt" "$T/out2/src/sub/b.txt"

# 7. an explicit -o - writes the archive to stdout.
"$BIN" a "$T/src" -o - -q > "$T/tree2.cr"
cmp "$T/tree.cr" "$T/tree2.cr"

echo "stream ok: $(stat -c %s "$T/tree.cr") bytes"
