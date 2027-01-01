#!/bin/sh
# Packs UI, service and QML into a Harmattan .deb.
#
#   tools/build-deb.sh [version]     # -> build/osmkarte_<version>_armel.deb
#
# No versioned dependencies: the installed Qt is 4.7.4~git..., and "~"
# sorts below the empty string.
set -e
cd "$(dirname "$0")/.."
VERSION=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' dienst/Cargo.toml | head -1)}
STAGE=build/stage-meego
rm -rf "$STAGE"
for b in osmkarte osm-dienst; do
    [ -x build/meego/$b ] || { echo "build/meego/$b missing -- run tools/build-meego.sh" >&2; exit 1; }
done
[ -f icons/icon-80.png ] || python3 icons/make-icon.py
mkdir -p "$STAGE/opt/osmkarte/bin" "$STAGE/opt/osmkarte/qml" "$STAGE/usr/share/applications" \
         "$STAGE/usr/share/icons/hicolor/80x80/apps" "$STAGE/DEBIAN"
install -m 755 build/meego/osmkarte build/meego/osm-dienst "$STAGE/opt/osmkarte/bin/"
install -m 644 meego/qml/*.qml meego/qml/*.js "$STAGE/opt/osmkarte/qml/"
cp -r meego/qml/pfeile meego/qml/ansagen "$STAGE/opt/osmkarte/qml/"
install -m 644 meego/paket/osmkarte.desktop "$STAGE/usr/share/applications/"
install -m 644 icons/icon-80.png "$STAGE/usr/share/icons/hicolor/80x80/apps/osmkarte.png"
install -m 644 meego/paket/_aegis "$STAGE/DEBIAN/_aegis"
VERSION="$VERSION" STAGE="$STAGE" python3 - <<'PY'
import base64, io, os, textwrap
icon = base64.b64encode(open("icons/icon-64.png", "rb").read()).decode("ascii")
text = io.open("meego/paket/control.in", encoding="utf-8").read()
text = text.replace("@VERSION@", os.environ["VERSION"])
# each base64 line needs a leading space, or the package manager shows no icon
text = text.replace("@ICON@", "\n".join(" " + z for z in textwrap.wrap(icon, 76)))
io.open(os.environ["STAGE"] + "/DEBIAN/control", "w", encoding="utf-8").write(text)
PY
python3 tools/mkdeb.py "$STAGE" "build/osmkarte_${VERSION}_armel.deb"
