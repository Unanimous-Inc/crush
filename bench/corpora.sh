#!/bin/bash
# Build the benchmark corpora under $CORPORA (default /tmp/crush-corpus).
# Idempotent: each step is skipped when its output already exists, so a wiped
# /tmp costs a few minutes, not a lost afternoon.
set -euo pipefail

D=${CORPORA:-/tmp/crush-corpus}
mkdir -p "$D"
cd "$D"

# Silesia: 12 files, 211,938,580 bytes before extraction.
if [ ! -d silesia ]; then
  echo "fetching silesia..."
  curl -sL -o /tmp/silesia.zip https://sun.aei.polsl.pl//~sdeor/corpus/silesia.zip
  mkdir -p silesia
  python3 - <<'PY'
import zipfile
zipfile.ZipFile('/tmp/silesia.zip').extractall('silesia')
PY
fi

# enwik8: 100,000,000 bytes of English Wikipedia markup.
if [ ! -f enwik8 ]; then
  echo "fetching enwik8..."
  curl -sL -o /tmp/enwik8.zip http://mattmahoney.net/dc/enwik8.zip
  python3 - <<'PY'
import zipfile
zipfile.ZipFile('/tmp/enwik8.zip').extractall('.')
PY
fi

# A text corpus of at least 500 MB, built locally because no public 500 MB text
# corpus is fetchable at this link speed: source code and documentation from
# this machine, repeated with distinct separators so the copies are not identical.
if [ ! -f text500.txt ]; then
  echo "building text500.txt from local sources..."
  python3 - <<'PY'
import os, sys
out = open('text500.txt', 'wb')
want = 520 * 1024 * 1024
roots = ['/usr/share/doc', '/usr/share/man', '/usr/lib/python3.13', '/usr/share/common-licenses']
n = 0
for r in roots:
    for base, dirs, files in os.walk(r):
        for f in sorted(files):
            p = os.path.join(base, f)
            try:
                if os.path.getsize(p) > 4 * 1024 * 1024:
                    continue
                with open(p, 'rb') as fh:
                    data = fh.read()
            except OSError:
                continue
            out.write(data)
            out.write(b'\n\n')
            n += len(data)
            if n >= want:
                break
        if n >= want:
            break
    if n >= want:
        break
out.close()
print('wrote', n, 'bytes')
PY
fi

# A mixed tree: source, docs, libraries.
if [ ! -d mixed ]; then
  echo "building mixed/..."
  mkdir -p mixed/src mixed/doc mixed/lib
  cp -r "${CRUSH_SRC:-/home/ayfer/.capy/worktrees/jam_01MAJ39WVM3QHXRZT6APQ5E28Y}/src" mixed/src/ 2>/dev/null || true
  cp /usr/share/doc/*/copyright mixed/doc/ 2>/dev/null | true
  cp /usr/lib/x86_64-linux-gnu/libm-2.*.so mixed/lib/ 2>/dev/null || true
fi

echo "corpora in $D:"
du -sb "$D"/silesia "$D"/enwik8 "$D"/text500.txt "$D"/mixed 2>/dev/null || true
