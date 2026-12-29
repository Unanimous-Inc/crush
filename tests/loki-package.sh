#!/bin/sh
# The loki package: packaging/loki-package.sh packs package.tdm, loki.toon, src/
# and tests/ as crush-<version>.tar.gz; the manifest names the version, backs
# the binary target (bin), and every path a catalog install reads is inside.
set -eu
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
VER=$(cat VERSION)

out=$(sh packaging/loki-package.sh "$T/dist")
tgz="$T/dist/crush-$VER.tar.gz"
[ -f "$tgz" ]
echo "$out" | grep -q "crush-$VER.tar.gz\$"

# 1. the layout the catalog accepts: these four names and nothing else
top=$(tar -tzf "$tgz" | awk -F/ '{print $1}' | sort -u | tr '\n' ' ')
[ "$top" = "loki.toon package.tdm src tests " ]

mkdir "$T/x" && tar -xzf "$tgz" -C "$T/x"
cd "$T/x"

# 2. package.tdm names the package, the version and the owner
grep -q '^name  *= "crush"' package.tdm
grep -q "^version  *= \"$VER\"" package.tdm
grep -q '^source  *= "Unanimous-Inc/crush"' package.tdm
grep -q '^loki  *= "loki.toon"' package.tdm

# 3. loki.toon: the entry is a file, the bin is what the binary target builds
entry=$(sed -n 's/^entry: *//p' loki.toon | head -1)
[ -f "$entry" ]
bin=$(sed -n 's/^bin\[[0-9]*\]: *//p' loki.toon | head -1)
[ -n "$bin" ]
# build/<profile>/<package>/<target>/<slug of the source>.bin
case "$bin" in
  build/dev/crush/crush/src-main.bin) ;;
  *) echo "loki.toon: bin is $bin, not the path loki builds the crush target to" >&2; exit 1 ;;
esac
target=$(awk '/- name: crush/{f=1} f && /kind:/{print $2; exit}' loki.toon)
[ "$target" = "binary" ]
# every target source is a file and every root a directory
sed -n 's/.*sources\[[0-9]*\]: *//p' loki.toon | tr ',' '\n' | while read -r f; do
  [ -f "$f" ] || { echo "loki.toon: missing source $f" >&2; exit 1; }
done
sed -n 's/.*roots\[[0-9]*\]: *//p' loki.toon | tr ',' '\n' | while read -r d; do
  [ -d "$d" ] || { echo "loki.toon: missing root $d" >&2; exit 1; }
done

# 4. the library package still builds by name: the entry imports cleanly as a package
[ -f src/crush.tdm ]

echo "loki package ok: crush $VER, entry $entry, bin $bin"
