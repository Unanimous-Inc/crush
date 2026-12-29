#!/bin/sh
# The release workflow says what the release is: three platforms (Linux x86-64 and
# both macOS architectures, never Windows), the tandem version package.tdm names,
# the checksum file, the installer, and the version in VERSION at the tag.
set -eu
W=.github/workflows/release.yml
[ -f "$W" ]
grep -q 'TANDEM_VERSION: 4.13.0' "$W"
# the compiler the manifest declares is the compiler the workflow installs
declared=$(sed -n 's/^compiler *= *"\([^"]*\)".*/\1/p' package.tdm | head -1)
[ "$declared" = "4.13.0" ] || { echo "package.tdm compiler is $declared, not the 4.13.0 the workflow installs" >&2; exit 1; }
# the tandem release tarball is checked against its SHA256SUMS before use
grep -q 'SHA256SUMS' "$W"
grep -q 'tandem-\${TANDEM_VERSION}-linux-x86_64.tar.gz' "$W"
grep -q 'tandem-\${TANDEM_VERSION}-macos-\${CRUSH_ARCH}.tar.gz' "$W"
# both layouts the tandem tarballs use: bin/tandem on Linux, tandem on macOS
grep -q 'tandem/bin/tandem' "$W"
grep -q 'tandem/tandem' "$W"
# three runners, three platforms, no Windows anywhere
grep -q 'runs-on: ubuntu-latest' "$W"
grep -q 'runner: macos-15$' "$W"
grep -q 'runner: macos-15-intel' "$W"
if grep -qi 'windows' "$W"; then echo "release.yml mentions windows" >&2; exit 1; fi
grep -q 'arch: x86_64' "$W"
grep -q 'arch: arm64' "$W"
# the preflight reads VERSION at the tag, the publish writes sums and attaches install.sh
grep -q 'refs/tags/${TAG}:VERSION' "$W"
grep -q 'sha256sum ./\*.tar.gz > SHA256SUMS' "$W"
grep -q 'install -m 755 install.sh dist/install.sh' "$W"
grep -q 'gh release create' "$W"
# the installer the release attaches is the one the repo tests
[ -x install.sh ] || [ -f install.sh ]
grep -q 'packaging/loki-package.sh' "$W"
grep -q 'packaging/package.sh' "$W"
# the version the tag releases is the version in VERSION
V=$(tr -d '[:space:]' < VERSION)
grep -q "version$" package.tdm || true
grep -q "version  = \"$V\"" package.tdm
echo "release workflow ok: tandem 4.13.0, linux x86_64, macos arm64 and x86_64, no windows, release $V"
