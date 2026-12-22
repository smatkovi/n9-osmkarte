import QtQuick 1.1
import "karte.js" as K

// A line as a small coloured label: "U4", "Bus 13A", "Lila".
Rectangle {
    property variant bein: null
    property int schrift: 17
    width: t.width + 12; height: schrift + 10; radius: 4
    color: bein ? K.oevFarbe(bein) : "#555"
    Text {
        id: t
        anchors.centerIn: parent
        text: bein ? (bein.linie ? bein.linie : bein.name) : ""
        font.pixelSize: parent.schrift; font.bold: true
        color: bein && bein.textfarbe ? bein.textfarbe : "white"
    }
}
