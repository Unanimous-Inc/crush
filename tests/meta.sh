#!/bin/sh
# Ownership (uid/gid) and hard links through the CLI: the archive records the
# owner of every entry, and two names for one inode come back as two names
# for one inode.
set -eu
BIN=${1:-bin/crush}
case "$BIN" in /*) ;; *) BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")" ;; esac
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/src/sub"
printf 'alpha\n' > "$T/src/a.txt"
printf 'beta\n' > "$T/src/sub/b.txt"
ln "$T/src/a.txt" "$T/src/hard.txt"
ln "$T/src/sub/b.txt" "$T/src/sub/b2.txt"
ln -s a.txt "$T/src/link"

(cd "$T" && "$BIN" a src -o tree.cr -q)
[ -f "$T/tree.cr" ]

# 1. The listing shows the two hard links and the three files, not five files.
"$BIN" l "$T/tree.cr" > "$T/l.txt"
grep -q '^hard  src/hard.txt -> src/a.txt$' "$T/l.txt"
grep -q '^hard  src/sub/b2.txt -> src/sub/b.txt$' "$T/l.txt"
[ "$(grep -c '^[0-9]' "$T/l.txt")" -eq 2 ]
[ "$(grep -c '^hard  ' "$T/l.txt")" -eq 2 ]
"$BIN" l -i src/hard.txt "$T/tree.cr" > "$T/l2.txt"
grep -q '^hard  src/hard.txt -> src/a.txt$' "$T/l2.txt"

# 2. Extraction makes hard links: same inode, link count 2.
mkdir "$T/out"
"$BIN" x "$T/tree.cr" -o "$T/out" -q
cmp "$T/src/a.txt" "$T/out/src/a.txt"
cmp "$T/src/a.txt" "$T/out/src/hard.txt"
[ "$(stat -c %i "$T/out/src/a.txt")" = "$(stat -c %i "$T/out/src/hard.txt")" ]
[ "$(stat -c %h "$T/out/src/a.txt")" -eq 2 ]
[ "$(stat -c %i "$T/out/src/sub/b.txt")" = "$(stat -c %i "$T/out/src/sub/b2.txt")" ]
[ "$(stat -c %h "$T/out/src/sub/b.txt")" -eq 2 ]

# 3. Ownership: the archive keeps the owner of every entry, and extraction
# restores it (the same user here, so the check is that nothing is lost).
[ "$(stat -c %u:%g "$T/out/src/a.txt")" = "$(stat -c %u:%g "$T/src/a.txt")" ]
[ "$(stat -c %u:%g "$T/out/src/sub")" = "$(stat -c %u:%g "$T/src/sub")" ]

# 4. A filter that names only the hard link still brings its target, and the
# link is made.
mkdir "$T/one"
"$BIN" x "$T/tree.cr" -o "$T/one" -i src/hard.txt -q
[ -f "$T/one/src/a.txt" ]
[ -f "$T/one/src/hard.txt" ]
[ "$(stat -c %i "$T/one/src/a.txt")" = "$(stat -c %i "$T/one/src/hard.txt")" ]
[ ! -e "$T/one/src/sub" ]

echo "meta ok: $(stat -c %s "$T/tree.cr") bytes"
