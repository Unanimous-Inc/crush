#!/bin/sh
# The command line surface: --version, info, --help, combined short flags,
# attached values, and the -p progress line on stderr.
set -eu
BIN=${1:-bin/crush}
case "$BIN" in /*) ;; *) BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")" ;; esac
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
VER=$(cat VERSION)
mkdir -p "$T/src/sub"
printf 'alpha\n' > "$T/src/a.txt"
printf 'beta\n' > "$T/src/sub/b.txt"
ln -s a.txt "$T/src/link"

# 1. --version and -V print the version the VERSION file carries.
[ "$("$BIN" --version)" = "crush $VER" ]
[ "$("$BIN" -V)" = "crush $VER" ]

# 2. info names the machine and the engines.
"$BIN" info > "$T/info.txt"
grep -q "^crush $VER$" "$T/info.txt"
grep -q "^engines    store, lz, bwt" "$T/info.txt"
grep -q "^format     crush container v1" "$T/info.txt"
grep -q "^cores      [0-9]" "$T/info.txt"

# 3. --help and no arguments print the usage, which names the commands.
"$BIN" --help > "$T/help.txt"
grep -q "crush info" "$T/help.txt"
grep -q "crush a <path>" "$T/help.txt"
"$BIN" > "$T/noargs.txt"
cmp "$T/help.txt" "$T/noargs.txt"

# 4. Combined single-letter flags: -qf is quiet and force, -o takes the next
# argument or the rest of the word.
(cd "$T" && "$BIN" a src -o tree.cr -q)
[ -f "$T/tree.cr" ]
out=$(cd "$T" && "$BIN" a -qf src -o tree.cr)
[ -z "$out" ]
out=$(cd "$T" && "$BIN" a -qF src -o tree.cr 2>/dev/null || true)
[ -z "$out" ]
(cd "$T" && "$BIN" a src -otree2.cr -q)
cmp "$T/tree.cr" "$T/tree2.cr"

# 5. -i attached to its value still filters.
"$BIN" l -isrc/a.txt "$T/tree.cr" > "$T/l.txt"
grep -q '  src/a.txt$' "$T/l.txt"
[ "$(wc -l < "$T/l.txt")" -eq 1 ]

# 6. An unknown single-letter flag is refused.
if "$BIN" l -Z "$T/tree.cr" 2>/dev/null; then
  echo "an unknown flag was accepted" >&2
  exit 1
fi

# 7. -p writes a progress line to stderr, nothing on stdout beyond the
# summary, and the archive is the same with and without it.
"$BIN" a "$T/src" -o "$T/p.cr" -p -q 2> "$T/err.txt"
[ -s "$T/err.txt" ]
grep -q '%' "$T/err.txt"
grep -q 'MB/s' "$T/err.txt"
cmp "$T/tree.cr" "$T/p.cr"
"$BIN" a "$T/src" -o "$T/p2.cr" -qp
cmp "$T/tree.cr" "$T/p2.cr"
"$BIN" a "$T/src" -o "$T/p3.cr" --progress -q 2> "$T/err3.txt"
[ -s "$T/err3.txt" ]

echo "cli ok: $("$BIN" --version)"
