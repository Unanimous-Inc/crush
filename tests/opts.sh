#!/bin/sh
# The archive options through the CLI: --engine, --block-shift and --no-dedup.
set -eu
BIN=${1:-bin/crush}
case "$BIN" in /*) ;; *) BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")" ;; esac
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
# compressible text, about 1 MB
i=0
while [ $i -lt 20 ]; do cat src/crush.tdm; i=$((i+1)); done > "$T/text.txt"

# 1. --engine lz: every block is lz or store, never bwt, and the archive
# round-trips.
"$BIN" a "$T/text.txt" -o "$T/lz.cr" --engine lz
"$BIN" t "$T/lz.cr"
"$BIN" l -v "$T/lz.cr" > "$T/lz.list"
grep -q '  lz  ' "$T/lz.list"
if grep -q '  bwt  ' "$T/lz.list"; then echo "lz engine produced a bwt block" >&2; exit 1; fi
mkdir "$T/lzout" && "$BIN" x "$T/lz.cr" -o "$T/lzout" && cmp "$T/text.txt" "$T/lzout/text.txt"

# 2. --engine bwt: every block is bwt or store, never lz.
"$BIN" a "$T/text.txt" -o "$T/bwt.cr" --engine bwt
"$BIN" t "$T/bwt.cr"
"$BIN" l -v "$T/bwt.cr" > "$T/bwt.list"
grep -q '  bwt  ' "$T/bwt.list"
if grep -q '  lz  ' "$T/bwt.list"; then echo "bwt engine produced an lz block" >&2; exit 1; fi
mkdir "$T/bwtout" && "$BIN" x "$T/bwt.cr" -o "$T/bwtout" && cmp "$T/text.txt" "$T/bwtout/text.txt"

# 3. --engine store: every block is stored and the archive is larger than the
# input.
"$BIN" a "$T/text.txt" -o "$T/store.cr" --engine store
"$BIN" t "$T/store.cr"
"$BIN" l -v "$T/store.cr" > "$T/store.list"
if grep -q '  lz  \|  bwt  ' "$T/store.list"; then echo "store engine compressed a block" >&2; exit 1; fi
grep -q '  store  ' "$T/store.list"
[ "$(stat -c %s "$T/store.cr")" -gt "$(stat -c %s "$T/text.txt")" ]
mkdir "$T/storeout" && "$BIN" x "$T/store.cr" -o "$T/storeout" && cmp "$T/text.txt" "$T/storeout/text.txt"

# 4. --block-shift 16 cuts the same file into more blocks than the default 19,
# and the header records the shift.
"$BIN" a "$T/text.txt" -o "$T/def.cr"
"$BIN" l -v "$T/def.cr" > "$T/def.list"
"$BIN" a "$T/text.txt" -o "$T/s16.cr" --block-shift 16 --engine lz
"$BIN" t "$T/s16.cr"
"$BIN" l -v "$T/s16.cr" > "$T/s16.list"
n_def=$(grep -c '  block ' "$T/def.list")
n_16=$(grep -c '  block ' "$T/s16.list")
[ "$n_16" -gt "$n_def" ]
[ "$(od -An -tu1 -j7 -N1 "$T/s16.cr" | tr -d ' ')" = "16" ]
[ "$(od -An -tu1 -j7 -N1 "$T/def.cr" | tr -d ' ')" = "19" ]
mkdir "$T/s16out" && "$BIN" x "$T/s16.cr" -o "$T/s16out" && cmp "$T/text.txt" "$T/s16out/text.txt"

# 5. --no-dedup: a tree with a copy stores the copy again, so no block is a
# reference and the archive is larger.
mkdir -p "$T/tree"
cp "$T/text.txt" "$T/tree/a.txt"
cp "$T/text.txt" "$T/tree/b.txt"
"$BIN" a "$T/tree" -o "$T/dedup.cr"
"$BIN" l -v "$T/dedup.cr" > "$T/dedup.list"
grep -q '  dup  ' "$T/dedup.list"
"$BIN" a "$T/tree" -o "$T/nodedup.cr" --no-dedup
"$BIN" t "$T/nodedup.cr"
"$BIN" l -v "$T/nodedup.cr" > "$T/nodedup.list"
if grep -q '  dup  ' "$T/nodedup.list"; then echo "--no-dedup still wrote a reference" >&2; exit 1; fi
[ "$(stat -c %s "$T/nodedup.cr")" -gt "$(stat -c %s "$T/dedup.cr")" ]
mkdir "$T/ndout" && "$BIN" x "$T/nodedup.cr" -o "$T/ndout"
cmp "$T/tree/a.txt" "$T/ndout/tree/a.txt"
cmp "$T/tree/b.txt" "$T/ndout/tree/b.txt"

# 6. An unknown engine and a non-numeric shift are refused.
if "$BIN" a "$T/text.txt" -o "$T/bad.cr" --engine bogus 2>/dev/null; then
  echo "crush accepted an unknown engine" >&2
  exit 1
fi
if "$BIN" a "$T/text.txt" -o "$T/bad.cr" --block-shift nope 2>/dev/null; then
  echo "crush accepted a non-numeric block shift" >&2
  exit 1
fi

echo "options ok: lz $(stat -c %s "$T/lz.cr") bwt $(stat -c %s "$T/bwt.cr") store $(stat -c %s "$T/store.cr") blocks $n_def/$n_16 dedup $(stat -c %s "$T/dedup.cr") nodedup $(stat -c %s "$T/nodedup.cr")"
