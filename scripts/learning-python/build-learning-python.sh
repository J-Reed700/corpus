#!/usr/bin/env bash
set -euo pipefail

# CPython's upstream WASI helper and WASI SDK 24 currently support this pinned
# release-build host. The resulting WASI Preview 1 module is host-independent.
if [[ "$(uname -s)" != "Darwin" || "$(uname -m)" != "arm64" ]]; then
  echo "Build this pinned CPython WASI bundle on macOS arm64 (the WASI module itself is portable)." >&2
  exit 2
fi

ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
RESOURCES="$ROOT/crates/sourcework-desktop/resources/learning-python"
BUILD="$(mktemp -d "$ROOT/.learning-python-build.XXXXXX")"
trap 'rm -rf "$BUILD"' EXIT

PYTHON="${PYTHON:-python3}"

"$PYTHON" -c 'import sys; raise SystemExit(0 if sys.version_info >= (3, 11) else "Python 3.11 or newer is required")'

read_lock() {
  "$PYTHON" -c '
import json, sys
data = json.load(open(sys.argv[1], encoding="utf-8"))
for key in sys.argv[2].split("."):
    data = data[key]
print(data)
' "$ROOT/scripts/learning-python/learning-python.lock.json" "$1"
}

CPYTHON_VERSION="$(read_lock python.version)"
CPYTHON_URL="$(read_lock python.source)"
CPYTHON_SHA256="$(read_lock python.sha256)"
SDK_VERSION="$(read_lock wasiSdk.version)"
SDK_URL="$(read_lock wasiSdk.source)"
SDK_SHA256="$(read_lock wasiSdk.sha256)"
WASMTIME_VERSION="$(read_lock wasmtimeBuildRunner.version)"
WASMTIME_URL="$(read_lock wasmtimeBuildRunner.source)"
WASMTIME_SHA256="$(read_lock wasmtimeBuildRunner.sha256)"

fetch_checked() {
  local url="$1" expected="$2" file="$3" actual
  curl --fail --location --silent --show-error "$url" --output "$file"
  actual="$(shasum -a 256 "$file" | awk '{print $1}')"
  if [[ "$actual" != "$expected" ]]; then
    echo "SHA-256 mismatch for $(basename "$file"): $actual" >&2
    exit 1
  fi
}

fetch_checked "$CPYTHON_URL" \
  "$CPYTHON_SHA256" "$BUILD/Python-$CPYTHON_VERSION.tgz"
fetch_checked "$SDK_URL" \
  "$SDK_SHA256" "$BUILD/wasi-sdk-$SDK_VERSION-arm64-macos.tar.gz"
fetch_checked "$WASMTIME_URL" \
  "$WASMTIME_SHA256" "$BUILD/wasmtime-v$WASMTIME_VERSION-aarch64-macos.tar.xz"

tar -xzf "$BUILD/Python-$CPYTHON_VERSION.tgz" -C "$BUILD"
tar -xzf "$BUILD/wasi-sdk-$SDK_VERSION-arm64-macos.tar.gz" -C "$BUILD"
tar -xJf "$BUILD/wasmtime-v$WASMTIME_VERSION-aarch64-macos.tar.xz" -C "$BUILD"
export WASI_SDK_PATH="$BUILD/wasi-sdk-$SDK_VERSION-arm64-macos"
export PATH="$BUILD/wasmtime-v$WASMTIME_VERSION-aarch64-macos:$PATH"

# Build in a child of the real checkout path: CPython's helper derives relative
# script paths from cwd, and /tmp aliases /private/tmp on macOS.
cd "$BUILD"
"$PYTHON" "$BUILD/Python-$CPYTHON_VERSION/Tools/wasm/wasi" build \
  --quiet --wasi-sdk "$WASI_SDK_PATH" --logdir "$BUILD/logs" -- --config-cache

install -d "$RESOURCES/lib"
install -m 0644 "$BUILD/Python-$CPYTHON_VERSION/cross-build/wasm32-wasip1/python.wasm" "$RESOURCES/python.wasm"
install -m 0644 "$BUILD/Python-$CPYTHON_VERSION/LICENSE" "$RESOURCES/LICENSE"
install -m 0644 "$ROOT/scripts/learning-python/learning-python.lock.json" "$RESOURCES/PROVENANCE.json"
install -m 0644 "$ROOT/scripts/learning-python/learning-python-third-party-notices.txt" "$RESOURCES/THIRD_PARTY_NOTICES.txt"
"$PYTHON" "$ROOT/scripts/learning-python/package-learning-python.py" \
  "$BUILD/Python-$CPYTHON_VERSION/Lib" "$RESOURCES"

echo "Packaged CPython $CPYTHON_VERSION WASI runtime at $RESOURCES"
shasum -a 256 "$RESOURCES/python.wasm" "$RESOURCES/lib/python314.zip"
