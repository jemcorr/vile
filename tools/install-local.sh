#!/bin/sh
set -eu

repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo"

if [ "$(uname -s)" != "Darwin" ]; then
    echo "tools/install-local.sh builds a macOS .app bundle; run on macOS." >&2
    exit 1
fi

version=$(awk '
    /^\[workspace\.package\]/ { in_ws = 1; next }
    /^\[/ { in_ws = 0 }
    in_ws && /^version[[:space:]]*=/ {
        gsub(/.*=[[:space:]]*"|".*/, "", $0)
        print $0
        exit
    }
' "$repo/Cargo.toml")

if [ -z "$version" ]; then
    echo "Could not determine workspace version from Cargo.toml" >&2
    exit 1
fi

cargo build --release -p vile-desktop

bin="$repo/target/release/vile-app"
icon="$repo/crates/vile-desktop/assets/icons/icon.icns"
stage="$repo/target/packager/vile.app"
target="/Applications/vile.app"
backup="/Applications/.vile.app.old.$$"

rm -rf "$stage"
mkdir -p "$stage/Contents/MacOS" "$stage/Contents/Resources"
cp "$bin" "$stage/Contents/MacOS/vile-app"
chmod 755 "$stage/Contents/MacOS/vile-app"
cp "$icon" "$stage/Contents/Resources/icon.icns"

cat >"$stage/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>vile-app</string>
    <key>CFBundleIconFile</key>
    <string>icon.icns</string>
    <key>CFBundleIdentifier</key>
    <string>com.eduardocorrea.vile</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>vile</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${version}</string>
    <key>CFBundleVersion</key>
    <string>${version}</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

codesign --force --deep -s - "$stage"

if [ -d "$target" ]; then
    rm -rf "$backup"
    mv "$target" "$backup"
    if ! mv "$stage" "$target"; then
        mv "$backup" "$target"
        exit 1
    fi
    rm -rf "$backup"
else
    mv "$stage" "$target"
fi

echo "Installed $target ($version)"
