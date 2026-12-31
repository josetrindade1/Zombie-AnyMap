#!/usr/bin/env bash
# Builds everything needed to run the mod on Windows, from Linux / WSL / CI:
#   1. the BrickWorks loader (brickworks.dll) and its xinput1_3.dll proxy (from the pinned BrickRust commit)
#   2. zombie_anymap.dll (this project)
# Output: dist/bin/{xinput1_3.dll, brickworks.dll, zombie_anymap.dll}
#
# Requirements: git, a Rust toolchain (rustup recommended) and MinGW-w64 (x86_64-w64-mingw32-gcc).
#   Debian/Ubuntu:  sudo apt-get install gcc-mingw-w64-x86-64 git
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET="x86_64-pc-windows-gnu"
WORK="$ROOT/build"
OUT="$ROOT/dist/bin"

BR_REV="$(grep -m1 -oE 'rev = "[0-9a-f]{40}"' "$ROOT/Cargo.toml" | grep -oE '[0-9a-f]{40}')"
[ -n "$BR_REV" ] || { echo "could not read the BrickRust commit from Cargo.toml" >&2; exit 1; }

command -v x86_64-w64-mingw32-gcc >/dev/null || { echo "MinGW-w64 not found (install gcc-mingw-w64-x86-64)" >&2; exit 1; }
if command -v rustup >/dev/null; then rustup target add "$TARGET" >/dev/null; fi

echo "==> BrickRust @ ${BR_REV:0:10}"
mkdir -p "$WORK"
if [ ! -d "$WORK/brickrust/.git" ]; then
  git clone --quiet https://github.com/KoT3isGood/brickrust "$WORK/brickrust"
fi
git -C "$WORK/brickrust" fetch --quiet origin "$BR_REV" 2>/dev/null || git -C "$WORK/brickrust" fetch --quiet origin
git -C "$WORK/brickrust" checkout --quiet "$BR_REV"

BR="$WORK/brickrust"
REL="$BR/target/$TARGET/release"

echo "==> loader (brickworks.dll)"
# The loader links against its own import library. Recent Cargo versions place build-script search paths
# in release/build/deps, older ones in release/deps: create a stub in both so the first link succeeds.
mkdir -p "$REL/deps" "$REL/build/deps"
x86_64-w64-mingw32-ar rcs "$REL/deps/libbrickworks.a"
cp "$REL/deps/libbrickworks.a" "$REL/build/deps/libbrickworks.a"
( cd "$BR" && cargo build --target "$TARGET" --release -p brickworks_impl --features=brickworks_impl/impl )
[ "$REL/libbrickworks.dll.a" -ef "$REL/deps/libbrickworks.dll.a" ] || cp "$REL/libbrickworks.dll.a" "$REL/deps/libbrickworks.dll.a"
[ "$REL/libbrickworks.dll.a" -ef "$REL/build/deps/libbrickworks.dll.a" ] || cp "$REL/libbrickworks.dll.a" "$REL/build/deps/libbrickworks.dll.a"
rm -f "$REL/deps/libbrickworks.a" "$REL/build/deps/libbrickworks.a"

echo "==> proxy (xinput1_3.dll)"
( cd "$BR" && cargo build --target "$TARGET" --release --package xinput1_3 )

echo "==> mod (zombie_anymap.dll)"
MREL="$ROOT/target/$TARGET/release"
mkdir -p "$MREL/deps" "$MREL/build/deps"
cp "$REL/libbrickworks.dll.a" "$MREL/deps/"
cp "$REL/libbrickworks.dll.a" "$MREL/build/deps/"
( cd "$ROOT" && cargo build --release --target "$TARGET" )

mkdir -p "$OUT"
cp "$REL/xinput1_3.dll" "$REL/brickworks.dll" "$MREL/zombie_anymap.dll" "$OUT/"
echo "==> done:"
ls -la "$OUT"
