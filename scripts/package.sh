#!/bin/sh
# Builds the handheld package dist/<id>-<version>-aarch64-unknown-linux-gnu-lite.gzl.
# Needs zig, Rust target aarch64-unknown-linux-gnu, Python 3.11+ (PYTHON), and
# Gizlet runtime 1's libraylib.so in GIZLET_RAYLIB_LIB.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
: "${GIZLET_RAYLIB_LIB:?set GIZLET_RAYLIB_LIB to the folder holding runtime 1 libraylib.so}"
[ -f "$GIZLET_RAYLIB_LIB/libraylib.so" ] || { echo "no libraylib.so in $GIZLET_RAYLIB_LIB" >&2; exit 1; }
python=${PYTHON:-python3}
target=aarch64-unknown-linux-gnu

# Read the version CI (or the developer) wrote into gizlet.toml so the binary's
# in-app version tag matches both dev (`0.1.1-dev.N`) and stable (`0.1.1`) packages.
version=$("$python" -c 'import tomllib; print(tomllib.load(open("gizlet.toml", "rb"))["version"])')
export GIZLET_APP_VERSION="$version"

zig_lib=$(zig env | sed -n -e 's/.*\.lib_dir = "\(.*\)".*/\1/p' -e 's/.*"lib_dir": *"\([^"]*\)".*/\1/p')
inc=$zig_lib/libc/include
[ -d "$inc/generic-glibc" ] || { echo "zig's glibc headers are missing under $inc" >&2; exit 1; }
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$root/scripts/zig-cc"
export CC_aarch64_unknown_linux_gnu="$root/scripts/zig-cc"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_unknown_linux_gnu="-isystem $inc/aarch64-linux-gnu -isystem $inc/generic-glibc -isystem $inc/any-linux-any"

cargo build --release --locked --target "$target" --features gizlet-os

stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/bin" "$stage/licenses"
cp "${CARGO_TARGET_DIR:-target}/$target/release/banana-style-launcher" "$stage/bin/"
cp -R assets "$stage/assets"
cp LICENSE "$stage/licenses/banana-style-launcher-MIT.txt"
cp THIRD_PARTY.md "$stage/licenses/THIRD_PARTY.md"
cp -R licenses/* "$stage/licenses/"

"$python" scripts/pack.py "$root" "$stage" "$root/dist"
