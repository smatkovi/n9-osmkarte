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
    property variant rubriken: []
    property bool alleRubriken: false
    // the results of a category ("Supermärkte"), for the header and the map
    property string rubrikTitel: treffer.length > 0 && treffer[0].rubrik ? treffer[0].rubrik : ""
    property int rubrikZahl: rubrikZaehlen(treffer)
    function rubrikZaehlen(l) {
        var n = 0
        for (var i = 0; i < l.length; ++i) if (l[i].rubrik) ++n
        return n
    }
    orientationLock: PageOrientation.Automatic

    tools: ToolBarLayout {
        ToolIcon { iconId: "toolbar-back"; onClicked: pageStack.pop() }
    }

    function suchen() {
        var t = feld.text.replace(/^\s+|\s+$/g, "")
        if (t.length < 2) { treffer = []; fehler = ""; return }
        var w = { text: t, dienst: fenster.einst.suchdienst || "photon", server: fenster.einst.overpass || "auto" }
        var d = new Date()
        w.wochentag = d.getDay(); w.minute = d.getHours() * 60 + d.getMinutes()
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

    function rubrikTreffer() {
        var l = []
        for (var i = 0; i < treffer.length; ++i) if (treffer[i].rubrik) l.push(treffer[i])
        return l
    }

    function waehlen(o) {
        // one of a category: the others stay on the map around it
        if (kartenSeite && o.rubrik && zweck === "ziel") kartenSeite.trefferZeigen(rubrikTreffer(), rubrikTitel, false)
        if (kartenSeite) kartenSeite.ortZeigen(o, zweck)
        pageStack.pop()
    }

    function rubrikWaehlen(r) {
        feld.text = r.name
        tippPause.stop()
        suchen()
        feld.platformCloseSoftwareInputPanel()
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
            placeholderText: seite.zweck === "start" ? "Start suchen …" : (seite.zweck === "nach" ? "Ziel suchen …" : "Ort, Adresse oder z. B. Supermarkt")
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
            // categories: tap one, or type its name ("Supermarkt", "WC offen")
            Item {
                visible: feld.text.length < 2 && seite.rubriken.length > 0
                width: parent.width; height: visible ? rubrikFluss.height + 56 : 0
                Text {
                    x: 16; y: 10
                    text: "Rubriken in der Nähe"
                    font.pixelSize: 18; color: "#888"
                }
                Flow {
                    id: rubrikFluss
                    x: 12; y: 44
                    width: parent.width - 24
                    spacing: 8
                    Repeater {
                        model: seite.rubriken
                        Rectangle {
                            visible: modelData.haupt || seite.alleRubriken
                            width: visible ? chipText.paintedWidth + 28 : 0
                            height: visible ? 52 : 0
                            radius: 26
                            color: chipMaus.pressed ? Qt.darker(K.gruppenFarbe(modelData.gruppe), 1.3) : K.gruppenFarbe(modelData.gruppe)
                            Text {
                                id: chipText
                                anchors.centerIn: parent
                                text: modelData.name
                                font.pixelSize: 20; color: "white"
                            }
                            MouseArea { id: chipMaus; anchors.fill: parent; onClicked: seite.rubrikWaehlen(modelData) }
                        }
                    }
                    Rectangle {
                        width: mehrText.paintedWidth + 28; height: 52; radius: 26
                        color: mehrMaus.pressed ? "#d0d0d0" : "#e8e8e8"
                        Text {
                            id: mehrText
                            anchors.centerIn: parent
                            text: seite.alleRubriken ? "Weniger" : "Alle Rubriken …"
                            font.pixelSize: 20; color: "#333"
                        }
                        MouseArea { id: mehrMaus; anchors.fill: parent; onClicked: { seite.alleRubriken = !seite.alleRubriken; if (!seite.alleRubriken) liste.positionViewAtBeginning() } }
                    }
                }
            }
            // a category's results: how many, and all of them on the map
            Item {
                visible: feld.text.length >= 2 && seite.rubrikTitel !== "" && !seite.laedt
                width: parent.width; height: visible ? 76 : 0
                Text {
                    anchors { left: parent.left; leftMargin: 16; right: kartenKnopf.left; rightMargin: 8; verticalCenter: parent.verticalCenter }
                    elide: Text.ElideRight
                    text: seite.rubrikTitel + " · " + seite.rubrikZahl
                    font.pixelSize: 20; font.bold: true; color: "#444"
                }
                Button {
                    id: kartenKnopf
                    visible: seite.zweck === "ziel"
                    anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter }
                    width: 150
                    text: "Karte"
                    onClicked: {
                        if (seite.kartenSeite) seite.kartenSeite.trefferZeigen(seite.rubrikTreffer(), seite.rubrikTitel, true)
                        pageStack.pop()
                    }
                }
            }
            Text {
                visible: feld.text.length >= 2 && seite.rubrikTitel !== "" && !seite.laedt && text !== ""
                x: 16; width: parent.width - 32; wrapMode: Text.WordWrap
                height: visible ? paintedHeight + 10 : 0
                text: seite.treffer.length > 0 && seite.treffer[0].gespeichert ? "Ohne Netz: aus den gespeicherten Orten"
                      : (seite.treffer.length > 0 && seite.treffer[0].ohne_zeiten ? "Öffnungszeiten beim Antippen (Overpass gerade belegt)" : "")
                font.pixelSize: 16; color: "#999"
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
                Text {
                    visible: modelData.offen === true || modelData.offen === false
                    text: modelData.offen === true ? "geöffnet" : "geschlossen"
                    font.pixelSize: 17; color: modelData.offen === true ? "#1e8e3e" : "#c5221f"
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

    Component.onCompleted: {
        feld.forceActiveFocus()
        fenster.frage("rubriken", {}, function (ok, l) {
            if (!ok) return
            seite.rubriken = l
            liste.positionViewAtBeginning()   // the header grew
        })
    }
}
