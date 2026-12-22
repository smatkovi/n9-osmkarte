import QtQuick 1.1
import com.nokia.meego 1.0

// Timetables for an offline area: the feeds serving it (found through
// Transitous), with their size; the chosen ones are downloaded and cut down
// to the area, so connections and departures work without network.
Page {
    id: seite
    property variant gebiet: null
    property variant quellen: []
    property variant gewaehlt: ({})
    property bool laedt: false
    property string fehler: ""
    property int wahlNr: 0          // counter: a variant map does not signal its changes
    orientationLock: PageOrientation.Automatic
    tools: ToolBarLayout {
        ToolIcon { iconId: "toolbar-back"; onClicked: pageStack.pop() }
    }

    function mb(b) { return b > 0 ? (b / 1048576).toFixed(b < 10485760 ? 1 : 0) + " MB" : "Größe unbekannt" }
    function summe() {
        var s = 0
        for (var i = 0; i < quellen.length; ++i)
            if (gewaehlt[quellen[i].tag]) s += quellen[i].bytes
        return s
    }
    function brauchtSchluessel() {
        for (var i = 0; i < quellen.length; ++i)
            if (gewaehlt[quellen[i].tag] && quellen[i].schluessel) return true
        return false
    }
    function umschalten(tag) {
        var g = gewaehlt
        g[tag] = !g[tag]
        gewaehlt = g
        wahlNr++
    }
    function laden() {
        var l = []
        for (var i = 0; i < quellen.length; ++i)
            if (gewaehlt[quellen[i].tag]) l.push(quellen[i])
        fenster.frage("fahrplan_laden", { id: gebiet.id, quellen: l, schluessel: schluessel.text }, function (ok, r) {
            if (!ok) { seite.fehler = r; return }
            if (schluessel.text) fenster.einstSetzen("trafiklab", schluessel.text)
            pageStack.pop()
        })
    }
    Component.onCompleted: {
        laedt = true
        fenster.frage("fahrplan_quellen", { id: gebiet.id }, function (ok, r) {
            laedt = false
            if (!ok) { fehler = r; return }
            var g = {}
            for (var i = 0; i < r.length; ++i)
                if (r[i].vorschlag) g[r[i].tag] = true
            gewaehlt = g
            quellen = r
            wahlNr++
        })
    }

    Flickable {
        id: flick
        anchors.fill: parent
        contentHeight: spalte.height + 40
        Column {
            id: spalte
            x: 16; y: 16; width: parent.width - 32
            spacing: 12
            Text { text: "Fahrplan"; font.pixelSize: 36; color: "#222" }
            Text {
                width: parent.width; wrapMode: Text.WordWrap
                text: seite.gebiet ? seite.gebiet.name : ""; font.pixelSize: 24; color: "#555"
            }
            BusyIndicator { visible: seite.laedt; running: visible }
            Text {
                visible: seite.fehler !== ""
                width: parent.width; wrapMode: Text.WordWrap
                text: seite.fehler; font.pixelSize: 20; color: "#c5221f"
            }
            Text {
                visible: !seite.laedt && seite.quellen.length === 0 && seite.fehler === ""
                width: parent.width; wrapMode: Text.WordWrap
                text: "Für dieses Gebiet kennt Transitous keine Fahrpläne zum Herunterladen."
                font.pixelSize: 20; color: "#555"
            }
            Repeater {
                model: seite.quellen
                Item {
                    width: spalte.width
                    height: Math.max(64, zeile.height + 16)
                    property bool an: seite.wahlNr >= 0 && !!seite.gewaehlt[modelData.tag]
                    Rectangle { anchors.fill: parent; radius: 6; color: parent.an ? "#e3edfb" : "transparent"; border.color: "#dddddd" }
                    Column {
                        id: zeile
                        x: 12; y: 8; width: parent.width - 24
                        Text {
                            width: parent.width; wrapMode: Text.WrapAnywhere
                            text: (parent.parent.an ? "☑ " : "☐ ") + modelData.name
                            font.pixelSize: 22; font.bold: true; color: "#222"
                        }
                        Text {
                            width: parent.width; wrapMode: Text.WordWrap
                            text: seite.mb(modelData.bytes) + " Download · " + modelData.halte + " Haltestellen hier ("
                                  + modelData.anteil + " %)" + (modelData.schluessel ? " · braucht einen Trafiklab-Schlüssel" : "")
                            font.pixelSize: 17; color: "#666"
                        }
                    }
                    MouseArea { anchors.fill: parent; onClicked: seite.umschalten(modelData.tag) }
                }
            }
            Column {
                width: parent.width
                spacing: 6
                visible: seite.wahlNr >= 0 && seite.brauchtSchluessel()
                Text {
                    width: parent.width; wrapMode: Text.WordWrap
                    text: "Schwedens Fahrpläne (Trafiklab, „GTFS Sverige 2“) gibt es nur mit einem kostenlosen Schlüssel: "
                          + "auf trafiklab.se registrieren, ein Projekt anlegen, den Schlüssel für GTFS Sverige 2 hier eintragen."
                    font.pixelSize: 17; color: "#555"
                }
                TextField {
                    id: schluessel
                    width: parent.width
                    placeholderText: "Trafiklab-Schlüssel"
                    text: fenster.einst.trafiklab || ""
                    inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
                }
            }
            Text {
                width: parent.width; wrapMode: Text.WordWrap
                visible: seite.quellen.length > 0
                text: "Zusammen " + seite.mb(seite.wahlNr >= 0 ? seite.summe() : 0) + " Download (am besten im WLAN). "
                      + "Gespeichert wird nur, was im Gebiet fährt, für die nächsten 8 Wochen – danach neu laden. "
                      + "Das Einlesen großer Fahrpläne dauert am Telefon einige Minuten; die App darf dabei im Hintergrund sein."
                font.pixelSize: 17; color: "#555"
            }
            Button {
                text: "Laden"; width: 220
                enabled: seite.wahlNr >= 0 && seite.summe() >= 0 && seite.quellen.length > 0 && !seite.laedt
                onClicked: seite.laden()
            }
        }
    }
    ScrollDecorator { flickableItem: flick }
}
