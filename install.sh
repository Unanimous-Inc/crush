#!/bin/sh
# Install crush: put the release binary for this machine on the PATH.
#
#   curl -fsSL https://github.com/Unanimous-Inc/crush/releases/latest/download/install.sh | sh
#   curl -fsSL https://github.com/Unanimous-Inc/crush/releases/latest/download/install.sh | CRUSH_VERSION=0.2.0 sh
#
# Environment:
#   CRUSH_VERSION  a release number (default: the latest release)
#   CRUSH_PREFIX   where to install; the binary lands in $CRUSH_PREFIX/bin
#                  (default: ~/.local)
#   CRUSH_TARBALL  install from a local tarball instead of downloading
#   GITHUB_TOKEN   for a private repository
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

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

if [ -n "${CRUSH_TARBALL:-}" ]; then
  tgz=$CRUSH_TARBALL
  [ -f "$tgz" ] || { echo "crush: no tarball at $tgz" >&2; exit 1; }
else
  if [ "$want" = latest ]; then
    if [ -n "${GITHUB_TOKEN:-}" ]; then
      tag=$(curl -fsSL -H "Authorization: Bearer $GITHUB_TOKEN" \
        "https://api.github.com/repos/$repo/releases/latest" |
        sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)
    else
      tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest" |
        sed -n 's#.*/tag/##p')
    fi
    [ -n "$tag" ] || { echo "crush: cannot find the latest release of $repo" >&2; exit 1; }
  else
    tag="v${want#v}"
  fi
  version=${tag#v}
  name="crush-${version}-${os}-${arch}.tar.gz"
  url="https://github.com/$repo/releases/download/${tag}/${name}"
  echo "crush: downloading $name"
  if [ -n "${GITHUB_TOKEN:-}" ]; then
    curl -fsSL -H "Authorization: Bearer $GITHUB_TOKEN" -o "$tmp/$name" "$url"
  else
    curl -fsSL -o "$tmp/$name" "$url"
  fi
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
    echo "crush: add $prefix/bin to your PATH, for example:"
    echo "  export PATH=\"$prefix/bin:\$PATH\""
    ;;
esac
