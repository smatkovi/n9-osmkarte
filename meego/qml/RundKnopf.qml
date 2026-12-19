import QtQuick 1.1

// Round button over the map.
Rectangle {
    id: knopf
    property alias text: beschriftung.text
    property bool aktiv: false
    signal geklickt
    width: 64; height: 64; radius: 32
    color: maus.pressed ? "#d0d0d0" : (aktiv ? "#1a73e8" : "#f2ffffff")
    border.width: 1; border.color: "#80000000"
    smooth: true
    Text {
        id: beschriftung
        anchors.centerIn: parent
        font.pixelSize: 34; font.bold: true
        color: knopf.aktiv ? "white" : "#333333"
    }
    MouseArea { id: maus; anchors.fill: parent; onClicked: knopf.geklickt() }
}
