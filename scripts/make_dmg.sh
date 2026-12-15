#!/bin/bash
# Builds FancyViewer.app (scripts/make_mac_app.sh) and packs it in a disk image for installing:
# open the .dmg, drag FancyViewer to Applications.
#   scripts/make_dmg.sh <output folder>
# The image is compressed (UDZO) and checked with `hdiutil verify`.
set -euo pipefail
OUT="${1:?output folder}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
"$ROOT/scripts/make_mac_app.sh" "$OUT"
VERSION=$(/usr/libexec/PlistBuddy -c "Print CFBundleShortVersionString" "$OUT/FancyViewer.app/Contents/Info.plist")
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
cp -R "$OUT/FancyViewer.app" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
DMG="$OUT/FancyViewer-$VERSION.dmg"
rm -f "$DMG"
hdiutil create -volname "FancyViewer $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG" >/dev/null
hdiutil verify "$DMG" >/dev/null
echo "Built $DMG"
