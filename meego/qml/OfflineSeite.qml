import QtQuick 1.1
import com.nokia.meego 1.0

// Offline areas: load a city or the visible map (tiles up to zoom 16,
// places with opening hours, names for searching without network), see
// the download, continue, update or delete areas. Kept until deleted here.
Page {
    id: seite
    function einheit(schritt) {
        return schritt === "Orte" ? " Abschnitten" : (schritt === "Wege" ? " Wegezellen" : (schritt === "Fahrplan" ? "" : " Kacheln"))
    }
    orientationLock: PageOrientation.Automatic
    property variant vorschlag: null    // {name, s, w, n, o}: the area to load
    property variant schaetzung: null   // {kacheln, zmax, mb}
    property string schaetzFehler: ""
    property variant stand: ({ laeuft: false, gebiete: [] })
    property string meldung: ""
    property int schaetzNr: 0           // only the latest estimate counts

    tools: ToolBarLayout {
        ToolIcon { iconId: "toolbar-back"; onClicked: pageStack.pop() }
    }

    function mb(b) { return (b / 1048576).toFixed(b < 10485760 ? 1 : 0).replace(".", ",") + " MB" }
    function datum(s) { return s > 0 ? Qt.formatDate(new Date(s * 1000), "d.M.yyyy") : "" }

    function standHolen() {
        fenster.frage("offline_stand", {}, function (ok, s) { if (ok) seite.stand = s })
    }

    function schaetzen() {
        schaetzung = null
        schaetzFehler = ""
        var nr = ++schaetzNr
        if (!vorschlag) return
        var v = vorschlag
        fenster.frage("offline_schaetzen", { s: v.s, w: v.w, n: v.n, o: v.o, ebene: fenster.einst.ebene || "osm" },
                      function (ok, r) {
            if (nr !== seite.schaetzNr) return
            if (ok) schaetzung = r
            else schaetzFehler = r
        })
    }

    function ausschnitt() {
        var r = kartenSeite.sichtbar()
        vorschlag = { name: "Kartenausschnitt", s: r.s, w: r.w, n: r.n, o: r.o }
        name.text = "Kartenausschnitt"
        var lat = (r.s + r.n) / 2, lon = (r.w + r.o) / 2
        fenster.frage("umkehr", { lat: lat, lon: lon }, function (ok, a) {
            if (ok && a.stadt && name.text === "Kartenausschnitt") name.text = a.stadt
        })
    }

    function laden(g) {
        meldung = ""
        fenster.frage("offline_laden", g, function (ok, r) {
            if (!ok) meldung = r
            else vorschlag = null
            standHolen()
        })
    }

    onVorschlagChanged: { schaetzen(); if (vorschlag) name.text = vorschlag.name }
    Component.onCompleted: { standHolen(); if (vorschlag) { name.text = vorschlag.name; if (!schaetzung) schaetzen() } }

    Timer {
        interval: 1000; repeat: true
        running: seite.stand.laeuft === true && platformWindow.active
        onTriggered: seite.standHolen()
    }

    Flickable {
        id: flick
        anchors.fill: parent
        contentHeight: spalte.height + 40
        clip: true
        Column {
            id: spalte
            x: 16; width: parent.width - 32
            spacing: 14

            Text { text: "Offline-Gebiete"; font.pixelSize: 36; height: 80; verticalAlignment: Text.AlignVCenter; color: "#222" }

            // ---- the download running (or just ended)
            Column {
                width: parent.width
                spacing: 8
                visible: seite.stand.laeuft === true || (seite.stand.fehler || "") !== ""
                Text {
                    width: parent.width; wrapMode: Text.WordWrap
                    font.pixelSize: 22; font.bold: true; color: "#222"
                    text: (seite.stand.laeuft ? "Lädt „" : "„") + (seite.stand.name || "") + "“"
                          + (seite.stand.laeuft ? ({ Orte: " – Lokale und Geschäfte", Wege: " – Wege für Routen", Fahrplan: " – Fahrplan" })[seite.stand.schritt] || " – Karte" : "")
                }
                ProgressBar {
                    width: parent.width
                    visible: seite.stand.laeuft === true
                    minimumValue: 0
                    maximumValue: Math.max(1, seite.stand.gesamt || 1)
                    value: seite.stand.fertig || 0
                }
                Text {
                    visible: seite.stand.laeuft === true
                    font.pixelSize: 18; color: "#555"
                    text: (seite.stand.fertig || 0) + " von " + (seite.stand.gesamt || 0)
                          + seite.einheit(seite.stand.schritt)
                }
                Text {
                    visible: (seite.stand.fehler || "") !== ""
                    width: parent.width; wrapMode: Text.WordWrap
                    font.pixelSize: 18; color: "#c5221f"
                    text: seite.stand.fehler || ""
                }
                Button {
                    visible: seite.stand.laeuft === true
                    text: "Abbrechen"; width: 200
                    onClicked: fenster.frage("offline_abbrechen", {}, function () { seite.standHolen() })
                }
            }

            // ---- a new area
            Ueberschrift { text: "Neues Gebiet" }
            Hinweis {
                text: "Eine Stadt: in der Suche wählen und im Ortsfenster „Offline laden“ – "
                      + "oder hier den sichtbaren Kartenausschnitt nehmen."
            }
            Button {
                visible: !seite.vorschlag
                text: "Sichtbaren Ausschnitt nehmen"; width: parent.width
                onClicked: seite.ausschnitt()
            }
            Column {
                width: parent.width
                spacing: 10
                visible: !!seite.vorschlag
                TextField {
                    id: name
                    width: parent.width
                    placeholderText: "Name des Gebiets"
                }
                Text {
                    width: parent.width; wrapMode: Text.WordWrap
                    font.pixelSize: 20; color: seite.schaetzFehler !== "" ? "#c5221f" : "#333"
                    text: seite.schaetzFehler !== "" ? seite.schaetzFehler
                          : (seite.schaetzung ? "Etwa " + seite.schaetzung.kacheln + " Kacheln bis Zoomstufe "
                                                + seite.schaetzung.zmax + ", rund " + seite.schaetzung.mb
                                                + " MB plus Lokale und Geschäfte" : "Rechne …")
                }
                Row {
                    spacing: 12
                    Button {
                        text: "Laden"; width: 200
                        enabled: !!seite.schaetzung && seite.stand.laeuft !== true
                        onClicked: {
                            var v = seite.vorschlag
                            seite.laden({ name: name.text, s: v.s, w: v.w, n: v.n, o: v.o,
                                          ebene: fenster.einst.ebene || "osm", server: fenster.einst.overpass || "auto" })
                        }
                    }
                    Button { text: "Verwerfen"; width: 200; onClicked: seite.vorschlag = null }
                }
            }
            Text {
                visible: seite.meldung !== ""
                width: parent.width; wrapMode: Text.WordWrap
                font.pixelSize: 18; color: "#c5221f"
                text: seite.meldung
            }
            Hinweis {
                text: "Gespeichert werden die Karte bis Zoomstufe 16 (näher wird sie vergrößert; mehr erlaubt "
                      + "OpenStreetMap nicht), Lokale und Geschäfte mit Öffnungszeiten und ihre Namen für die Suche "
                      + "ohne Netz, dazu die Wege (BRouter-Daten, etwa 3 km über den Rand hinaus): Routen zu Fuß und mit "
                      + "dem Rad rechnet die App dann ohne Netz selbst, mit Höhenmetern. Beim Laden darf die App im Hintergrund sein, "
                      + "aber nicht geschlossen werden; ein abgebrochenes Gebiet lässt sich fortsetzen. "
                      + "Die Gebiete bleiben, bis du sie hier löschst – auch „Leeren“ in den Einstellungen lässt sie stehen."
            }

            // ---- stored areas
            Ueberschrift {
                text: "Gespeichert" + (seite.stand.bytes ? " (" + seite.mb(seite.stand.bytes) + ")" : "")
            }
            Hinweis {
                visible: !seite.stand.gebiete || seite.stand.gebiete.length === 0
                text: "Noch keine Offline-Gebiete."
            }
            Repeater {
                model: seite.stand.gebiete || []
                Column {
                    width: spalte.width
                    spacing: 6
                    property bool laedtGerade: seite.stand.laeuft === true && seite.stand.id === modelData.id
                    Text {
                        width: parent.width; elide: Text.ElideRight
                        font.pixelSize: 24; font.bold: true; color: "#222"
                        text: modelData.name
                    }
                    Text {
                        width: parent.width; wrapMode: Text.WordWrap
                        font.pixelSize: 18
                        color: modelData.vollstaendig || parent.laedtGerade ? "#555" : "#c5221f"
                        text: (parent.laedtGerade ? "wird geladen" : (modelData.vollstaendig ? "Stand " + seite.datum(modelData.stand)
                                                                     : "unvollständig – „Fortsetzen“"))
                              + " · " + modelData.kacheln + " Kacheln · " + modelData.orte + " Orte · " + seite.mb(modelData.bytes)
                              + (modelData.ebene === "topo" ? " · OpenTopoMap" : "")
                    }
                    Text {
                        visible: !!modelData.fahrplan
                        width: parent.width; wrapMode: Text.WordWrap
                        font.pixelSize: 18; color: "#555"
                        text: modelData.fahrplan ? "Fahrplan: " + modelData.fahrplan.halte + " Haltestellen, gültig bis "
                                                   + Qt.formatDate(new Date(modelData.fahrplan.bis * 1000), "d.M.yyyy")
                                                   + " · " + seite.mb(modelData.fahrplan.bytes) : ""
                    }
                    Flow {
                        width: parent.width
                        spacing: 10
                        Button {
                            text: "Zeigen"; width: 130
                            onClicked: { kartenSeite.gebietZeigen(modelData); pageStack.pop() }
                        }
                        Button {
                            text: modelData.vollstaendig ? "Aktualisieren" : "Fortsetzen"; width: 190
                            enabled: seite.stand.laeuft !== true
                            onClicked: seite.laden({ id: modelData.id, name: modelData.name, s: modelData.s, w: modelData.w,
                                                     n: modelData.n, o: modelData.o, ebene: modelData.ebene,
                                                     server: fenster.einst.overpass || "auto" })
                        }
                        Button {
                            text: "Fahrplan"; width: 150
                            enabled: seite.stand.laeuft !== true
                            onClicked: pageStack.push(Qt.resolvedUrl("FahrplanSeite.qml"), { gebiet: modelData })
                        }
                        Button {
                            text: "Löschen"; width: 130
                            enabled: !parent.parent.laedtGerade
                            onClicked: { loeschenDialog.gebiet = modelData; loeschenDialog.open() }
                        }
                    }
                    Rectangle { width: parent.width; height: 1; color: "#20000000" }
                }
            }
        }
    }
    ScrollDecorator { flickableItem: flick }

    QueryDialog {
        id: loeschenDialog
        property variant gebiet: null
        titleText: "Gebiet löschen?"
        message: gebiet ? "„" + gebiet.name + "“ mit Karte, Orten, Wegen und Fahrplan (" + seite.mb(gebiet.bytes) + ") wird vom Telefon gelöscht." : ""
        acceptButtonText: "Löschen"
        rejectButtonText: "Behalten"
        onAccepted: fenster.frage("offline_loeschen", { id: gebiet.id }, function (ok, r) {
            if (!ok) seite.meldung = r
            seite.standHolen()
        })
    }
}
