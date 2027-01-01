import QtQuick 1.1
import com.nokia.meego 1.0
import "karte.js" as K

Page {
    id: seite
    orientationLock: PageOrientation.Automatic
    property string speicher: ""
    tools: ToolBarLayout {
        ToolIcon { iconId: "toolbar-back"; onClicked: pageStack.pop() }
    }

    function e(k) { return fenster.einst[k] }

    Component.onCompleted: fenster.frage("kacheln_groesse", {}, function (ok, r) {
        if (ok) seite.speicher = (r.bytes / 1048576).toFixed(1).replace(".", ",") + " MB"
    })

    Flickable {
        id: flick
        anchors.fill: parent
        contentHeight: spalte.height + 40
        clip: true
        Column {
            id: spalte
            x: 16; width: parent.width - 32
            spacing: 14

            Text { text: "Einstellungen"; font.pixelSize: 36; height: 80; verticalAlignment: Text.AlignVCenter; color: "#222" }

            Ueberschrift { text: "Routen" }
            Text { text: "Routenserver"; font.pixelSize: 22; color: "#333" }
            ButtonColumn {
                width: parent.width
                checkedButton: [sAuto, sBrouter, sValhalla, sOsrm, sOffline][["auto", "brouter", "valhalla", "osrm", "offline"].indexOf(seite.e("server") || "auto")]
                Button { id: sAuto; text: "Automatisch"; onClicked: fenster.einstSetzen("server", "auto") }
                Button { id: sBrouter; text: "BRouter (brouter.de)"; onClicked: fenster.einstSetzen("server", "brouter") }
                Button { id: sValhalla; text: "Valhalla (FOSSGIS)"; onClicked: fenster.einstSetzen("server", "valhalla") }
                Button { id: sOsrm; text: "OSRM (FOSSGIS)"; onClicked: fenster.einstSetzen("server", "osrm") }
                Button { id: sOffline; text: "Auf dem Telefon (offline)"; onClicked: fenster.einstSetzen("server", "offline") }
            }
            Hinweis {
                text: "Automatisch: zu Fuß und mit dem Rad BRouter (Wander- bzw. Trekkingprofil, genaue Höhenmeter), "
                      + "wenn er nicht antwortet Valhalla; mit dem Auto Valhalla. OSRM ist am schnellsten, kennt aber keine Höhen. "
                      + "Ohne Netz rechnet die App in Offline-Gebieten selbst – mit BRouters Daten und Profilen. "
                      + "„Auf dem Telefon“ rechnet immer selbst (nur zu Fuß und Rad, nur in Offline-Gebieten)."
            }
            Text { text: "Öffis"; font.pixelSize: 22; color: "#333" }
            ButtonRow {
                width: parent.width
                checkedButton: seite.e("oev_quelle") === "offline" ? oOffline : oAuto
                Button { id: oAuto; text: "Automatisch"; onClicked: fenster.einstSetzen("oev_quelle", "auto") }
                Button { id: oOffline; text: "Nur Fahrplan am Telefon"; onClicked: fenster.einstSetzen("oev_quelle", "offline") }
            }
            Hinweis {
                text: "Automatisch: Transitous (mit Verspätungen); ohne Netz der gespeicherte Fahrplan des Offline-Gebiets "
                      + "(Offline-Gebiete → Fahrplan)."
            }
            Text { text: "Steigungen meiden (Valhalla)"; font.pixelSize: 22; color: "#333" }
            Slider {
                width: parent.width
                minimumValue: 0; maximumValue: 1; stepSize: 0.1
                value: seite.e("berge") !== undefined ? seite.e("berge") : 0.5
                valueIndicatorVisible: true
                onPressedChanged: if (!pressed) fenster.einstSetzen("berge", Math.round(value * 10) / 10)
            }

            Ueberschrift { text: "Suche" }
            ButtonRow {
                width: parent.width
                checkedButton: seite.e("suchdienst") === "nominatim" ? qNom : qPhoton
                Button { id: qPhoton; text: "Photon"; onClicked: fenster.einstSetzen("suchdienst", "photon") }
                Button { id: qNom; text: "Nominatim"; onClicked: fenster.einstSetzen("suchdienst", "nominatim") }
            }
            Hinweis { text: "Photon sucht schon beim Tippen; Nominatim ist gründlicher, fragt aber erst nach einer Tipppause." }

            Ueberschrift { text: "Lokale und Geschäfte" }
            Text { text: "Overpass-Server"; font.pixelSize: 22; color: "#333" }
            ButtonColumn {
                id: overpass
                width: parent.width
                property variant urls: ["auto", "https://overpass-api.de/api/interpreter",
                                        "https://overpass.kumi.systems/api/interpreter",
                                        "https://overpass.private.coffee/api/interpreter",
                                        "https://maps.mail.ru/osm/tools/overpass/api/interpreter"]
                checkedButton: [o0, o1, o2, o3, o4][Math.max(0, urls.indexOf(seite.e("overpass") || "auto"))]
                Button { id: o0; text: "Automatisch (alle nacheinander)"; onClicked: fenster.einstSetzen("overpass", "auto") }
                Button { id: o1; text: "overpass-api.de"; onClicked: fenster.einstSetzen("overpass", overpass.urls[1]) }
                Button { id: o2; text: "overpass.kumi.systems"; onClicked: fenster.einstSetzen("overpass", overpass.urls[2]) }
                Button { id: o3; text: "overpass.private.coffee"; onClicked: fenster.einstSetzen("overpass", overpass.urls[3]) }
                Button { id: o4; text: "maps.mail.ru"; onClicked: fenster.einstSetzen("overpass", overpass.urls[4]) }
            }
            Text { text: "Gespeicherte Orte auf Änderungen prüfen"; font.pixelSize: 22; color: "#333" }
            ButtonRow {
                width: parent.width
                checkedButton: (seite.e("orte_pruefen") || 7) <= 1 ? p1 : ((seite.e("orte_pruefen") || 7) <= 7 ? p7 : p30)
                Button { id: p1; text: "täglich"; onClicked: fenster.einstSetzen("orte_pruefen", 1) }
                Button { id: p7; text: "wöchentlich"; onClicked: fenster.einstSetzen("orte_pruefen", 7) }
                Button { id: p30; text: "monatlich"; onClicked: fenster.einstSetzen("orte_pruefen", 30) }
            }
            Hinweis {
                text: "Geladene Orte bleiben gespeichert. Nach der Frist fragt die App nur kurz nach, ob sich dort etwas geändert hat, "
                      + "und lädt erst dann neu. Überlastete Server werden 10 Minuten übersprungen."
            }

            Ueberschrift { text: "Navigation" }
            Text { text: "Ansagen"; font.pixelSize: 22; color: "#333" }
            ButtonRow {
                width: parent.width
                checkedButton: seite.e("ansage") === "aus" ? aAus : (seite.e("ansage") === "en" ? aEn : aDe)
                Button { id: aDe; text: "Deutsch"; onClicked: fenster.einstSetzen("ansage", "de") }
                Button { id: aEn; text: "English"; onClicked: fenster.einstSetzen("ansage", "en") }
                Button { id: aAus; text: "Aus"; onClicked: fenster.einstSetzen("ansage", "aus") }
            }
            Schalter { text: "Karte beim Fahren gekippt (3D)"; checked: seite.e("fahrt3d") !== false; onUmgeschaltet: fenster.einstSetzen("fahrt3d", an) }
            Schalter { text: "Vibration vor dem Abbiegen"; checked: seite.e("vibration") === true; onUmgeschaltet: fenster.einstSetzen("vibration", an) }
            Schalter { text: "Bildschirm bleibt an"; checked: seite.e("wach") === true; onUmgeschaltet: fenster.einstSetzen("wach", an) }

            Ueberschrift { text: "Karte" }
            Schalter {
                text: "Sparsam im Mobilfunknetz"
                unten: "Kacheln eine Zoomstufe gröber: ein Viertel der Daten"
                checked: seite.e("sparsam") === true
                onUmgeschaltet: fenster.einstSetzen("sparsam", an)
            }
            Row {
                spacing: 16
                Text { text: "Zwischenspeicher: " + seite.speicher; font.pixelSize: 20; color: "#555"; anchors.verticalCenter: parent.verticalCenter }
                Button {
                    text: "Leeren"; width: 150
                    onClicked: fenster.frage("kacheln_leeren", {}, function () { seite.speicher = "0 MB" })
                }
            }
            Hinweis { text: "Offline-Gebiete bleiben beim Leeren erhalten; sie werden nur unter „Offline-Gebiete“ gelöscht." }
            Button {
                text: "Offline-Gebiete …"; width: parent.width
                onClicked: pageStack.push(Qt.resolvedUrl("OfflineSeite.qml"))
            }

            Ueberschrift { text: "GPS" }
            Text {
                width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 20; color: "#555"
                text: fenster.standortDa
                      ? "Standort " + fenster.standortLat.toFixed(5) + ", " + fenster.standortLon.toFixed(5)
                        + (fenster.standortGenau > 0 ? " (±" + Math.round(fenster.standortGenau) + " m)" : "")
                      : "Noch kein Standort (" + (fenster.gpsZustand === "aus" ? "aus" : "sucht") + "). "
                        + "Im Terminal zeigt „/opt/osmkarte/bin/osmkarte --gps-test“, was die Ortung liefert."
            }
        }
    }
    ScrollDecorator { flickableItem: flick }
}
