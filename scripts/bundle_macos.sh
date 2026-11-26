#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
BINARY="$ROOT_DIR/src-tauri/target/release/ogulniega-minecraft"
ICON="$ROOT_DIR/src-tauri/icons/icon.icns"
DIST_DIR="$ROOT_DIR/dist"
APP_NAME="Ogulniega Minecraft.app"
APP_DIR="$DIST_DIR/$APP_NAME"
VERSION="0.0.15"
ARCH="$(uname -m)"
if [ "$ARCH" = "arm64" ]; then
  ARCH_LABEL="aarch64"
else
  ARCH_LABEL="$ARCH"
fi
DMG_NAME="Ogulniega Minecraft_${VERSION}_${ARCH_LABEL}.dmg"
DMG_PATH="$DIST_DIR/$DMG_NAME"

if [ ! -f "$BINARY" ]; then
  echo "Release binary not found at $BINARY. Building..."
  (cd "$ROOT_DIR/src-tauri" && cargo build --release)
fi

rm -rf "$APP_DIR" "$DMG_PATH"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$BINARY" "$APP_DIR/Contents/MacOS/ogulniega-minecraft"
chmod +x "$APP_DIR/Contents/MacOS/ogulniega-minecraft"
cp "$ICON" "$APP_DIR/Contents/Resources/icon.icns"

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Ogulniega Minecraft</string>
  <key>CFBundleExecutable</key>
  <string>ogulniega-minecraft</string>
  <key>CFBundleIconFile</key>
  <string>icon</string>
  <key>CFBundleIdentifier</key>
  <string>com.ogulniega.minecraft</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Ogulniega Minecraft</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.games</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

# Ad-hoc sign the app bundle for local Apple Silicon execution
codesign --force --deep --sign - "$APP_DIR"

# Create DMG with /Applications drag-install link
STAGING="$(mktemp -d)"
trap 'rm -rf "$STAGING"' EXIT
cp -R "$APP_DIR" "$STAGING/"
ln -s /Applications "$STAGING/Applications"

hdiutil create \
  -volname "Ogulniega Minecraft" \
  -srcfolder "$STAGING" \
  -ov \
  -format UDZO \
  "$DMG_PATH"

echo "Built app: $APP_DIR"
echo "Built dmg: $DMG_PATH"
