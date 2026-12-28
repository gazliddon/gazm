#!/bin/sh
set -eu
dest="${1:?provide the parent directory of Dropzone}"
app="$dest/Gazm.app/Contents"
cargo build --locked
mkdir -p "$app/MacOS"
cp target/debug/gazm-ui "$app/MacOS/Gazm"
cat >"$app/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Gazm</string>
<key>CFBundleIdentifier</key><string>local.gazm.workbench</string>
<key>CFBundleExecutable</key><string>Gazm</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$dest/Gazm.app"
