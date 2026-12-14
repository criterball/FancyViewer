#!/bin/bash
# Builds FancyViewer.app for macOS: universal (Apple Silicon + Intel), ad-hoc signed, ExifTool inside.
# Usage: scripts/make_mac_app.sh [OUT_DIR]   (default: dist/ in the repository; it is git-ignored)
# Needs Rust with the aarch64-apple-darwin and x86_64-apple-darwin targets, the Xcode command line tools,
# and ExifTool in ../tools/exiftool (scripts/fetch_exiftool.sh).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/dist}"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}/mac-dist"
APP="$OUT/FancyViewer.app"
EXIFTOOL="${EXIFTOOL_DIR:-$ROOT/../tools/exiftool}"
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | tr -d '\r' | cut -d'"' -f2)"
[ -x "$EXIFTOOL/exiftool" ] || { echo "ERROR: ExifTool not found in $EXIFTOOL (run scripts/fetch_exiftool.sh)" >&2; exit 1; }

# No home-folder or build paths inside the published binary.
export RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$ROOT=/src"
for t in aarch64-apple-darwin x86_64-apple-darwin; do
    (cd "$ROOT" && CARGO_TARGET_DIR="$TARGET_DIR" cargo build --release -p fancyviewer --target "$t")
done

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create "$TARGET_DIR/aarch64-apple-darwin/release/FancyViewer" "$TARGET_DIR/x86_64-apple-darwin/release/FancyViewer" \
    -output "$APP/Contents/MacOS/FancyViewer"
cp -R "$EXIFTOOL" "$APP/Contents/Resources/exiftool"

ICONSET="$(mktemp -d)/AppIcon.iconset"
mkdir -p "$ICONSET"
SRC="$ROOT/apps/fancyviewer/assets/icon_1024.png"
for s in 16 32 128 256 512; do
    sips -z $s $s "$SRC" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
    d=$((s * 2)); sips -z $d $d "$SRC" --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$(dirname "$ICONSET")"

USE="FancyViewer shows the pictures in this folder. Nothing is changed unless you ask."
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>FancyViewer</string>
  <key>CFBundleDisplayName</key><string>FancyViewer</string>
  <key>CFBundleIdentifier</key><string>io.github.criterball.fancyviewer</string>
  <key>CFBundleExecutable</key><string>FancyViewer</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.photography</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSDesktopFolderUsageDescription</key><string>$USE</string>
  <key>NSDocumentsFolderUsageDescription</key><string>$USE</string>
  <key>NSDownloadsFolderUsageDescription</key><string>$USE</string>
  <key>NSRemovableVolumesUsageDescription</key><string>$USE</string>
  <key>NSNetworkVolumesUsageDescription</key><string>$USE</string>
  <key>NSAppleEventsUsageDescription</key><string>FancyViewer asks Finder to move files to the Trash, so “Put Back” works.</string>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

codesign --force --deep -s - "$APP"
codesign -v --deep "$APP"
if strings -a "$APP/Contents/MacOS/FancyViewer" | grep -q "/Users/"; then
    echo "ERROR: a /Users/ path is still inside the binary" >&2
    exit 1
fi
lipo -info "$APP/Contents/MacOS/FancyViewer"
echo "Built $APP ($VERSION)"
