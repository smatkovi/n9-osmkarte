import QtQuick 1.1
import com.nokia.meego 1.0
import "karte.js" as K

// Search for a place; without text: favourites and recent places.
Page {
    id: seite
    property string zweck: "ziel"       // ziel (show the place) | start | nach (route destination)
    property variant kartenSeite: null
    property variant treffer: []
    property bool laedt: false
    property string fehler: ""
    property int letzteAnfrage: 0
    orientationLock: PageOrientation.Automatic

    tools: ToolBarLayout {
        ToolIcon { iconId: "toolbar-back"; onClicked: pageStack.pop() }
    }

    function suchen() {
        var t = feld.text.replace(/^\s+|\s+$/g, "")
        if (t.length < 2) { treffer = []; fehler = ""; return }
        var w = { text: t, dienst: fenster.einst.suchdienst || "photon" }
        if (fenster.standortDa) { w.lat = fenster.standortLat; w.lon = fenster.standortLon }
        else if (kartenSeite) { w.lat = kartenSeite.kartenMitte().lat; w.lon = kartenSeite.kartenMitte().lon }
        laedt = true
        var nr = ++letzteAnfrage
        fenster.frage("suche", w, function (ok, r) {
            if (nr !== seite.letzteAnfrage) return
            laedt = false
            if (!ok) { fehler = r; treffer = []; return }
            fehler = r.length === 0 ? "Nichts gefunden" : ""
            treffer = r
        })
    }

    function waehlen(o) {
        if (kartenSeite) kartenSeite.ortZeigen(o, zweck)
        pageStack.pop()
    }

    Timer {
        id: tippPause
        interval: fenster.einst.suchdienst === "nominatim" ? 1200 : 600
        onTriggered: seite.suchen()
    }

    Rectangle {
        id: kopf
        anchors { top: parent.top; left: parent.left; right: parent.right }
        height: 84
        color: "#f0f0f0"
        TextField {
            id: feld
            anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: 12 }
            placeholderText: seite.zweck === "start" ? "Start suchen …" : (seite.zweck === "nach" ? "Ziel suchen …" : "Ort, Adresse, Lokal …")
            inputMethodHints: Qt.ImhNoPredictiveText
            onTextChanged: tippPause.restart()
            Keys.onReturnPressed: { tippPause.stop(); seite.suchen(); feld.platformCloseSoftwareInputPanel() }
        }
    }

    ListView {
        id: liste
        anchors { top: kopf.bottom; left: parent.left; right: parent.right; bottom: parent.bottom }
        clip: true
        model: feld.text.length >= 2 ? seite.treffer : (seite.kartenSeite ? seite.kartenSeite.zuletzt : [])
        header: Column {
            width: liste.width
            Item {
                visible: seite.zweck === "start" && feld.text.length < 2
                width: parent.width; height: visible ? 80 : 0
                Text {
                    anchors { left: parent.left; leftMargin: 16; verticalCenter: parent.verticalCenter }
                    text: "◎ Mein Standort"; font.pixelSize: 26; color: "#1a73e8"
                }
                MouseArea {
                    anchors.fill: parent
                    onClicked: { if (seite.kartenSeite) { seite.kartenSeite.start = null; seite.kartenSeite.planen() } pageStack.pop() }
                }
            }
            Text {
                visible: text !== ""
                width: parent.width; wrapMode: Text.WordWrap
                text: seite.laedt ? "Suche …" : seite.fehler
                font.pixelSize: 20; color: "#888"
                height: visible ? paintedHeight + 20 : 0
                verticalAlignment: Text.AlignVCenter
                x: 16
            }
            Text {
                visible: feld.text.length < 2 && liste.count > 0
                text: "Favoriten und zuletzt gesucht"
                font.pixelSize: 18; color: "#888"
                x: 16; height: visible ? 40 : 0
                verticalAlignment: Text.AlignVCenter
            }
        }
        delegate: Item {
            width: liste.width
            height: Math.max(80, spalte.height + 20)
            Rectangle { anchors.fill: parent; color: maus.pressed ? "#e0e0e0" : "transparent" }
            Column {
                id: spalte
                anchors { left: parent.left; leftMargin: 16; right: abstand.left; rightMargin: 8; verticalCenter: parent.verticalCenter }
                Text {
                    width: parent.width; elide: Text.ElideRight
                    text: (modelData.fav ? "★ " : "") + modelData.name
                    font.pixelSize: 24; color: "#222"
                }
                Text {
                    width: parent.width; elide: Text.ElideRight
                    visible: text !== ""
                    text: [modelData.art, modelData.zusatz].filter(function (x) { return x }).join(" · ")
                    font.pixelSize: 18; color: "#777"
                }
            }
            Text {
                id: abstand
                anchors { right: parent.right; rightMargin: 16; verticalCenter: parent.verticalCenter }
                text: fenster.standortDa ? K.entfernung(K.meter(fenster.standortLat, fenster.standortLon, modelData.lat, modelData.lon)) : ""
                font.pixelSize: 18; color: "#777"
            }
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: "#20000000" }
            MouseArea { id: maus; anchors.fill: parent; onClicked: seite.waehlen(modelData) }
        }
    }
    ScrollDecorator { flickableItem: liste }

    Component.onCompleted: feld.forceActiveFocus()
}
