#!/bin/sh
# Build the macOS app from the working tree and install it as
# /Applications/vile.app. The build skips updater artifacts, so it needs no
# signing key. A running vile keeps the old build until it is relaunched.
# Usage: sh tools/install-local.sh
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
dest=/Applications/vile.app
cd "$root/app"

npm run --silent tauri -- build --bundles app \
  --config '{"bundle":{"createUpdaterArtifacts":false}}'

built="$root/target/release/bundle/macos/vile.app"
test -d "$built"

# Copy next to the destination first, then swap, so a failed copy never
# leaves a half-installed app.
staging="$dest.installing"
rm -rf "$staging"
ditto "$built" "$staging"
rm -rf "$dest"
mv "$staging" "$dest"

echo "installed $(defaults read "$dest/Contents/Info.plist" CFBundleShortVersionString) ($(git -C "$root" rev-parse --short HEAD)) to $dest"
