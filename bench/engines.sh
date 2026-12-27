#!/bin/sh
# Archive one file and show which engine won each block, with sizes and wall
# clock. Usage: bench/engines.sh <file> [crush-binary]
set -eu
FILE=${1:?usage: bench/engines.sh <file> [crush-binary]}
BIN=${2:-bin/crush}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
start=$(date +%s%N)
"$BIN" a "$FILE" -o "$T/x.cr"
end=$(date +%s%N)
ms=$(( (end - start) / 1000000 ))
size=$(stat -c %s "$FILE")
arc=$(stat -c %s "$T/x.cr")
echo "file: $FILE  $size bytes -> $arc bytes  ($ms ms)"
"$BIN" l -v "$T/x.cr"
