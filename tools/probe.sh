#!/bin/sh
# PC preview of the N9 UI (see tools/probe/probe.cpp): the real service
# (built for the PC, talking to the real servers) and the real QML in the
# X11 Qt 4.8.1 of the QtSDK with the desktop Harmattan components.
# QtMobility.location does not exist on the PC: tools/probe/location stands
# in for PositionSource (fixed position, PROBE_LAT/PROBE_LON).
#
#   tools/probe.sh 'js:...' warte:2000 bild:/tmp/a.png ...
set -e
cd "$(dirname "$0")/.."
WURZEL=$(pwd)
QT=${QT_DESKTOP:-$HOME/QtSDK/Desktop/Qt/4.8.1/gcc}
KOMP=${QT_KOMPONENTEN:-$HOME/QtSDK/Desktop/Qt/474/gcc}
AUS=${PROBE_AUS:-/tmp/ok-probe}
mkdir -p "$AUS" "$AUS/heim"

. tools/rust.env
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR_PC:-/tmp/ok-target}
cargo build --release --manifest-path dienst/Cargo.toml 2>&1 | grep -E "^error" -A5 || true
DIENST=$CARGO_TARGET_DIR/release/osm-dienst

if [ ! -x "$AUS/probe" ] || [ tools/probe/probe.cpp -nt "$AUS/probe" ] \
        || [ meego/src/Dienst.cpp -nt "$AUS/probe" ] || [ meego/src/System.cpp -nt "$AUS/probe" ]; then
    "$QT/bin/moc" meego/src/Dienst.h -o "$AUS/moc_Dienst.cpp"
    "$QT/bin/moc" -DOK_PC meego/src/System.h -o "$AUS/moc_System.cpp"

    INC="-I$QT/include -I$WURZEL/meego -I$AUS"
    for m in QtCore QtGui QtDBus QtDeclarative; do INC="$INC -I$QT/include/$m"; done
    g++ -D_GLIBCXX_USE_CXX11_ABI=0 -DOK_PC -fPIC -O1 -w $INC \
        tools/probe/probe.cpp meego/src/Dienst.cpp meego/src/System.cpp "$AUS/moc_Dienst.cpp" "$AUS/moc_System.cpp" \
        -o "$AUS/probe" -L"$QT/lib" -lQtDeclarative -lQtDBus -lQtGui -lQtCore -Wl,-rpath,"$QT/lib"
fi
SYSROOT=${SYSROOT:-$HOME/QtSDK/Madde/sysroots/harmattan_sysroot_10.2011.34-1_slim}
EXTRAS=$AUS/imports/com/nokia/extras
if [ ! -f "$EXTRAS/libmeegoextrasplugin.so" ]; then
    mkdir -p "$EXTRAS"
    cp -r "$SYSROOT/usr/lib/qt4/imports/com/nokia/extras/." "$EXTRAS/"
    rm -f "$EXTRAS/libmeegoextrasplugin.so"
    INC="-I$QT/include"
    for m in QtCore QtGui QtDeclarative; do INC="$INC -I$QT/include/$m"; done
    "$QT/bin/moc" tools/probe/extras-ersatz.cpp -o "$AUS/extras-ersatz.moc"
    g++ -D_GLIBCXX_USE_CXX11_ABI=0 -fPIC -shared -O1 -w $INC -I"$AUS" \
        tools/probe/extras-ersatz.cpp -o "$EXTRAS/libmeegoextrasplugin.so" \
        -L"$QT/lib" -lQtDeclarative -lQtGui -lQtCore -Wl,-rpath,"$QT/lib"
fi
mkdir -p "$AUS/imports/QtMobility/location"
sed -e "s/48.1966/${PROBE_LAT:-48.2082}/; s/16.3378/${PROBE_LON:-16.3738}/" \
    tools/probe/location/PositionSource.qml > "$AUS/imports/QtMobility/location/PositionSource.qml"
cp tools/probe/location/qmldir "$AUS/imports/QtMobility/location/"
cat > "$AUS/qt.conf" <<QTCONF
[Paths]
Prefix=$KOMP
Imports=$KOMP/imports
Plugins=$QT/plugins
Libraries=$QT/lib
QTCONF
ANZEIGE=${PROBE_DISPLAY:-:7}
if ! [ -e "/tmp/.X11-unix/X${ANZEIGE#:}" ]; then
    Xvfb "$ANZEIGE" -screen 0 480x854x24 >/dev/null 2>&1 &
    sleep 2
fi
HOME="$AUS/heim" DISPLAY=$ANZEIGE M_FORCE_LOCAL_THEME=1 LD_LIBRARY_PATH="$QT/lib" \
    QML_IMPORT_PATH="$AUS/imports" \
    "$AUS/probe" "$DIENST" "$WURZEL/meego/qml/main.qml" "$@" 2>&1 \
    | grep -vE "LocalThemeDaemonClient|^\s*$|Cannot open file|Failed to get image from provider|Window.qml:110|osm-dienst: .* ok in|Wurzelzertifikate|bereit$|^netz: "
