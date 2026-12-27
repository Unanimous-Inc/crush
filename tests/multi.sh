#!/bin/sh
# Multi-file archives through the CLI: archive a directory tree with files, a
# subdirectory, a symlink, modes and times; list it, test it, extract it into
# a fresh directory, and compare the tree.
set -eu
BIN=${1:-bin/crush}
case "$BIN" in /*) ;; *) BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")" ;; esac
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/src/sub"
printf 'alpha\n' > "$T/src/a.txt"
printf 'beta\n' > "$T/src/sub/b.txt"
cp "$T/src/a.txt" "$T/src/sub/copy.txt"
ln -s a.txt "$T/src/link"
chmod 640 "$T/src/a.txt"
chmod 750 "$T/src/sub"
touch -d '2020-01-02 03:04:05' "$T/src/a.txt" "$T/src/sub/b.txt" "$T/src/sub/copy.txt" "$T/src/sub"
touch -h -d '2020-01-02 03:04:05' "$T/src/link"
(cd "$T" && "$BIN" a src -o tree.cr)
"$BIN" t "$T/tree.cr"
"$BIN" l "$T/tree.cr" > "$T/list.txt"
grep -q '^dir   src$' "$T/list.txt"
grep -q '^dir   src/sub$' "$T/list.txt"
grep -q '^link  src/link -> a.txt$' "$T/list.txt"
grep -q '  src/a.txt$' "$T/list.txt"
grep -q '  src/sub/b.txt$' "$T/list.txt"
mkdir "$T/out"
"$BIN" x "$T/tree.cr" -o "$T/out"
cmp "$T/src/a.txt" "$T/out/src/a.txt"
cmp "$T/src/sub/b.txt" "$T/out/src/sub/b.txt"
cmp "$T/src/sub/copy.txt" "$T/out/src/sub/copy.txt"
[ "$(readlink "$T/out/src/link")" = "a.txt" ]
[ "$(stat -c %a "$T/out/src/a.txt")" = "640" ]
[ "$(stat -c %a "$T/out/src/sub")" = "750" ]
[ "$(stat -c %Y "$T/out/src/a.txt")" = "$(stat -c %Y "$T/src/a.txt")" ]
[ "$(stat -c %Y "$T/out/src/sub")" = "$(stat -c %Y "$T/src/sub")" ]
# several paths in one archive, and the default output name
(cd "$T" && "$BIN" a src/a.txt src/sub/b.txt -o two.cr)
"$BIN" l "$T/two.cr" | grep -q '  src/a.txt$'
"$BIN" l "$T/two.cr" | grep -q '  src/sub/b.txt$'
(cd "$T" && "$BIN" a src/a.txt)
[ -f "$T/src/a.txt.cr" ]
# an absolute input is stored by its last component
"$BIN" a "$T/src/sub" -o "$T/abs.cr"
"$BIN" l "$T/abs.cr" | grep -q '  sub/b.txt$'
echo "multi ok: $(stat -c %s "$T/tree.cr") bytes"
