import QtQuick 1.1
import com.nokia.meego 1.0
import "karte.js" as K

// The next departures at a stop (the one nearest to the chosen place).
Page {
    id: seite
    property variant ort: null
    property variant tafel: null
    property bool laedt: false
    property string fehler: ""
    orientationLock: PageOrientation.Automatic
    tools: ToolBarLayout {
        ToolIcon { iconId: "toolbar-back"; onClicked: pageStack.pop() }
        ToolIcon { iconId: "toolbar-refresh"; enabled: !seite.laedt; onClicked: seite.laden() }
    }
    function laden() {
        if (!ort) return
        laedt = true
        fehler = ""
        fenster.frage("abfahrten", { lat: ort.lat, lon: ort.lon, name: ort.name, versatz: -new Date().getTimezoneOffset() * 60 }, function (ok, r) {
            laedt = false
            if (ok) tafel = r
            else fehler = r
        })
    }
    Component.onCompleted: laden()

    ListView {
        id: liste
        anchors.fill: parent
        clip: true
        model: seite.tafel ? seite.tafel.abfahrten : []
        header: Column {
            width: liste.width
            Item { width: 1; height: 12 }
            Text {
                x: 16; width: parent.width - 32; wrapMode: Text.WordWrap
                text: seite.tafel ? seite.tafel.halt : (seite.ort ? seite.ort.name : "")
                font.pixelSize: 28; font.bold: true; color: "#222"
            }
            Text {
                x: 16; text: "Abfahrten"; font.pixelSize: 18; color: "#666"
            }
            BusyIndicator { x: 16; visible: seite.laedt; running: visible }
            Text {
                x: 16; width: parent.width - 32; wrapMode: Text.WordWrap
                visible: seite.fehler !== ""
                text: seite.fehler; font.pixelSize: 20; color: "#c5221f"
            }
            Item { width: 1; height: 8 }
        }
        delegate: Item {
            width: liste.width
            height: 66
            Column {
                x: 12; width: 76
                anchors.verticalCenter: parent.verticalCenter
                Text { text: K.uhrzeit(modelData.zeit); font.pixelSize: 22; font.bold: true; color: modelData.ausfall ? "#c5221f" : "#222" }
                Text {
                    visible: modelData.echtzeit && text !== ""
                    text: K.verspaetung(modelData.zeit, modelData.plan)
                    font.pixelSize: 15; color: "#c5221f"
                }
            }
            LinienChip {
                id: chip
                x: 92; anchors.verticalCenter: parent.verticalCenter
                bein: modelData
            }
            Text {
                anchors { left: chip.right; leftMargin: 10; right: gleis.left; rightMargin: 8; verticalCenter: parent.verticalCenter }
                elide: Text.ElideRight
                text: (modelData.richtung || modelData.name) + (modelData.ausfall ? " – fällt aus" : "")
                font.pixelSize: 20; color: "#222"
            }
            Text {
                id: gleis
                anchors { right: parent.right; rightMargin: 14; verticalCenter: parent.verticalCenter }
                text: modelData.gleis; font.pixelSize: 18; color: "#666"
            }
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: "#20000000" }
        }
    }
    ScrollDecorator { flickableItem: liste }
}
