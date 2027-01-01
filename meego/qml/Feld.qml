import QtQuick 1.1

// A number over its unit, for the dashboard of the driving view.
Item {
    id: feld
    property string wert: ""
    property string einheit: ""
    property bool quer: false
    Column {
        anchors.verticalCenter: parent.verticalCenter
        x: feld.quer ? 15 : 0
        width: parent.width - x
        Text {
            width: parent.width
            horizontalAlignment: feld.quer ? Text.AlignLeft : Text.AlignHCenter
            text: feld.wert; color: "#F5F5F5"; font.pixelSize: feld.quer ? 46 : 52
        }
        Text {
            width: parent.width
            horizontalAlignment: feld.quer ? Text.AlignLeft : Text.AlignHCenter
            text: feld.einheit; color: "#9C9C9C"; font.pixelSize: 24
            style: Text.Raised
        }
    }
}
