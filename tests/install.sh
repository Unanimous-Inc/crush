#!/bin/sh
# The release package and installer: packaging/package.sh packs the binary as
# crush-<version>-<os>-<arch>.tar.gz, install.sh unpacks it into a prefix, and
# the installed binary answers --version, --help and info and round-trips a
# file.
set -eu
BIN=${1:-bin/crush}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
VER=$(cat VERSION)

# 1. package the binary
out=$(sh packaging/package.sh "$BIN" "$T/dist")
tgz="$T/dist/crush-$VER-linux-x86_64.tar.gz"
[ -f "$tgz" ]
tar -tzf "$tgz" | grep -qx crush
echo "$out" | grep -q 'crush-.*\.tar\.gz$'

# 2. install from that tarball into a prefix, checked against the sums file
printf '%s\n' "$out" > "$T/SHA256SUMS"
CRUSH_TARBALL="$tgz" CRUSH_SUMS="$T/SHA256SUMS" CRUSH_PREFIX="$T/prefix" sh install.sh > "$T/install.txt"
[ -x "$T/prefix/bin/crush" ]
grep -q 'install' "$T/install.txt"
grep -q 'checksum ok' "$T/install.txt"
grep -q 'PATH' "$T/install.txt"

# 2a. a tarball that does not match the sums is refused, and nothing is installed
mkdir -p "$T/tam"
cp "$tgz" "$T/tam/$(basename "$tgz")"
printf 'x' >> "$T/tam/$(basename "$tgz")"
if CRUSH_TARBALL="$T/tam/$(basename "$tgz")" CRUSH_SUMS="$T/SHA256SUMS" CRUSH_PREFIX="$T/nope" sh install.sh > "$T/bad.txt" 2>&1; then
  echo "install accepted a tarball that does not match its checksum" >&2
  exit 1
fi
grep -q 'does not match its checksum' "$T/bad.txt"
[ ! -e "$T/nope/bin/crush" ]
# and a sums file with no line for the file is refused too
: > "$T/empty-sums"
if CRUSH_TARBALL="$tgz" CRUSH_SUMS="$T/empty-sums" CRUSH_PREFIX="$T/nope" sh install.sh > "$T/noline.txt" 2>&1; then
  echo "install accepted a sums file with no line for the tarball" >&2
  exit 1
fi
grep -q 'has no line for' "$T/noline.txt"

# 3. the installed binary answers
[ "$("$T/prefix/bin/crush" --version)" = "crush $VER" ]
"$T/prefix/bin/crush" --help | grep -q 'crush info'
"$T/prefix/bin/crush" info | grep -q "^crush $VER$"
"$T/prefix/bin/crush" info | grep -q '^engines'

# 4. it works from anywhere
printf 'hello crush\n' > "$T/in.txt"
( cd "$T" && "$T/prefix/bin/crush" a in.txt -o in.cr -q && "$T/prefix/bin/crush" t in.cr -q \
  && "$T/prefix/bin/crush" x in.cr -o out -q && cmp in.txt out/in.txt )

# 5. a second install overwrites the first, and an unknown OS is refused.
CRUSH_TARBALL="$tgz" CRUSH_SUMS="$T/SHA256SUMS" CRUSH_PREFIX="$T/prefix" sh install.sh > /dev/null
if CRUSH_TARBALL="$tgz" CRUSH_PREFIX="$T/prefix" CRUSH_OS=plan9 sh packaging/package.sh "$BIN" "$T/bad" 2>/dev/null; then
  echo "package accepted an unknown os" >&2
  exit 1
fi

# 6. a sums file written with ./ in front of the names (the release's own
#    `sha256sum ./*.tar.gz` shape) is accepted too.
mkdir -p "$T/dotsums"
cp "$tgz" "$T/dotsums/"
( cd "$T/dotsums" && sha256sum ./*.tar.gz > SHA256SUMS )
head -1 "$T/dotsums/SHA256SUMS" | grep -q '\./'
CRUSH_TARBALL="$T/dotsums/$(basename "$tgz")" CRUSH_SUMS="$T/dotsums/SHA256SUMS" CRUSH_PREFIX="$T/prefix2" sh install.sh > "$T/dot.txt"
grep -q 'checksum ok' "$T/dot.txt"
[ -x "$T/prefix2/bin/crush" ]

echo "install ok: crush $VER at $T/prefix/bin/crush ($(stat -c %s "$T/prefix/bin/crush" 2>/dev/null || stat -f %z "$T/prefix/bin/crush") bytes)"
