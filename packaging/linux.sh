#!/usr/bin/env bash
set -euo pipefail
umask 022

version=${1:?release version required}
binary=${2:?binary path required}
output=${DIST_DIR:-dist}
mkdir -p "$output"
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
app_id=io.github.srt8hellcat2-ui.commitcraft

install -Dm755 "$binary" "$root/deb/usr/bin/commitcraft"
install -Dm644 packaging/commitcraft.desktop "$root/deb/usr/share/applications/$app_id.desktop"
install -Dm644 launcher/commitcraft.png "$root/deb/usr/share/icons/hicolor/128x128/apps/$app_id.png"
install -Dm644 LICENSE "$root/deb/usr/share/doc/commitcraft/copyright"
mkdir -p "$root/deb/DEBIAN"
mkdir -p "$root/deps/debian"
touch "$root/deps/debian/control"
deps=$(cd "$root/deps" && dpkg-shlibdeps -O -e"$root/deb/usr/bin/commitcraft" | sed -n 's/^shlibs:Depends=//p')
test -n "$deps"
deb_version=${version/-/'~'}
cat > "$root/deb/DEBIAN/control" <<CONTROL
Package: commitcraft
Version: $deb_version
Architecture: amd64
Maintainer: CommitCraft
Homepage: https://github.com/srt8hellcat2-ui/commitcraft
Depends: git, libgl1, libx11-6, libxkbcommon0, $deps
Recommends: git-lfs, mesa-vulkan-drivers
Section: devel
Priority: optional
Description: Visual Git client for creative projects
 Compare media revisions and inspect Craft project metadata.
CONTROL
dpkg-deb --root-owner-group --build "$root/deb" "$output/commitcraft-$version-x86_64.deb"

# linuxdeploy traverses the executable's shared-library dependencies, including
# FFmpeg. Ubuntu 24.04 is the glibc baseline for these packages.
install -Dm755 "$binary" "$root/AppDir/usr/bin/commitcraft"
install -Dm644 launcher/commitcraft.png "$root/AppDir/usr/share/icons/hicolor/128x128/apps/$app_id.png"
install -Dm644 LICENSE "$root/AppDir/usr/share/doc/commitcraft/LICENSE"
mapfile -t media_libraries < <(
    ldd "$binary" | sed -nE 's/^[[:space:]]*(lib(avcodec|avformat|avutil|swscale|swresample))\.so\.([0-9]+)[[:space:]].*/\1\3/p' | sort -u
)
for package in "${media_libraries[@]}"; do
    install -Dm644 "/usr/share/doc/$package/copyright" "$root/AppDir/usr/share/doc/$package/copyright"
done
tool="$root/linuxdeploy.AppImage"
curl --fail --silent --show-error --location \
    https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage \
    --output "$tool"
chmod +x "$tool"
APPIMAGE_EXTRACT_AND_RUN=1 OUTPUT="commitcraft-$version-x86_64.AppImage" \
    "$tool" --appdir "$root/AppDir" --desktop-file packaging/commitcraft.desktop \
    --icon-file "$root/AppDir/usr/share/icons/hicolor/128x128/apps/$app_id.png" --output appimage
mv "commitcraft-$version-x86_64.AppImage" "$output/"
