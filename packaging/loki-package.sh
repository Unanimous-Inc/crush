#!/bin/sh
# Pack the loki package tarball: crush-<version>.tar.gz, holding package.tdm,
# loki.toon, src/ and tests/ at the top level and nothing else (the layout the
# catalog accepts). Pulls package.tdm's version against VERSION.
# usage: packaging/loki-package.sh [outdir]
set -eu
OUT=${1:-dist}
VERSION=$(tr -d '[:space:]' < VERSION)
declared=$(sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' package.tdm | head -1)
[ "$declared" = "$VERSION" ] || { echo "loki-package: package.tdm says '$declared' but VERSION says '$VERSION'" >&2; exit 1; }
name="crush-${VERSION}.tar.gz"
mkdir -p "$OUT"
tar -czf "$OUT/$name" \
  --exclude='*.orig' --exclude='*~' \
  package.tdm loki.toon src tests
if command -v sha256sum >/dev/null 2>&1; then
  ( cd "$OUT" && sha256sum "$name" )
else
  ( cd "$OUT" && shasum -a 256 "$name" )
fi
