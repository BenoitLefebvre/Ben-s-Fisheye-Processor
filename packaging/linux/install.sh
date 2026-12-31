#!/bin/sh
# Adds the app to your applications menu, for your user only.
set -eu
cd "$(dirname "$0")"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN="$HOME/.local/bin"
mkdir -p "$BIN" "$DATA/applications" "$DATA/icons/hicolor/256x256/apps"
install -m 755 fisheye-processor "$BIN/fisheye-processor"
install -m 644 fisheye-processor.png "$DATA/icons/hicolor/256x256/apps/"
sed "s|^Exec=.*|Exec=\"$BIN/fisheye-processor\" %f|" fisheye-processor.desktop \
    > "$DATA/applications/fisheye-processor.desktop"
echo "Installed. Look for \"Ben's Fisheye Processor\" in your applications."
