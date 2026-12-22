#!/usr/bin/env bash
# Packages the release zip (run scripts/build.sh first).
# Output: dist/ZombieAnyMap-v<version>-windows.zip
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | cut -d'"' -f2)"
NAME="ZombieAnyMap-v${VERSION}-windows"
STAGE="$ROOT/dist/$NAME"
BIN="$ROOT/dist/bin"

for f in xinput1_3.dll brickworks.dll zombie_anymap.dll; do
  [ -f "$BIN/$f" ] || { echo "missing $BIN/$f - run scripts/build.sh first" >&2; exit 1; }
done

# MinGW runtime DLLs required by the loader (prefer the posix-threads variant)
find_dll() { find /usr -name "$1" 2>/dev/null | sort | grep -m1 posix || find /usr -name "$1" 2>/dev/null | head -1; }
GCC_DLL="$(find_dll libgcc_s_seh-1.dll)"
PTH_DLL="$(find_dll libwinpthread-1.dll)"
[ -n "$GCC_DLL" ] && [ -n "$PTH_DLL" ] || { echo "MinGW runtime DLLs not found" >&2; exit 1; }

rm -rf "$STAGE"
mkdir -p "$STAGE/game/brickworks" "$STAGE/game/BrickRigs/Binaries/Win64" "$STAGE/licenses"
cp "$BIN/zombie_anymap.dll"                 "$STAGE/game/brickworks/"
cp "$BIN/xinput1_3.dll" "$BIN/brickworks.dll" "$STAGE/game/BrickRigs/Binaries/Win64/"
cp "$GCC_DLL" "$PTH_DLL"                    "$STAGE/game/"
cp "$ROOT/installer/install.bat" "$ROOT/installer/uninstall.bat" "$STAGE/"
cp "$ROOT/config/zombie_anymap.ini"         "$STAGE/zombie_anymap.example.ini"
cp "$ROOT/README.md" "$ROOT/LICENSE" "$ROOT/THIRD_PARTY_NOTICES.md" "$ROOT/CHANGELOG.md" "$STAGE/"
cp "$ROOT/licenses/"* "$STAGE/licenses/"

( cd "$ROOT/dist" && rm -f "$NAME.zip" && if command -v zip >/dev/null; then zip -qr "$NAME.zip" "$NAME"; \
  else python3 - "$NAME" <<'PY'
import os, sys, zipfile
name = sys.argv[1]
with zipfile.ZipFile(name + ".zip", "w", zipfile.ZIP_DEFLATED) as z:
    for root, _, files in os.walk(name):
        for f in files:
            p = os.path.join(root, f)
            z.write(p, p)
PY
  fi )
echo "==> $ROOT/dist/$NAME.zip"
ls -la "$ROOT/dist/$NAME.zip"
