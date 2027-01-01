#!/bin/sh
# Builds "dist/Ben's Fisheye Processor.app" and a zip of it for downloading.
set -eu
cd "$(dirname "$0")"

NAME="Ben's Fisheye Processor"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP="dist/$NAME.app"

export MACOSX_DEPLOYMENT_TARGET=12.0
# Keep this Mac's folder names out of the app.
export RUSTFLAGS="--remap-path-prefix=$HOME=~"
cargo build --release
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/fisheye-processor "$APP/Contents/MacOS/"
cp assets/AppIcon.icns LICENSE "$APP/Contents/Resources/"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>$NAME</string>
	<key>CFBundleDisplayName</key><string>$NAME</string>
	<key>CFBundleIdentifier</key><string>com.benapp.fisheyeprocessor.rust</string>
	<key>CFBundleExecutable</key><string>fisheye-processor</string>
	<key>CFBundleIconFile</key><string>AppIcon</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$VERSION</string>
	<key>CFBundleVersion</key><string>1</string>
	<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.photography</string>
	<key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
# Signed for this Mac only. Sharing the app needs a Developer ID signature.
codesign --force --sign - "$APP"
ZIP="dist/Bens-Fisheye-Processor-$VERSION-$(uname -m).zip"
rm -f "$ZIP"
ditto -c -k --norsrc --keepParent "$APP" "$ZIP"
echo "Built $APP and $ZIP"
