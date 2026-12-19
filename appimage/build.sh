#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Packages the result of "make build" as an AppImage, in target/appimage.
# Meant for Ubuntu 24.04; see .github/workflows/appimage.yml for what it needs.
#
# Usage: build.sh FOLDER, with the folder that libraries.sh filled.

set -euo pipefail
libraries=$(realpath "$1")
cd "$(dirname "$0")/.."

app_id=io.github.xdanep.Archivista
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
out=$PWD/target/appimage
tools=$out/tools
appdir=$out/AppDir
usr=$appdir/usr
multiarch=/usr/lib/x86_64-linux-gnu

# Containers have no FUSE.
export APPIMAGE_EXTRACT_AND_RUN=1
export NO_STRIP=1

download() { # url sha256 file
    [ -f "$3" ] || curl -fsSL --retry 3 -o "$3" "$1"
    echo "$2  $3" | sha256sum --check --quiet
    chmod +x "$3"
}

rm -rf "$appdir"
mkdir -p "$tools" "$usr/lib/gio-modules" "$usr/share/glib-2.0"
github=https://github.com
download $github/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage \
    c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d "$tools/linuxdeploy"
download $github/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 "$tools/appimagetool"
download $github/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d "$tools/runtime"

make install DESTDIR="$appdir" PREFIX=/usr
strip "$usr/bin/archivista"

# AppManager and other tools show this page.
sed -i '/^\[Desktop Entry\]/a X-AppImage-Homepage=https://github.com/xdanep/Archivista' \
    "$usr/share/applications/$app_id.desktop"

# Ghostscript reads its startup files, fonts and character maps from here.
# Many are links to other packages, so copy what they point to.
gs_data=/usr/share/ghostscript/$(gs --version)
[ -d "$gs_data" ] || gs_data=$(dirname "$(dirname "$(dirname "$(dpkg -L libgs-common libgs10-common 2>/dev/null | grep 'Resource/Init/gs_init.ps$')")")")
mkdir -p "$usr/share/ghostscript"
for folder in Resource lib iccprofiles fonts; do
    [ ! -d "$gs_data/$folder" ] || cp -rL "$gs_data/$folder" "$usr/share/ghostscript/"
done
test -f "$usr/share/ghostscript/Resource/Init/gs_init.ps"

mkdir -p "$usr/share/icons/Adwaita"
cp -r "$libraries"/share/icons/Adwaita/{index.theme,symbolic} "$usr/share/icons/Adwaita/"
cp -r "$libraries/share/glib-2.0/schemas" "$usr/share/glib-2.0/"
glib-compile-schemas "$usr/share/glib-2.0/schemas"

# Texts that come from the libraries, such as those of the About dialog.
while read -r lang; do
    for domain in gtk40 libadwaita; do
        install -Dm644 {"$libraries","$usr"}"/share/locale/$lang/LC_MESSAGES/$domain.mo"
    done
done < po/LINGUAS

# linuxdeploy leaves out the libraries that every system has, but GTK needs a
# recent version of these.
LD_LIBRARY_PATH=$libraries/lib "$tools/linuxdeploy" --appdir "$appdir" \
    --executable "$usr/bin/archivista" \
    --executable "$(command -v qpdf)" \
    --executable "$(command -v gs)" \
    --library "$libraries/lib/libwayland-client.so.0" \
    --library "$libraries/lib/libharfbuzz.so.0" \
    --library "$libraries/lib/libfontconfig.so.1" \
    --desktop-file "$usr/share/applications/$app_id.desktop" \
    --icon-file "$usr/share/icons/hicolor/scalable/apps/$app_id.svg" \
    --custom-apprun appimage/AppRun

# Reads the settings of the user, such as the cursor.
cp $multiarch/gio/modules/libdconfsettings.so "$usr/lib/gio-modules/"
patchelf --set-rpath '$ORIGIN/..' "$usr/lib/gio-modules/libdconfsettings.so"

# Licenses of everything included, and the list of sources to offer.
owners() { # file...
    dpkg -S "$@" 2>/dev/null | sed 's|: /.*||' | tr ',' '\n' | tr -d ' ' | cut -d: -f1
}
packages=$({
    echo dconf-gsettings-backend
    echo ghostscript
    echo qpdf
    for folder in Resource lib iccprofiles fonts; do
        [ ! -d "$gs_data/$folder" ] || find -L "$gs_data/$folder" -type f -exec readlink -f {} +
    done | sort -u | while read -r file; do owners "$file"; done
    find "$usr/lib" -maxdepth 1 -name '*.so*' -printf '%f\n' | while read -r name; do
        [ -e "$libraries/lib/$name" ] || owners "*/$name" | head -n 1
    done
} | sort -u)
doc=$usr/share/doc
for package in $packages; do
    install -Dm644 "/usr/share/doc/$package/copyright" "$doc/$package/copyright"
done
cp -r "$libraries"/licenses/* "$doc/"
install -Dm644 LICENSE "$doc/archivista/copyright"
# shellcheck disable=SC2086
dpkg-query -W -f '${source:Package}=${source:Version}\n' $packages | sort -u > "$out/sources.txt"
cp "$out/sources.txt" "$doc/archivista/sources.txt"

# With the update information, tools can find new releases on GitHub. It also
# creates the .zsync file, which lets them download only what changed.
cd "$out"
VERSION=$version "$tools/appimagetool" --no-appstream \
    --updateinformation "gh-releases-zsync|xdanep|Archivista|latest|Archivista-*-x86_64.AppImage.zsync" \
    --runtime-file "$tools/runtime" \
    "$appdir" "$out/Archivista-$version-x86_64.AppImage"
