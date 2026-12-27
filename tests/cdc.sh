#!/bin/sh
# The content-defined splitter's test: bounds, determinism, and cuts that
# depend on the bytes rather than on their offset.
set -eu
TANDEM=${TANDEM:-tandem}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
"$TANDEM" build tests/cdc.tdm -o "$T/cdc-test"
"$T/cdc-test"
