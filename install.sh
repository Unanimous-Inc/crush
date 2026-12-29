#!/bin/sh
# Install crush: put the release binary for this machine on the PATH.
#
#   curl -fsSL https://raw.githubusercontent.com/Unanimous-Inc/crush/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/Unanimous-Inc/crush/main/install.sh | CRUSH_VERSION=0.3.1 sh
#
# The install line reads this script from the repository and runs it; it
# downloads the release tarball for the machine (Linux x86_64, macOS arm64,
# macOS x86_64), checks it against the release's SHA256SUMS and installs the
# binary into $CRUSH_PREFIX/bin (default ~/.local/bin).
#
# Environment:
#   CRUSH_VERSION  a release number (default: the latest release)
#   CRUSH_PREFIX   where to install; the binary lands in $CRUSH_PREFIX/bin
#                  (default: ~/.local)
#   CRUSH_TARBALL  install from a local tarball instead of downloading
#   CRUSH_SUMS     with CRUSH_TARBALL: a SHA256SUMS file to check it against
set -eu

repo=${CRUSH_REPO:-Unanimous-Inc/crush}
want=${CRUSH_VERSION:-latest}
prefix=${CRUSH_PREFIX:-$HOME/.local}

case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  *) echo "crush: only Linux and macOS are supported, not $(uname -s)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64|amd64) arch=x86_64 ;;
  arm64|aarch64) arch=arm64 ;;
  *) echo "crush: unsupported machine $(uname -m)" >&2; exit 1 ;;
esac

digest() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

# check <tarball> <sums file> <file name in the sums file>
check() {
  line=$(grep -E "[[:space:]]\*?(\./)?${3}\$" "$2" | head -1 || true)
  if [ -z "$line" ]; then
    echo "crush: $2 has no line for $3" >&2
    exit 1
  fi
  want_sum=$(printf '%s' "$line" | cut -d' ' -f1)
  got_sum=$(digest "$1")
  if [ "$want_sum" != "$got_sum" ]; then
    echo "crush: $3 does not match its checksum" >&2
    echo "crush:   expected $want_sum" >&2
    echo "crush:   got      $got_sum" >&2
    exit 1
  fi
  echo "crush: $3 checksum ok ($got_sum)"
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

if [ -n "${CRUSH_TARBALL:-}" ]; then
  tgz=$CRUSH_TARBALL
  [ -f "$tgz" ] || { echo "crush: no tarball at $tgz" >&2; exit 1; }
  if [ -n "${CRUSH_SUMS:-}" ]; then
    check "$tgz" "$CRUSH_SUMS" "$(basename "$tgz")"
  else
    echo "crush: installing the local tarball $tgz without a checksum"
  fi
else
  if [ "$want" = latest ]; then
    tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest" |
      sed -n 's#.*/tag/##p')
    [ -n "$tag" ] || { echo "crush: cannot find the latest release of $repo" >&2; exit 1; }
  else
    tag="v${want#v}"
  fi
  version=${tag#v}
  name="crush-${version}-${os}-${arch}.tar.gz"
  base="https://github.com/$repo/releases/download/${tag}"
  echo "crush: downloading $name from $tag"
  curl -fsSL -o "$tmp/$name" "$base/$name"
  curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"
  check "$tmp/$name" "$tmp/SHA256SUMS" "$name"
  tgz="$tmp/$name"
fi

mkdir "$tmp/unpack"
tar -xzf "$tgz" -C "$tmp/unpack"
[ -f "$tmp/unpack/crush" ] || { echo "crush: the tarball does not hold a crush binary" >&2; exit 1; }
mkdir -p "$prefix/bin"
install -m 755 "$tmp/unpack/crush" "$prefix/bin/crush"
echo "crush: installed $prefix/bin/crush"
"$prefix/bin/crush" --version

case ":${PATH:-}:" in
  *":$prefix/bin:"*) ;;
  *)
    echo "crush: $prefix/bin is not on your PATH; add it with:"
    echo "  export PATH=\"$prefix/bin:\$PATH\""
    ;;
esac
