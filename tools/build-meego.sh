#!/bin/sh
# Builds everything for the N9/N950 into build/meego/:
#
#   osm-dienst   network side (Rust, static against musl; hard-float +
#                NEON for the Cortex-A8, see tools/rust.env)
#   osmkarte     UI (Qt 4.7, QML 1, Harmattan components), MADDE GCC 4.4
#
#   tools/build-meego.sh
set -e
cd "$(dirname "$0")/.."
WURZEL=$(pwd)
mkdir -p build/meego
. tools/rust.env
[ -x "$CARGO_HOME/bin/cargo" ] && [ -d /tmp/rust/armv7l-linux-musleabihf-cross ] || { sh tools/toolchain.sh; . tools/rust.env; }
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR_ARM:-/tmp/ok-target-arm}
ZIEL=armv7-unknown-linux-musleabihf
rustup target add $ZIEL >/dev/null 2>&1 || true
cargo build --release --target $ZIEL --manifest-path dienst/Cargo.toml
cp "$CARGO_TARGET_DIR/$ZIEL/release/osm-dienst" build/meego/
echo "== osm-dienst ($(stat -c %s build/meego/osm-dienst) B)"

MADDE=${MADDE:-$HOME/QtSDK/Madde}
CXX=${CXX_HARMATTAN:-$MADDE/toolchains/arm-2009q3-67-arm-none-linux-gnueabi-x86_64-unknown-linux-gnu/arm-2009q3-67/bin/arm-none-linux-gnueabi-g++}
SYSROOT=${SYSROOT:-$MADDE/sysroots/harmattan_sysroot_10.2011.34-1_slim}
MOC=${MOC:-$HOME/QtSDK/Simulator/Qt/gcc/bin/moc}
QTINC=$SYSROOT/usr/include/qt4
INC="-I$QTINC -I$WURZEL/meego -I/tmp/ok-meego-obj"
for m in QtCore QtGui QtDBus QtDeclarative QtLocation QtMobility QtSystemInfo QtMeeGoGraphicsSystemHelper; do
    INC="$INC -I$QTINC/$m"
done
CXXFLAGS="--sysroot=$SYSROOT -O2 -Wall -DQT_NO_DEBUG -DQ_WS_MAEMO_6 $INC"
OBJ=/tmp/ok-meego-obj
mkdir -p "$OBJ"
"$MOC" -DQ_WS_MAEMO_6 $INC meego/src/Dienst.h -o "$OBJ/moc_Dienst.cpp"
"$MOC" -DQ_WS_MAEMO_6 $INC meego/src/System.h -o "$OBJ/moc_System.cpp"
"$MOC" -DQ_WS_MAEMO_6 $INC meego/main.cpp -o "$OBJ/main.moc"
OBJE=""
for q in meego/main.cpp meego/src/Dienst.cpp meego/src/System.cpp "$OBJ/moc_Dienst.cpp" "$OBJ/moc_System.cpp"; do
    o="$OBJ/$(basename "$q" .cpp).o"
    "$CXX" $CXXFLAGS -c "$q" -o "$o"
    OBJE="$OBJE $o"
done
"$CXX" --sysroot="$SYSROOT" -Wl,-O1 -Wl,--as-needed -s -o build/meego/osmkarte $OBJE \
    -L"$SYSROOT/usr/lib" -Wl,-rpath-link,"$SYSROOT/usr/lib" \
    -lQtMeeGoGraphicsSystemHelper -lQtSystemInfo -lQtLocation -lQtDeclarative -lQtDBus -lQtGui -lQtCore -lpthread
echo "== osmkarte ($(stat -c %s build/meego/osmkarte) B)"
