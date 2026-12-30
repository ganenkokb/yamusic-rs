#!/bin/sh
# Build a locally signed app. Use --release [arm64|x86_64] for distribution.
set -eu
cd "$(dirname "$0")/.."
out="${CARGO_TARGET_DIR:-target}"
if [ "$#" = 0 ]; then
    cargo build --locked --profile fast -p yamusic-rs
    out="$out/fast"
elif [ "$1" = "--release" ] && [ "$#" -le 2 ]; then
    case "${2:-$(uname -m)}" in
        arm64) target=aarch64-apple-darwin ;;
        x86_64) target=x86_64-apple-darwin ;;
        *) echo "Expected arm64 or x86_64" >&2; exit 2 ;;
    esac
    export MACOSX_DEPLOYMENT_TARGET=12.0
    cargo build --locked --release --target "$target" -p yamusic-rs
    out="$out/$target/release"
else
    echo "Usage: sh tools/macos.sh [--release [arm64|x86_64]]" >&2
    exit 2
fi
app="$out/Yamusic RS.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp LICENSE "$app/Contents/Resources/LICENSE"
cp "$out/yamusic-rs" "$app/Contents/MacOS/yamusic-rs"
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>yamusic-rs</string>
  <key>CFBundleIdentifier</key><string>local.yamusic-rs</string>
  <key>CFBundleName</key><string>Yamusic RS</string>
  <key>CFBundleDisplayName</key><string>Яндекс Музыка RS</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
icons="$out/AppIcon.iconset"
mkdir -p "$icons"
for n in 16 32 128 256; do
    cp "packaging/icons/$n.png" "$icons/icon_${n}x${n}.png"
    if [ "$n" -lt 256 ]; then
        cp "packaging/icons/$((2*n)).png" "$icons/icon_${n}x${n}@2x.png"
    fi
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/AppIcon.icns"
codesign --force --sign - "$app"
printf 'Built %s\n' "$app"
