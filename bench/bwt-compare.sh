#!/bin/sh
# Run two BWT stage-bench binaries on the same 256 KiB block, interleaved, so
# a loaded machine hits both the same way, and print the load average beside
# each run. Usage: bench/bwt-compare.sh <before-binary> <after-binary> [reps]
set -eu
BEFORE=${1:?usage: bench/bwt-compare.sh <before-binary> <after-binary> [reps]}
AFTER=${2:?usage: bench/bwt-compare.sh <before-binary> <after-binary> [reps]}
REPS=${3:-3}
i=0
while [ "$i" -lt "$REPS" ]; do
  i=$((i + 1))
  echo "=== before run $i load $(cut -d' ' -f1 /proc/loadavg)"
  "$BEFORE"
  echo "=== after run $i load $(cut -d' ' -f1 /proc/loadavg)"
  "$AFTER"
done
