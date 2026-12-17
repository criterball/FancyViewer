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
  <!-- Pictures, videos and folders FancyViewer can open: it is offered in Finder's "Open With", and can be
       made the default app for a kind of file (Get Info, Open with, Change All). "Alternate" never takes
       over from another app by itself. Types that conform to public.image / public.movie are covered too. -->
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Picture</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.image</string>
        <string>public.jpeg</string>
        <string>public.png</string>
        <string>com.compuserve.gif</string>
        <string>com.microsoft.bmp</string>
        <string>org.webmproject.webp</string>
        <string>public.tiff</string>
        <string>public.heic</string>
        <string>public.heif</string>
        <string>public.avif</string>
        <string>public.jpeg-xl</string>
        <string>public.jpeg-2000</string>
        <string>com.adobe.photoshop-image</string>
        <string>public.svg-image</string>
        <string>com.truevision.tga-image</string>
        <string>com.microsoft.ico</string>
        <string>com.ilm.openexr-image</string>
        <string>public.radiance</string>
        <string>public.pbm</string>
        <string>com.sgi.sgi-image</string>
        <string>public.camera-raw-image</string>
        <string>com.adobe.raw-image</string>
        <string>com.adobe.photoshop-large-image</string>
        <string>com.microsoft.dds</string>
        <string>org.nema.dicom</string>
        <string>com.canon.cr2-raw-image</string>
        <string>com.canon.cr3-raw-image</string>
        <string>com.nikon.raw-image</string>
        <string>com.sony.arw-raw-image</string>
        <string>com.fuji.raw-image</string>
        <string>com.olympus.raw-image</string>
        <string>com.panasonic.rw2-raw-image</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>3D model</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.standard-tesselated-geometry-format</string>
        <string>com.bambulab.3mf</string>
        <string>public.geometry-definition-format</string>
        <string>public.polygon-file-format</string>
        <string>org.khronos.gltf</string>
        <string>org.khronos.glb</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Video</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.movie</string>
        <string>public.mpeg-4</string>
        <string>com.apple.quicktime-movie</string>
        <string>public.avi</string>
        <string>org.matroska.mkv</string>
        <string>org.webmproject.webm</string>
        <string>public.mpeg-2-transport-stream</string>
        <string>public.mpeg</string>
        <string>public.mpeg-2-video</string>
        <string>com.apple.m4v-video</string>
        <string>public.avchd-mpeg-2-transport-stream</string>
        <string>public.3gpp</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Folder</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>None</string>
      <key>LSItemContentTypes</key><array><string>public.folder</string></array>
    </dict>
  </array>
  <key>NSPhotoLibraryUsageDescription</key><string>FancyViewer asks Photos to delete the pictures you delete in the Photos library (they go to Recently Deleted), and leaves deleted ones out of its list.</string>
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
