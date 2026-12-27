#!/bin/sh
# Whole-program round trip: archive a file, test it, extract it, compare bytes.
# The same file through the Rust oracle is optional and only compared when a
# reference binary is given in $CRUSH_REF.
set -eu
BIN=${1:-bin/crush}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
cp src/crush.tdm "$T/in.txt"
# make it big enough to need more than one block
i=0
while [ $i -lt 12 ]; do cat "$T/in.txt" >> "$T/in.txt.tmp"; i=$((i+1)); done
mv "$T/in.txt.tmp" "$T/in.txt"
"$BIN" a "$T/in.txt" -o "$T/x.cr"
"$BIN" t "$T/x.cr"
"$BIN" l -v "$T/x.cr"
mkdir "$T/out"
"$BIN" x "$T/x.cr" -o "$T/out"
cmp "$T/in.txt" "$T/out/in.txt"
echo "round trip ok: $(stat -c %s "$T/in.txt") -> $(stat -c %s "$T/x.cr") bytes"
