#!/bin/sh
# The BWT engine's stage-by-stage test: suffix array, transform, MTF, zero
# runs, rANS tables and coder, and whole pieces through the block entry points.
set -eu
TANDEM=${TANDEM:-tandem}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
"$TANDEM" build tests/bwt.tdm -o "$T/bwt-test"
"$T/bwt-test"
