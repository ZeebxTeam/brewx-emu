#!/bin/sh
# Builds the flat, relocatable folder the Linux nightly ships: both binaries at the root, Qt
# libraries, plugins and QML modules beside them, and a qt.conf that points at both.
#
# The folder is flat on purpose: the updater replaces the folder the executable lives in, so
# `brewx-qt` has to sit next to `lib/`, not inside an AppDir's `usr/bin`.
set -eu

out=${1:?uso: linux-bundle.sh <pasta-de-saida>}
qt=${QT_ROOT_DIR:-/usr/lib/x86_64-linux-gnu/qt6}
libs=${QT_LIBS_DIR:-/usr/lib/x86_64-linux-gnu}

rm -rf "$out"
mkdir -p "$out/lib" "$out/plugins" "$out/qml"

cp target/release/brewx-qt target/release/brewx-headless "$out/"
# For a .desktop entry the user writes; the window icon itself is compiled into brewx-qt.
cp assets/icon-512.png "$out/brewx.png"

# The Qt shared libraries the binaries link against. Everything else they need is a normal
# desktop dependency (OpenGL, fontconfig, xcb), which the target system already has.
cp -a "$libs"/libQt6*.so.6* "$out/lib/"

# Platform and image plugins (xcb, wayland, imageformats, tls). SQL drivers would drag SQLite in.
cp -a "$qt/plugins/." "$out/plugins/"
rm -rf "$out/plugins/sqldrivers" "$out/plugins/designer" "$out/plugins/qmltooling"

cp -a "$qt/qml/." "$out/qml/"

cat > "$out/qt.conf" <<'EOF'
[Paths]
Prefix = .
Plugins = plugins
Qml2Imports = qml
EOF

if command -v patchelf >/dev/null 2>&1; then
    patchelf --set-rpath '$ORIGIN/lib' "$out/brewx-qt" "$out/brewx-headless"
else
    echo "aviso: sem patchelf, os binários só acham o Qt se LD_LIBRARY_PATH apontar para $out/lib" >&2
fi

echo "empacotado em $out"
