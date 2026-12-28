#!/bin/sh
# Package a crush binary as a release tarball: crush-<version>-<os>-<arch>.tar.gz,
# holding one file named crush at the top level. The version is VERSION.
# usage: packaging/package.sh <binary> [outdir]
# CRUSH_OS (linux|macos) and CRUSH_ARCH (x86_64|arm64) override the machine's own.
set -eu
BIN=${1:?usage: packaging/package.sh <binary> [outdir]}
OUT=${2:-dist}
[ -x "$BIN" ] || { echo "package: $BIN is not an executable" >&2; exit 1; }
VERSION=$(tr -d '[:space:]' < VERSION)
if [ -n "${CRUSH_OS:-}" ]; then os=$CRUSH_OS; else
  case "$(uname -s)" in
    Linux) os=linux ;;
    Darwin) os=macos ;;
    *) echo "package: unsupported system $(uname -s) (Linux and macOS only)" >&2; exit 1 ;;
  esac
fi
if [ -n "${CRUSH_ARCH:-}" ]; then arch=$CRUSH_ARCH; else
  case "$(uname -m)" in
    x86_64|amd64) arch=x86_64 ;;
    arm64|aarch64) arch=arm64 ;;
    *) echo "package: unsupported machine $(uname -m)" >&2; exit 1 ;;
  esac
fi
case "$os" in linux|macos) ;; *) echo "package: unknown os $os" >&2; exit 1 ;; esac
case "$arch" in x86_64|arm64) ;; *) echo "package: unknown arch $arch" >&2; exit 1 ;; esac
name="crush-${VERSION}-${os}-${arch}.tar.gz"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
install -m 755 "$BIN" "$stage/crush"
mkdir -p "$OUT"
tar -czf "$OUT/$name" -C "$stage" crush
( cd "$OUT" && if command -v sha256sum >/dev/null 2>&1; then sha256sum "$name"; else shasum -a 256 "$name"; fi )
