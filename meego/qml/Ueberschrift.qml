import QtQuick 1.1

Item {
    property alias text: t.text
    width: parent.width; height: 44
    Rectangle { anchors.verticalCenter: parent.verticalCenter; width: parent.width; height: 1; color: "#30000000" }
    Rectangle {
        anchors { right: parent.right; verticalCenter: parent.verticalCenter }
        width: t.width + 16; height: t.height; color: "white"
        Text { id: t; anchors.centerIn: parent; font.pixelSize: 20; font.bold: true; color: "#777" }
    }
}
