#!/bin/sh
# --level: the LZ parse effort from 1 (fewest chain links) to 9 (most, plus
# lazy matching). The default is 3, the level whose parse the engine started
# with; higher levels must never make an archive larger on this text.
set -eu
BIN=${1:-bin/crush}
case "$BIN" in /*) ;; *) BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")" ;; esac
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
python3 - "$T/in.txt" <<'PY'
import sys
words = ["the", "quick", "brown", "fox", "jumps", "over", "lazy", "dog",
         "alpha", "beta", "gamma", "delta", "epsilon", "zeta"]
x = 777
out = []
n = 0
while n < 400000:
    x = (x * 1103515 + 12345) % 2147483648
    w = words[(x // 65536) % len(words)]
    out.append(w)
    out.append(" ")
    n += len(w) + 1
open(sys.argv[1], "w").write("".join(out))
PY

for lv in 1 3 9; do
  "$BIN" a "$T/in.txt" -o "$T/l$lv.cr" --engine lz --level $lv -q
done
"$BIN" a "$T/in.txt" -o "$T/def.cr" --engine lz -q

# The default is level 3: an explicit --level 3 gives the same archive.
cmp "$T/l3.cr" "$T/def.cr"

# Every level verifies and extracts to the same bytes.
for lv in 1 3 9; do
  "$BIN" t "$T/l$lv.cr" -q
  mkdir "$T/out$lv"
  "$BIN" x "$T/l$lv.cr" -o "$T/out$lv" -q
  cmp "$T/in.txt" "$T/out$lv/in.txt"
done

# More effort never makes the archive larger on this text.
s1=$(stat -c %s "$T/l1.cr")
s3=$(stat -c %s "$T/l3.cr")
s9=$(stat -c %s "$T/l9.cr")
[ "$s9" -le "$s3" ]
[ "$s3" -le "$s1" ]

# Out-of-range levels clamp: 0 is level 1, 99 is level 9.
"$BIN" a "$T/in.txt" -o "$T/l0.cr" --engine lz --level 0 -q
"$BIN" a "$T/in.txt" -o "$T/l99.cr" --engine lz --level 99 -q
cmp "$T/l0.cr" "$T/l1.cr"
cmp "$T/l99.cr" "$T/l9.cr"

# A non-numeric level is refused.
if "$BIN" a "$T/in.txt" -o "$T/ln.cr" --engine lz --level x -q 2>/dev/null; then
  echo "--level accepted a non-number" >&2
  exit 1
fi

echo "level ok: l1 $(stat -c %s "$T/l1.cr") l3 $s3 l9 $s9"
