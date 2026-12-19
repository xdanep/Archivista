#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds current versions of GTK and libadwaita, with the libraries that they
# need newer than those of Ubuntu 24.04. The AppImage then looks like the latest
# GNOME, and still runs on older systems.
#
# Usage: libraries.sh FOLDER. It also keeps the sources and licenses there.

set -euo pipefail

prefix=$1
gnome=https://download.gnome.org/sources
freedesktop=https://gitlab.freedesktop.org
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

export PATH="$prefix/bin:$PATH"
export LD_LIBRARY_PATH="$prefix/lib"
export PKG_CONFIG_PATH="$prefix/lib/pkgconfig:$prefix/share/pkgconfig"
export XDG_DATA_DIRS="$prefix/share:/usr/local/share:/usr/share"

build() { # url sha256 meson-option...
    local url=$1 sum=$2 file name
    shift 2
    file=$prefix/sources/$(basename "$url")
    name=$(basename "$url" .tar.xz)
    echo "::group::$name"
    mkdir -p "$prefix/sources" "$prefix/licenses/$name"
    curl -fsSL --retry 3 -o "$file" "$url"
    echo "$sum  $file" | sha256sum --check
    tar -xf "$file" -C "$work"
    meson setup "$work/build-$name" "$work/$name" --prefix="$prefix" --libdir=lib \
        --buildtype=release --wrap-mode=nodownload "$@"
    meson install -C "$work/build-$name" --strip
    find "$work/$name" -maxdepth 1 \( -name 'COPYING*' -o -name 'LICENSE*' \) \
        -exec cp -rL {} "$prefix/licenses/$name/" \;
    echo "::endgroup::"
}

build $freedesktop/-/project/121/uploads/5f5d2e19a230e8b8250d9a7c2f280846/wayland-1.26.0.tar.xz \
    64176eaa46e4969903e286f8e5ef8331affc17fdf03ac9b58381d2b23162b7a3 \
    -Ddocumentation=false -Dtests=false -Ddtd_validation=false
build $freedesktop/-/project/2891/uploads/b09ec29f7a671bffbfa8896065864a04/wayland-protocols-1.50.tar.xz \
    4460c20cfcf68b994a5ee206ed15fc19ad312f16c96075186e83b0e3f4aa48a5 \
    -Dtests=false
build $gnome/glib/2.90/glib-2.90.3.tar.xz \
    03210c169b2e5f122fd7e12070c7423f4fbf9139cecdeb9c6a11ef4d46773574 \
    -Dtests=false -Dintrospection=disabled
# Uses the settings and the font cache of the system.
build $freedesktop/api/v4/projects/890/packages/generic/fontconfig/2.18.4/fontconfig-2.18.4.tar.xz \
    95013637eff5f81d4871dd16cd098c273264c16d0f9f0b27cc43b81b2794bee3 \
    -Dtests=disabled -Ddoc=disabled -Dcache-build=disabled --sysconfdir=/etc --localstatedir=/var
build https://github.com/harfbuzz/harfbuzz/releases/download/15.2.0/harfbuzz-15.2.0.tar.xz \
    e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb \
    -Dtests=disabled -Ddocs=disabled -Dutilities=disabled -Dintrospection=disabled
build https://cairographics.org/releases/cairo-1.18.6.tar.xz \
    1c767308174337a74694da0f3ec069c271452163a1ef4540964c50c301f157d4 \
    -Dtests=disabled
build $gnome/pango/1.59/pango-1.59.0.tar.xz \
    83e24a8cb7fa42c7a679789bd9793179c9f1777524f25e301b77efd7d1f2bbc0 \
    -Dintrospection=disabled -Dbuild-testsuite=false -Dbuild-examples=false
build $gnome/gtk/4.24/gtk-4.24.2.tar.xz \
    05561abc25d1b1400136bf79ab68830cb4b053d1922ae97e551b3f19755bf3cb \
    -Dmedia-gstreamer=disabled -Dprint-cups=disabled -Dintrospection=disabled \
    -Dbuild-demos=false -Dbuild-testsuite=false -Dbuild-examples=false -Dbuild-tests=false
build $gnome/libadwaita/1.10/libadwaita-1.10.0.tar.xz \
    b1bf56239269d101a6391ad4553c910eff9cc6170b803916405477ef60a66c84 \
    -Dintrospection=disabled -Dvapi=false -Dtests=false -Dexamples=false
build $gnome/adwaita-icon-theme/51/adwaita-icon-theme-51.0.tar.xz \
    ba561cf3c96305a47179fa5605856ad695c9238ea07f7093aebd9ba80c4e323b
