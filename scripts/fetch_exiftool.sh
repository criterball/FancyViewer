#!/usr/bin/env bash
# Downloads ExifTool (Phil Harvey, Perl, Artistic/GPL licence) and checks it against the SHA-256 that
# exiftool.org publishes. Installs into ../tools/exiftool (next to the repository, never in git), where the
# development build and scripts/make_mac_app.sh look for it.
set -euo pipefail
VERSION=13.68
SHA256=5924f8d1c12f1ac2327eaa0fc59516506d3ae14fdaf5e691b025a0946c2453ef
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="${1:-$ROOT/../tools/exiftool}"
TMPD="$(mktemp -d)"
trap 'rm -rf "$TMPD"' EXIT
curl -fsSL -o "$TMPD/et.tar.gz" "https://sourceforge.net/projects/exiftool/files/Image-ExifTool-$VERSION.tar.gz/download"
GOT="$(shasum -a 256 "$TMPD/et.tar.gz" | cut -d' ' -f1)"
if [ "$GOT" != "$SHA256" ]; then
    echo "ERROR: checksum does not match (got $GOT)" >&2
    exit 1
fi
tar -xzf "$TMPD/et.tar.gz" -C "$TMPD"
rm -rf "$DEST"
mkdir -p "$DEST"
cp "$TMPD/Image-ExifTool-$VERSION/exiftool" "$TMPD/Image-ExifTool-$VERSION/README" "$DEST/"
cp -R "$TMPD/Image-ExifTool-$VERSION/lib" "$DEST/"
echo "ExifTool $("$DEST/exiftool" -ver) installed in $DEST"
