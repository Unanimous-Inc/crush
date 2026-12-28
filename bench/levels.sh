#!/bin/sh
# Archive one file at each LZ level 1..9 with --engine lz and print the archive
# size and the wall clock of each run. Usage:
#   bench/levels.sh <file> [crush-binary]
set -eu
FILE=${1:?usage: bench/levels.sh <file> [crush-binary]}
BIN=${2:-bin/crush}
case "$BIN" in /*) ;; *) BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")" ;; esac
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
echo "file: $FILE  $(stat -c %s "$FILE") bytes"
for lv in 1 2 3 4 5 6 7 8 9; do
  start=$(date +%s%N)
  "$BIN" a "$FILE" -o "$T/l$lv.cr" --engine lz --level $lv -q
  end=$(date +%s%N)
  ms=$(( (end - start) / 1000000 ))
  echo "level $lv  $(stat -c %s "$T/l$lv.cr") bytes  $ms ms"
done
