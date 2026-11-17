#!/usr/bin/env bash
# Build the native release package for the current OS and CPU: a self-contained folder the user
# extracts anywhere and runs with ./vela.sh (scripts/release/vela.sh).
# Output: vela-<version>-<macos|linux>-<arch>.tar.gz (+ .sha256). Guide: docs/native-install.md
set -euo pipefail
cd "$(dirname "$0")/.."

ORT_VERSION=1.23.2
version="" out=dist
while (( $# )); do
  case $1 in
    --version) version=${2:?}; shift 2 ;;
    --out) out=${2:?}; shift 2 ;;
    -h|--help) echo "Usage: scripts/package-release.sh [--version V] [--out DIR]"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
[[ -n $version ]] || version=$(git describe --tags --always --dirty)

cpu=$(uname -m)
case "$(uname -s)-$cpu" in
  Darwin-arm64) os=macos; arch=arm64; ort=osx-arm64 ;;
  Darwin-x86_64) os=macos; arch=x86_64; ort=osx-x86_64 ;;
  Linux-x86_64) os=linux; arch=x86_64; ort=linux-x64 ;;
  Linux-aarch64 | Linux-arm64) os=linux; arch=aarch64; ort=linux-aarch64 ;;
  *) echo "unsupported platform $(uname -s)-$cpu" >&2; exit 1 ;;
esac
name="vela-$version-$os-$arch"
mkdir -p "$out"
out=$(cd "$out" && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

echo "building server ($name)"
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
cp docker/config.prod.example.toml docker/secrets.env.example scripts/release/nginx.conf.template scripts/release/web-proxy.py "$root/share/"
cp scripts/release/vela.sh "$root/vela.sh"
chmod 755 "$root/vela.sh"
printf '%s\n' "$version" > "$root/VERSION"

echo "fetching ONNX Runtime $ORT_VERSION ($ort)"
curl --fail --location --retry 3 --silent --show-error --output "$stage/ort.tgz" \
  "https://github.com/microsoft/onnxruntime/releases/download/v$ORT_VERSION/onnxruntime-$ort-$ORT_VERSION.tgz"
tar -xzf "$stage/ort.tgz" -C "$stage"
ort_lib="$stage/onnxruntime-$ort-$ORT_VERSION/lib"
if [[ $os == macos ]]; then
  cp -L "$ort_lib/libonnxruntime.dylib" "$root/runtime/onnxruntime/"
else
  # Same as the Docker image: the whole lib directory, symlinks resolved.
  cp -RL "$ort_lib/." "$root/runtime/onnxruntime/"
fi

tar -czf "$out/$name.tar.gz" -C "$stage" "$name"
if command -v shasum >/dev/null; then sum=(shasum -a 256); else sum=(sha256sum); fi
(cd "$out" && "${sum[@]}" "$name.tar.gz" > "$name.tar.gz.sha256")
echo "wrote $out/$name.tar.gz"
