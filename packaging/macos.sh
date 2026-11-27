#!/usr/bin/env bash
set -euo pipefail
umask 022

version=${1:?release version required}
arch=${2:?architecture required}
binary=${3:?binary path required}
mkdir -p dist
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
app="$root/CommitCraft.app"
mkdir -p "$app/Contents/MacOS"
install -m755 "$binary" "$app/Contents/MacOS/commitcraft"
mkdir -p "$app/Contents/Frameworks" "$app/Contents/Resources"
cp LICENSE "$app/Contents/Resources/"
ffmpeg_prefix=$(brew --prefix ffmpeg)
if [[ -f "$ffmpeg_prefix/LICENSE.md" ]]; then
    cp "$ffmpeg_prefix/LICENSE.md" "$app/Contents/Resources/FFmpeg-LICENSE.md"
fi
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>CommitCraft</string>
<key>CFBundleDisplayName</key><string>CommitCraft</string>
<key>CFBundleIdentifier</key><string>io.github.srt8hellcat2-ui.commitcraft</string>
<key>CFBundleExecutable</key><string>commitcraft</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>${version%%-*}</string>
<key>CFBundleVersion</key><string>${version%%-*}</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
dylibbundler -of -b -x "$app/Contents/MacOS/commitcraft" -d "$app/Contents/Frameworks" \
    -p '@executable_path/../Frameworks/' -s "$ffmpeg_prefix/lib"
if [[ -n ${MACOS_DEVELOPER_ID:-} ]]; then
    find "$app/Contents/Frameworks" -type f -name '*.dylib' -exec \
        codesign --force --options runtime --timestamp --sign "$MACOS_DEVELOPER_ID" {} \;
    codesign --force --options runtime --timestamp --sign "$MACOS_DEVELOPER_ID" "$app"
    codesign --verify --deep --strict "$app"
fi
ln -s /Applications "$root/Applications"
dmg="dist/commitcraft-$version-$arch.dmg"
hdiutil create -volname CommitCraft -srcfolder "$root" -ov -format UDZO "$dmg"
if [[ -n ${MACOS_DEVELOPER_ID:-} ]]; then
    codesign --force --timestamp --sign "$MACOS_DEVELOPER_ID" "$dmg"
    codesign --verify "$dmg"
fi
