import QtQuick 1.1
import com.nokia.meego 1.0
import "karte.js" as K

// The route's steps as a list.
Page {
    id: seite
    property variant route: null
    property int aktuell: -1
    orientationLock: PageOrientation.Automatic
    tools: ToolBarLayout {
        ToolIcon { iconId: "toolbar-back"; onClicked: pageStack.pop() }
    }
    ListView {
        id: liste
        anchors.fill: parent
        clip: true
        model: seite.route ? seite.route.schritte : []
        header: Column {
            width: liste.width
            Item { width: 1; height: 12 }
            Text {
                x: 16; width: parent.width - 32; wrapMode: Text.WordWrap
                text: seite.route ? K.ARTEN[seite.route.art] + ": " + K.entfernung(seite.route.laenge) + " · " + K.dauer(seite.route.dauer)
                                    + (seite.route.auf !== null && seite.route.auf !== undefined ? " · ↑ " + seite.route.auf + " m ↓ " + seite.route.ab + " m" : "") : ""
                font.pixelSize: 24; font.bold: true; color: "#222"
            }
            Item { width: 1; height: 12 }
        }
        delegate: Item {
            width: liste.width
            height: Math.max(84, text.height + 24)
            Rectangle { anchors.fill: parent; color: index === seite.aktuell ? "#e3edfb" : "transparent" }
            Rectangle {
                id: kreis
                anchors { left: parent.left; leftMargin: 12; verticalCenter: parent.verticalCenter }
                width: 56; height: 56; radius: 28; color: "#1d3557"
                Pfeil {
                    anchors.centerIn: parent; width: 40; height: 40
                    ziel: modelData.pfeil === null || modelData.pfeil === undefined
                    winkel: typeof modelData.pfeil === "number" ? modelData.pfeil : 0
                }
            }
            Column {
                id: text
                anchors { left: kreis.right; leftMargin: 14; right: parent.right; rightMargin: 16; verticalCenter: parent.verticalCenter }
                Text { width: parent.width; wrapMode: Text.WordWrap; text: modelData.text; font.pixelSize: 22; color: "#222" }
                Text {
                    visible: modelData.laenge > 0
                    text: "dann " + K.entfernung(modelData.laenge)
                    font.pixelSize: 18; color: "#777"
                }
            }
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: "#20000000" }
        }
    }
    ScrollDecorator { flickableItem: liste }
    Component.onCompleted: if (aktuell > 2) liste.positionViewAtIndex(aktuell - 1, ListView.Beginning)
}
