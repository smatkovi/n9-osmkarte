import QtQuick 1.1
import "karte.js" as K

// One public transport connection in the list: times, duration, changes,
// the lines as coloured labels.
Item {
    id: zeile
    property variant v: null
    property bool gewaehlt: false
    signal geklickt
    function ersteFahrt(v) {
        if (!v) return null
        for (var i = 0; i < v.beine.length; ++i)
            if (v.beine[i].art !== "fuss") return v.beine[i]
        return null
    }
    height: spalte.height + 14

    Rectangle {
        anchors.fill: parent; radius: 6
        color: zeile.gewaehlt ? "#e3edfb" : (maus.pressed ? "#eeeeee" : "transparent")
        border.color: zeile.gewaehlt ? "#9dbcf0" : "#dddddd"
    }
    Column {
        id: spalte
        x: 10; y: 7; width: parent.width - 20
        spacing: 4
        Row {
            spacing: 8
            Text {
                text: zeile.v ? K.uhrzeit(zeile.v.abfahrt) + " – " + K.uhrzeit(zeile.v.ankunft) : ""
                font.pixelSize: 22; font.bold: true; color: "#222"
            }
            Text {
                // the first ride's delay, where it is known
                property variant erste: zeile.ersteFahrt(zeile.v)
                visible: text !== ""
                text: zeile.v && zeile.v.ausfall ? "fällt aus" : (erste && erste.echtzeit ? (K.verspaetung(erste.abfahrt, erste.abfahrt_plan) || "pünktlich") : "")
                font.pixelSize: 18; font.bold: true
                color: text === "pünktlich" ? "#1e8e3e" : "#c5221f"
                anchors.baseline: parent.children[0].baseline
            }
            Text {
                text: zeile.v ? K.dauer(zeile.v.dauer) + (zeile.v.fahrten === 0 ? " · nur zu Fuß"
                      : " · " + (zeile.v.umstiege === 0 ? "direkt" : zeile.v.umstiege + "× umsteigen")) : ""
                font.pixelSize: 18; color: "#555"
                anchors.baseline: parent.children[0].baseline
            }
        }
        Flow {
            width: parent.width
            spacing: 6
            Repeater {
                model: zeile.v ? zeile.v.beine : []
                Item {
                    visible: modelData.art !== "fuss" || modelData.laenge >= 150
                    width: visible ? (modelData.art === "fuss" ? fussText.width : chip.width) : 0
                    height: 27
                    LinienChip { id: chip; visible: modelData.art !== "fuss"; bein: modelData }
                    Text {
                        id: fussText
                        visible: modelData.art === "fuss"
                        anchors.verticalCenter: parent.verticalCenter
                        text: "zu Fuß " + K.dauer(modelData.ankunft - modelData.abfahrt)
                        font.pixelSize: 16; color: "#777"
                    }
                }
            }
        }
        Text {
            width: parent.width; elide: Text.ElideRight
            visible: text !== ""
            property variant b: zeile.ersteFahrt(zeile.v)
            text: b ? "ab " + b.von.name + (b.von.gleis ? " (" + b.von.gleis + ")" : "") : ""
            font.pixelSize: 16; color: "#777"
        }
    }
    MouseArea { id: maus; anchors.fill: parent; onClicked: zeile.geklickt() }
}
