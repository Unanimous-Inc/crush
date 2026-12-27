#!/bin/sh
# The deflate engine's test: inflate/deflate round trips, gzip and zip
# recompression, and the CLI's z command checked with Python's gzip and zipfile.
set -eu
TANDEM=${TANDEM:-tandem}
BIN=${1:-bin/crush}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
"$TANDEM" build tests/deflate.tdm -o "$T/deflate-test"
"$T/deflate-test"
if [ ! -x "$BIN" ]; then
  "$TANDEM" build src/main.tdm -o "$BIN"
fi
python3 - "$T" <<'PY'
import sys, gzip, zipfile, io, os
t = sys.argv[1]
text = (b"the quick brown fox jumps over the lazy dog, again and again. " * 40) + open('src/crush.tdm','rb').read()
open(os.path.join(t, 'plain.bin'), 'wb').write(text)
open(os.path.join(t, 'in.gz'), 'wb').write(gzip.compress(text, compresslevel=1, mtime=0))
buf = io.BytesIO()
with zipfile.ZipFile(buf, 'w') as z:
    z.writestr(zipfile.ZipInfo('a.txt'), text, compress_type=zipfile.ZIP_DEFLATED, compresslevel=1)
    z.writestr(zipfile.ZipInfo('b.bin'), b'stored bytes here', compress_type=zipfile.ZIP_STORED)
open(os.path.join(t, 'in.zip'), 'wb').write(buf.getvalue())
# two gzip members concatenated
open(os.path.join(t, 'mm.gz'), 'wb').write(
    gzip.compress(text[:4000], compresslevel=1, mtime=0) +
    gzip.compress(text[4000:], compresslevel=1, mtime=0))
# a zip64 archive: a deflated entry written with force_zip64 (zip64 extra
# field in the local header) and a stored entry
buf = io.BytesIO()
with zipfile.ZipFile(buf, 'w', compression=zipfile.ZIP_DEFLATED) as z:
    with z.open('a.txt', 'w', force_zip64=True) as f:
        f.write(text)
    z.writestr('b.bin', b'stored bytes here', compress_type=zipfile.ZIP_STORED)
open(os.path.join(t, 'z64.zip'), 'wb').write(buf.getvalue())
# 65536 stored entries: the end record needs the zip64 form
buf = io.BytesIO()
with zipfile.ZipFile(buf, 'w', compression=zipfile.ZIP_STORED) as z:
    for i in range(65536):
        z.writestr('f%d' % i, b'')
open(os.path.join(t, 'many.zip'), 'wb').write(buf.getvalue())
PY
"$BIN" z "$T/in.gz" -o "$T/out.gz"
"$BIN" z "$T/in.zip" -o "$T/out.zip"
"$BIN" z "$T/mm.gz" -o "$T/mm.out.gz"
"$BIN" z "$T/z64.zip" -o "$T/z64.out.zip"
"$BIN" z "$T/many.zip" -o "$T/many.out.zip"
python3 - "$T" <<'PY'
import sys, gzip, zipfile, os
t = sys.argv[1]
plain = open(os.path.join(t, 'plain.bin'), 'rb').read()
gz_in = os.path.getsize(os.path.join(t, 'in.gz'))
gz_out = os.path.getsize(os.path.join(t, 'out.gz'))
assert gz_out < gz_in, (gz_in, gz_out)
assert gzip.decompress(open(os.path.join(t, 'out.gz'), 'rb').read()) == plain
z_in = os.path.getsize(os.path.join(t, 'in.zip'))
z_out = os.path.getsize(os.path.join(t, 'out.zip'))
assert z_out < z_in, (z_in, z_out)
with zipfile.ZipFile(os.path.join(t, 'out.zip')) as z:
    assert z.testzip() is None
    assert z.read('a.txt') == plain
    assert z.read('b.bin') == b'stored bytes here'
# multi-member gzip: smaller, and still decompresses to the same bytes
mm_in = os.path.getsize(os.path.join(t, 'mm.gz'))
mm_out = os.path.getsize(os.path.join(t, 'mm.out.gz'))
assert mm_out < mm_in, (mm_in, mm_out)
assert gzip.decompress(open(os.path.join(t, 'mm.out.gz'), 'rb').read()) == \
       gzip.decompress(open(os.path.join(t, 'mm.gz'), 'rb').read())
# zip64: smaller, still unpacks to the same files
z64_in = os.path.getsize(os.path.join(t, 'z64.zip'))
z64_out = os.path.getsize(os.path.join(t, 'z64.out.zip'))
assert z64_out < z64_in, (z64_in, z64_out)
with zipfile.ZipFile(os.path.join(t, 'z64.out.zip')) as z:
    assert z.testzip() is None
    assert z.read('a.txt') == plain
    assert z.read('b.bin') == b'stored bytes here'
# 65536 entries: the rewritten archive is zip64 and still lists every entry
with zipfile.ZipFile(os.path.join(t, 'many.out.zip')) as z:
    names = z.namelist()
    assert len(names) == 65536, len(names)
    assert names[0] == 'f0' and names[-1] == 'f65535'
    assert z.testzip() is None
print('deflate cli ok: gzip', gz_in, '->', gz_out, 'zip', z_in, '->', z_out,
      'members', mm_in, '->', mm_out, 'zip64', z64_in, '->', z64_out)
PY
printf 'plain text, not an archive\n' > "$T/plain.txt"
if "$BIN" z "$T/plain.txt" -o "$T/out.bad" 2>/dev/null; then
  echo "crush z accepted a non-archive" >&2
  exit 1
fi
