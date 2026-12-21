import QtQuick 1.1
import "karte.js" as K

// A tappable "Von: …" / "Nach: …" line in the route panel, with the
// marker's symbol in front and an arrow behind.
Item {
    id: zeile
    property alias text: beschriftung.text
    property string punkt: "start"      // start | ziel
    property bool leer: false
    signal geklickt
    height: 56
    Rectangle { anchors.fill: parent; radius: 6; color: maus.pressed ? "#e0e0e0" : "#ffffff"; border.width: 1; border.color: "#25000000" }
    Rectangle {
        id: zeichen
        anchors { left: parent.left; leftMargin: 14; verticalCenter: parent.verticalCenter }
        width: 18; height: 18; radius: 9
        color: zeile.punkt === "start" ? "white" : K.ROT
        border.width: zeile.punkt === "start" ? 4 : 0
        border.color: K.GRUEN
        smooth: true
    }
    Text {
        id: beschriftung
        anchors { left: zeichen.right; leftMargin: 12; right: pfeil.left; rightMargin: 8; verticalCenter: parent.verticalCenter }
        elide: Text.ElideRight
        font.pixelSize: 22
        color: zeile.leer ? "#1a73e8" : "#333"
    }
    Text {
        id: pfeil
        anchors { right: parent.right; rightMargin: 14; verticalCenter: parent.verticalCenter }
        text: "›"; font.pixelSize: 32; color: "#999"
    }
    MouseArea { id: maus; anchors.fill: parent; onClicked: zeile.geklickt() }
}
