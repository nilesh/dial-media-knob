#!/bin/bash
# Builds "Dial Media Knob.app" and installs it to ~/Applications.
#
#   ./scripts/build-app.sh
#
# Set INSTALL_DIR to install somewhere else. If "Launch at Login" is on and
# you change INSTALL_DIR, switch it off and on again in the menu: the login
# entry stores the app's path.
set -euo pipefail
cd "$(dirname "$0")/.."

APP_NAME="Dial Media Knob"
BUNDLE_ID="com.github.nilesh.dial-media-knob"   # keep in step with src/paths.rs
BINARY="dial-companion"
INSTALL_DIR="${INSTALL_DIR:-$HOME/Applications}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

cargo build --release

STAGE="target/app/$APP_NAME.app"
rm -rf target/app
mkdir -p "$STAGE/Contents/MacOS"
cp "target/release/$BINARY" "$STAGE/Contents/MacOS/$BINARY"

# LSUIElement makes it a menu bar app: no Dock icon and no app menu.
cat > "$STAGE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>$APP_NAME</string>
    <key>CFBundleDisplayName</key>
    <string>$APP_NAME</string>
    <key>CFBundleIdentifier</key>
    <string>$BUNDLE_ID</string>
    <key>CFBundleExecutable</key>
    <string>$BINARY</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST

# Ad hoc signature: enough to run on the Mac that built it.
codesign --force --sign - "$STAGE"

# Stop a running copy before replacing it. Only one program can hold the
# Dial's serial port.
pkill -x "$BINARY" 2>/dev/null || true

mkdir -p "$INSTALL_DIR"
rm -rf "$INSTALL_DIR/$APP_NAME.app"
ditto "$STAGE" "$INSTALL_DIR/$APP_NAME.app"

echo "Installed $INSTALL_DIR/$APP_NAME.app (version $VERSION)"
echo "Start it with: open \"$INSTALL_DIR/$APP_NAME.app\""
