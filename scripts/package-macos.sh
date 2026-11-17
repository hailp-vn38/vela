#!/usr/bin/env bash
# Build the macOS release package: a self-contained folder the user extracts anywhere and runs
# with ./vela.sh (scripts/macos/vela.sh). Guide: docs/macos-native.md
set -euo pipefail
cd "$(dirname "$0")/.."

ORT_VERSION=1.23.2
version="" out=dist
while (( $# )); do
  case $1 in
    --version) version=${2:?}; shift 2 ;;
    --out) out=${2:?}; shift 2 ;;
    -h|--help) echo "Usage: scripts/package-macos.sh [--version V] [--out DIR]"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
[[ $(uname -s) == Darwin ]] || { echo "build on macOS" >&2; exit 1; }
[[ -n $version ]] || version=$(git describe --tags --always --dirty)
case $(uname -m) in
  arm64) arch=arm64 ;;
  x86_64) arch=x86_64 ;;
  *) echo "unsupported arch" >&2; exit 1 ;;
esac
name="vela-$version-macos-$arch"
mkdir -p "$out"
out=$(cd "$out" && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

echo "building server ($version)"
cargo build --locked --release -p vela-server --bin vela-server
target_dir=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')

echo "building web"
npm ci --no-audit --no-fund --progress=false >/dev/null
(cd apps/admin-web && VITE_API_BASE_URL="" npm run build >/dev/null)

root="$stage/$name"
mkdir -p "$root/bin" "$root/runtime/onnxruntime" "$root/share" "$root/assets"
cp "$target_dir/release/vela-server" "$root/bin/"
cp -R apps/admin-web/dist "$root/web"
cp -R assets/enrollment "$root/assets/"
cp docker/config.prod.example.toml docker/secrets.env.example scripts/macos/nginx.conf.template "$root/share/"
cp scripts/macos/vela.sh "$root/vela.sh"
chmod 755 "$root/vela.sh"
printf '%s\n' "$version" > "$root/VERSION"

echo "fetching ONNX Runtime $ORT_VERSION"
curl --fail --location --retry 3 --silent --show-error --output "$stage/ort.tgz" \
  "https://github.com/microsoft/onnxruntime/releases/download/v$ORT_VERSION/onnxruntime-osx-$arch-$ORT_VERSION.tgz"
tar -xzf "$stage/ort.tgz" -C "$stage"
cp -L "$stage/onnxruntime-osx-$arch-$ORT_VERSION/lib/libonnxruntime.dylib" "$root/runtime/onnxruntime/"

tar -czf "$out/$name.tar.gz" -C "$stage" "$name"
(cd "$out" && shasum -a 256 "$name.tar.gz" > "$name.tar.gz.sha256")
echo "wrote $out/$name.tar.gz"
