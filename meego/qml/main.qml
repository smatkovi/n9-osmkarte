import QtQuick 1.1
import com.nokia.meego 1.0
import QtMobility.location 1.2
import "anfrage.js" as A
import "karte.js" as K

// OSM Karte: map, search, places with opening hours, routes on foot, by
// bike and by car, navigation. The network side is osm-dienst ("Dienst").
PageStackWindow {
    id: fenster
    initialPage: kartenSeite
    showStatusBar: !(kartenSeite.fahrAnsicht && pageStack.currentPage === kartenSeite)

    showToolBar: !(kartenSeite.navigiert && pageStack.currentPage === kartenSeite)

    property variant einst: ({})
    property bool einstDa: false
    property string kachelBasis: ""

    // own position
    property bool standortDa: false
    property real standortLat: 0
    property real standortLon: 0
    property real standortGenau: 0
    property real standortRichtung: -1
    property real standortTempo: 0       // m/s
    property real letzteLat: 0
    property real letzteLon: 0
    property string gpsZustand: "aus"    // aus | sucht | da

    function frage(befehl, werte, rueckruf) { return A.frage(befehl, werte, rueckruf) }

    function einstSetzen(schluessel, wert) {
        var e = einst
        e[schluessel] = wert
        einst = e
        var neu = {}
        neu[schluessel] = wert
        frage("einst_schreiben", neu, null)
    }

    Connections {
        target: Dienst
        onAntwort: A.antwort(id, ok, daten)
    }

    PositionSource {
        id: gps
        active: platformWindow.active || kartenSeite.navigiert
        updateInterval: kartenSeite.navigiert ? 1000 : 3000
        onActiveChanged: fenster.gpsZustand = active ? (fenster.standortDa ? "da" : "sucht") : "aus"
        onPositionChanged: {
            if (!position.latitudeValid || !position.longitudeValid)
                return
            var lat = position.coordinate.latitude, lon = position.coordinate.longitude
            // direction from the movement (more than 4 m since the last one)
            if (fenster.standortDa && K.meter(fenster.letzteLat, fenster.letzteLon, lat, lon) > 4) {
                fenster.standortRichtung = K.richtung(fenster.letzteLat, fenster.letzteLon, lat, lon)
                fenster.letzteLat = lat
                fenster.letzteLon = lon
            } else if (!fenster.standortDa) {
                fenster.letzteLat = lat
                fenster.letzteLon = lon
            }
            fenster.standortTempo = position.speedValid ? position.speed : 0
            fenster.standortLat = lat
            fenster.standortLon = lon
            fenster.standortGenau = position.horizontalAccuracyValid ? position.horizontalAccuracy : 0
            fenster.standortDa = true
            fenster.gpsZustand = "da"
            kartenSeite.neuerStandort()
        }
    }

    Component.onCompleted: {
        theme.inverted = false
        if (typeof probeHochkant !== "undefined") screen.allowedOrientations = Screen.Portrait
        frage("einst_lesen", {}, function (ok, e) {
            if (ok) { fenster.einst = e; fenster.einstDa = true }
        })
        frage("start", {}, function (ok, w) {
            if (ok) fenster.kachelBasis = "http://127.0.0.1:" + w.port
        })
    }

    KartenSeite { id: kartenSeite }
}
