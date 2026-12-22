import QtQuick 1.1
import com.nokia.meego 1.0
import "karte.js" as K

// A public transport connection leg by leg: where to get on, which line in
// which direction, how many stops, where to get off; walking in between.
Page {
    id: seite
    property variant route: null
    orientationLock: PageOrientation.Automatic
    tools: ToolBarLayout {
        ToolIcon { iconId: "toolbar-back"; onClicked: pageStack.pop() }
    }
    ListView {
        id: liste
        anchors.fill: parent
        clip: true
        model: seite.route ? seite.route.beine : []
        header: Column {
            width: liste.width
            Item { width: 1; height: 12 }
            Text {
                x: 16; width: parent.width - 32; wrapMode: Text.WordWrap
                text: seite.route ? K.uhrzeit(seite.route.abfahrt) + " – " + K.uhrzeit(seite.route.ankunft) + " · " + K.dauer(seite.route.dauer)
                                    + " · " + (seite.route.umstiege === 0 ? "direkt" : seite.route.umstiege + "× umsteigen") : ""
                font.pixelSize: 24; font.bold: true; color: "#222"
            }
            Text {
                x: 16; width: parent.width - 32
                visible: !!seite.route && seite.route.fuss > 0
                text: seite.route ? K.entfernung(seite.route.fuss) + " zu Fuß" : ""
                font.pixelSize: 18; color: "#666"
            }
            Item { width: 1; height: 8 }
        }
        delegate: Item {
            id: bein
            property bool fuss: modelData.art === "fuss"
            property bool offen: false
            width: liste.width
            height: block.height + 16

            // the coloured bar on the left, grey dots for walking
            Rectangle {
                x: 86; y: 8; width: bein.fuss ? 4 : 8; height: parent.height - 16
                anchors.horizontalCenter: undefined
                color: bein.fuss ? "#bbbbbb" : K.oevFarbe(modelData)
                radius: 3
            }
            Column {
                id: block
                x: 0; y: 8; width: parent.width
                spacing: 6
                // getting on (or starting to walk)
                Row {
                    visible: !bein.fuss
                    spacing: 0
                    Column {
                        width: 78; x: 4
                        Text { width: 74; horizontalAlignment: Text.AlignRight; text: K.uhrzeit(modelData.abfahrt); font.pixelSize: 22; font.bold: true; color: modelData.ausfall ? "#c5221f" : "#222" }
                        Text {
                            width: 74; horizontalAlignment: Text.AlignRight
                            visible: modelData.echtzeit && text !== ""
                            text: K.verspaetung(modelData.abfahrt, modelData.abfahrt_plan)
                            font.pixelSize: 16; color: "#c5221f"
                        }
                    }
                    Item { width: 24; height: 1 }
                    Text {
                        width: liste.width - 126; wrapMode: Text.WordWrap
                        text: modelData.von.name + (modelData.von.gleis ? "  · Gleis/Steig " + modelData.von.gleis : "")
                        font.pixelSize: 22; font.bold: true; color: "#222"
                    }
                }
                Row {
                    x: 106; spacing: 8
                    visible: !bein.fuss
                    LinienChip { bein: modelData; schrift: 18 }
                    Text {
                        width: liste.width - 106 - 16 - 80; wrapMode: Text.WordWrap
                        text: (modelData.richtung ? "Richtung " + modelData.richtung : modelData.name)
                              + (modelData.ausfall ? " – fällt aus" : "")
                        font.pixelSize: 19; color: modelData.ausfall ? "#c5221f" : "#333"
                    }
                }
                Text {
                    x: 106; width: liste.width - 122; wrapMode: Text.WordWrap
                    visible: !bein.fuss
                    text: (modelData.halte.length + 1) + (modelData.halte.length === 0 ? " Station" : " Stationen") + " · "
                          + K.dauer(modelData.ankunft - modelData.abfahrt)
                          + (modelData.halte.length > 0 ? (bein.offen ? "  ▴" : "  ▾") : "")
                          + (modelData.betreiber ? " · " + modelData.betreiber : "")
                    font.pixelSize: 17; color: "#666"
                    MouseArea { anchors.fill: parent; enabled: modelData.halte.length > 0; onClicked: bein.offen = !bein.offen }
                }
                Column {
                    x: 106
                    visible: bein.offen
                    Repeater {
                        model: bein.offen ? modelData.halte : []
                        Text { text: "· " + modelData; font.pixelSize: 17; color: "#555" }
                    }
                }
                Row {
                    visible: !bein.fuss
                    Column {
                        width: 78
                        Text { width: 74; horizontalAlignment: Text.AlignRight; text: K.uhrzeit(modelData.ankunft); font.pixelSize: 22; font.bold: true; color: "#222" }
                        Text {
                            width: 74; horizontalAlignment: Text.AlignRight
                            visible: modelData.echtzeit && text !== ""
                            text: K.verspaetung(modelData.ankunft, modelData.ankunft_plan)
                            font.pixelSize: 16; color: "#c5221f"
                        }
                    }
                    Item { width: 24; height: 1 }
                    Text {
                        width: liste.width - 126; wrapMode: Text.WordWrap
                        text: modelData.nach.name + (modelData.nach.gleis ? "  · Gleis/Steig " + modelData.nach.gleis : "")
                        font.pixelSize: 20; color: "#222"
                    }
                }
                // walking
                Text {
                    visible: bein.fuss
                    x: 106; width: liste.width - 122; wrapMode: Text.WordWrap
                    text: "Zu Fuß " + K.entfernung(modelData.laenge) + " · " + K.dauer(modelData.ankunft - modelData.abfahrt)
                          + (index === liste.count - 1 ? " zum Ziel" : " nach " + modelData.nach.name)
                    font.pixelSize: 19; color: "#555"
                }
            }
        }
    }
    ScrollDecorator { flickableItem: liste }
}
