#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Checks that the AppImage works on this system: its programs process a file and
# its window stays open. Needs Xvfb and D-Bus.
#
# Usage: test.sh FILE.AppImage

set -euo pipefail
appimage=$(realpath "$1")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"

chmod +x "$appimage"
"$appimage" --appimage-extract > /dev/null
export APPDIR=$work/squashfs-root

echo "Looking for missing libraries"
missing=$(find "$APPDIR/usr/bin" "$APPDIR/usr/lib" -type f \( -perm -u+x -o -name '*.so*' \) \
    -exec ldd {} \; 2>&1 | grep -E 'not found' | sort -u || true)
if [ -n "$missing" ]; then
    echo "$missing"
    exit 1
fi

echo "Processing a file"
# The same environment as the app, running another program.
sed 's|^exec .*|exec "$@"|' "$APPDIR/AppRun" > run
cat > page.ps <<'PS'
%!PS
/Helvetica findfont 30 scalefont setfont 72 700 moveto (Archivista) show showpage
PS
for program in gs qpdf; do
    sh run sh -c "command -v $program" | grep "^$APPDIR/"
done
sh run gs -q -dBATCH -dNOPAUSE -sDEVICE=pdfwrite -dPDFSETTINGS=/ebook -sOutputFile=page.pdf page.ps
sh run qpdf page.pdf --rotate=+90 rotated.pdf
sh run qpdf --check rotated.pdf

echo "Opening the window"
cat > open.sh <<'SH'
"$1" > log 2>&1 &
app=$!
for _ in $(seq 30); do
    sleep 1
    xwininfo -root -tree | grep -q '"Archivista"' && break
done
xwininfo -root -tree | grep '"Archivista"' || { cat log; exit 1; }
sleep 3
kill -0 $app
kill $app
SH
GDK_BACKEND=x11 xvfb-run -a dbus-run-session -- bash open.sh "$APPDIR/AppRun"
cat log
echo "Everything works"
