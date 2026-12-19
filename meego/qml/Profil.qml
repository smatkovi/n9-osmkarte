import QtQuick 1.1

// Elevation profile as bars; lowest and highest point written beside it.
Item {
    id: profil
    property variant werte: []
    property real tief: rechnen(true)
    property real hoch: rechnen(false)
    height: 70

    function rechnen(min) {
        var w = werte
        if (!w || w.length === 0) return 0
        var x = w[0]
        for (var i = 1; i < w.length; ++i)
            x = min ? Math.min(x, w[i]) : Math.max(x, w[i])
        return x
    }

    Row {
        id: balken
        anchors { left: parent.left; right: beschriftung.left; rightMargin: 8; bottom: parent.bottom }
        height: parent.height
        Repeater {
            model: profil.werte
            Rectangle {
                width: balken.width / Math.max(1, profil.werte.length)
                height: modelData === undefined ? 0 : 6 + (profil.height - 6) * (profil.hoch > profil.tief
                        ? (modelData - profil.tief) / (profil.hoch - profil.tief) : 0.5)
                anchors.bottom: parent.bottom
                color: "#8fb7e8"
            }
        }
    }
    Column {
        id: beschriftung
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: 70
        Text { text: Math.round(profil.hoch) + " m"; font.pixelSize: 16; color: "#555" }
        Item { width: 1; height: profil.height - 40 }
        Text { text: Math.round(profil.tief) + " m"; font.pixelSize: 16; color: "#555" }
    }
}
