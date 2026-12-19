import QtQuick 1.1
import com.nokia.meego 1.0

Item {
    property alias text: t.text
    property alias unten: u.text
    property bool checked: false
    signal umgeschaltet(bool an)
    onCheckedChanged: sw.checked = checked
    width: parent.width; height: Math.max(sw.height, spalte.height) + 8
    Column {
        id: spalte
        anchors { left: parent.left; right: sw.left; rightMargin: 10; verticalCenter: parent.verticalCenter }
        Text { id: t; width: parent.width; font.pixelSize: 24; color: "#222"; wrapMode: Text.WordWrap }
        Text { id: u; width: parent.width; font.pixelSize: 16; color: "#888"; wrapMode: Text.WordWrap; visible: text !== "" }
    }
    Switch {
        id: sw
        anchors { right: parent.right; verticalCenter: parent.verticalCenter }
        checked: parent.checked
        onCheckedChanged: if (checked !== parent.checked) parent.umgeschaltet(checked)
    }
}
