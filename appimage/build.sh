#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Packages the result of "make build" as an AppImage, in target/appimage.
# Meant for Ubuntu 24.04; see .github/workflows/appimage.yml for what it needs.

set -euo pipefail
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
mkdir -p "$tools" "$usr/lib/gio-modules"
github=https://github.com
download $github/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage \
    c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d "$tools/linuxdeploy"
download $github/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 "$tools/appimagetool"
download $github/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d "$tools/runtime"

make install DESTDIR="$appdir" PREFIX=/usr
strip "$usr/bin/archivista"

# Ghostscript reads its startup files, fonts and character maps from here.
# Many are links to other packages, so copy what they point to.
gs_data=/usr/share/ghostscript/$(gs --version)
[ -d "$gs_data" ] || gs_data=$(dirname "$(dirname "$(dirname "$(dpkg -L libgs-common libgs10-common 2>/dev/null | grep 'Resource/Init/gs_init.ps$')")")")
mkdir -p "$usr/share/ghostscript"
for folder in Resource lib iccprofiles fonts; do
    [ ! -d "$gs_data/$folder" ] || cp -rL "$gs_data/$folder" "$usr/share/ghostscript/"
done
test -f "$usr/share/ghostscript/Resource/Init/gs_init.ps"

# GTK reads SVG icons with a gdk-pixbuf plugin. Without a folder in its name,
# the plugin is searched for next to the other libraries.
svg_loader=$(ls $multiarch/gdk-pixbuf-2.0/2.10.0/loaders/*svg.so)
$multiarch/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders "$svg_loader" |
    sed "s|^\"/.*/|\"|" > "$usr/lib/gdk-pixbuf-loaders.cache"

mkdir -p "$usr/share/icons/Adwaita" "$usr/share/glib-2.0/schemas"
cp -r /usr/share/icons/Adwaita/{index.theme,symbolic} "$usr/share/icons/Adwaita/"
cp /usr/share/glib-2.0/schemas/org.gtk.gtk4.*.xml "$usr/share/glib-2.0/schemas/"
glib-compile-schemas "$usr/share/glib-2.0/schemas"

# Texts that come from the libraries, such as those of the About dialog.
while read -r lang; do
    for domain in gtk40 libadwaita; do
        for folder in /usr/share/locale-langpack /usr/share/locale; do
            file=$folder/$lang/LC_MESSAGES/$domain.mo
            [ -f "$file" ] || continue
            install -Dm644 "$file" "$usr/share/locale/$lang/LC_MESSAGES/$domain.mo"
            continue 2
        done
        echo "No $domain translation for $lang" >&2
        exit 1
    done
done < po/LINGUAS

"$tools/linuxdeploy" --appdir "$appdir" \
    --executable "$usr/bin/archivista" \
    --executable "$(command -v qpdf)" \
    --executable "$(command -v gs)" \
    --library "$svg_loader" \
    --desktop-file "$usr/share/applications/$app_id.desktop" \
    --icon-file "$usr/share/icons/hicolor/scalable/apps/$app_id.svg" \
    --custom-apprun appimage/AppRun

# Licenses of everything included, and the list of sources to offer.
owners() { # file...
    dpkg -S "$@" 2>/dev/null | sed 's|: /.*||' | tr ',' '\n' | tr -d ' ' | cut -d: -f1
}
packages=$({
    echo adwaita-icon-theme
    echo ghostscript
    echo qpdf
    for folder in Resource lib iccprofiles fonts; do
        [ ! -d "$gs_data/$folder" ] || find -L "$gs_data/$folder" -type f -exec readlink -f {} +
    done | sort -u | while read -r file; do owners "$file"; done
    find "$usr/lib" -maxdepth 1 -name '*.so*' -printf '%f\n' | while read -r name; do
        owners "*/$name" | head -n 1
    done
} | sort -u)
doc=$usr/share/doc
for package in $packages; do
    install -Dm644 "/usr/share/doc/$package/copyright" "$doc/$package/copyright"
done
install -Dm644 LICENSE "$doc/archivista/copyright"
# shellcheck disable=SC2086
dpkg-query -W -f '${source:Package}=${source:Version}\n' $packages | sort -u > "$out/sources.txt"
cp "$out/sources.txt" "$doc/archivista/sources.txt"

"$tools/appimagetool" --no-appstream --runtime-file "$tools/runtime" \
    "$appdir" "$out/Archivista-$version-x86_64.AppImage"
