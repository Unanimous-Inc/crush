#!/bin/sh
# The release workflow says what the release is: one loki package cut from the
# tag, built with the tandem version package.tdm names, with no platform
# binaries and no installer script.
set -eu
W=.github/workflows/release.yml
[ -f "$W" ]
grep -q 'TANDEM_VERSION: 4.13.0' "$W"
declared=$(sed -n 's/^compiler *= *"\([^"]*\)".*/\1/p' package.tdm | head -1)
[ "$declared" = "4.13.0" ] || { echo "package.tdm compiler is $declared, not the 4.13.0 the workflow installs" >&2; exit 1; }
grep -q 'SHA256SUMS' "$W"
grep -q 'tandem-\${TANDEM_VERSION}-linux-x86_64.tar.gz' "$W"
# the loki package is the one asset, cut by packaging/loki-package.sh
grep -q 'packaging/loki-package.sh' "$W"
grep -q 'loki install crush' "$W"
if grep -q 'crush-\*-linux-x86_64\|crush-\*-macos\|crush-<VERSION>-<os>' "$W"; then
  echo "release.yml still names platform binary tarballs" >&2
  exit 1
fi
if grep -qi 'windows' "$W"; then echo "release.yml mentions windows" >&2; exit 1; fi
# no installer script and no curl install anywhere: crush installs with loki
if grep -q 'install\.sh' "$W" README.md; then
  echo "a curl installer is still mentioned" >&2
  exit 1
fi
if grep -qi 'curl -fsSL.*crush' "$W" README.md; then
  echo "README or the workflow still shows a curl install of crush" >&2
  exit 1
fi
[ ! -e install.sh ] && [ ! -e packaging/package.sh ] && [ ! -e tests/install.sh ]
# the preflight reads VERSION at the tag, the publish creates the release
grep -q 'refs/tags/${TAG}:VERSION' "$W"
grep -q 'gh release create' "$W"
# the package manifest names the binary the install links
grep -q 'bin\[' loki.toon
grep -q 'version  = "' package.tdm
V=$(tr -d '[:space:]' < VERSION)
grep -q "version  = \"$V\"" package.tdm
echo "release workflow ok: loki package only, tandem 4.13.0, no platform binaries, no installer, release $V"
