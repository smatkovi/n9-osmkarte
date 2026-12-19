import QtQuick 1.1

// Turn arrow: points up for straight on and turns by `winkel` (degrees,
// 90 right, -90 left, 180 turn round). ziel: a target instead of an arrow.
Item {
    id: pfeil
    property real winkel: 0
    property bool ziel: false
    property color farbe: "white"
    width: 64
    height: 64

    Item {
        anchors.fill: parent
        visible: !pfeil.ziel
        rotation: pfeil.winkel
        smooth: true
        Rectangle {          // shaft
            width: parent.width * 0.18
            height: parent.height * 0.8
            anchors.horizontalCenter: parent.horizontalCenter
            y: parent.height * 0.12
            color: pfeil.farbe
            radius: 2
            smooth: true
        }
        Rectangle {          // head, left half
            width: parent.width * 0.48; height: parent.width * 0.18
            x: parent.width * 0.5 - width + height * 0.35; y: parent.height * 0.08
            transformOrigin: Item.Right
            rotation: -45
            color: pfeil.farbe; radius: 2; smooth: true
        }
        Rectangle {          // head, right half
            width: parent.width * 0.48; height: parent.width * 0.18
            x: parent.width * 0.5 - height * 0.35; y: parent.height * 0.08
            transformOrigin: Item.Left
            rotation: 45
            color: pfeil.farbe; radius: 2; smooth: true
        }
    }
    Rectangle {
        visible: pfeil.ziel
        anchors.centerIn: parent
        width: parent.width * 0.8; height: width; radius: width / 2
        color: "transparent"; border.width: parent.width * 0.12; border.color: pfeil.farbe
        Rectangle {
            anchors.centerIn: parent
            width: parent.width * 0.35; height: width; radius: width / 2
            color: pfeil.farbe
        }
    }
}
