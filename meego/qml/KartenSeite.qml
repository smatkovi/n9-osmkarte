import QtQuick 1.1
import com.nokia.meego 1.0
import "karte.js" as K
import "nav.js" as N

// The map page: search bar, map with places, panels for a place, a route
// and the navigation.
Page {
    id: seite
    orientationLock: PageOrientation.Automatic

    // karte | ort | route | navi
    property string modus: "karte"
    property bool navigiert: modus === "navi"
    property bool folgen: false

    property variant ort: null          // chosen place {name, zusatz, art, lat, lon, osm}
    property variant details: null      // its opening hours etc.
    property bool detailsLaden: false
    property variant start: null        // null = own position
    property variant ziel: null
    property variant route: null
    property bool routeLaedt: false
    property string routeFehler: ""
    property string art: fenster.einst.art || "fuss"
    property bool wartetAufStandort: false

    // navigation
    property variant fort: null         // N.fortschritt(...)
    property int abweichungen: 0
    property real letzteNeuberechnung: 0
    property bool angekommen: false

    // places on the map
    property variant alleOrte: []
    property string orteFehler: ""
    property real orteStand: 0

    property variant zuletzt: []        // recent and favourite places

    tools: ToolBarLayout {
        visible: !seite.navigiert
        ToolIcon { iconId: "toolbar-search"; onClicked: seite.sucheOeffnen("ziel") }
        ToolIcon { iconId: "toolbar-directory"; onClicked: ebenenMenue.open() }
        ToolIcon { iconId: "toolbar-view-menu"; onClicked: hauptMenue.open() }
    }

    function kartenMitte() { return { lat: karte.mitteLat(), lon: karte.mitteLon() } }

    function sucheOeffnen(zweck) {
        pageStack.push(Qt.resolvedUrl("SuchSeite.qml"), { zweck: zweck, kartenSeite: seite })
    }

    // ---------------------------------------------------------------- places

    function jetzt() {
        var d = new Date()
        return { wochentag: d.getDay(), minute: d.getHours() * 60 + d.getMinutes() }
    }

    function ortZeigen(o, zweck) {
        merken(o, false)
        if (zweck === "start") {
            start = o
            if (ziel) planen()
            else { modus = "karte"; startMarker() }
            return
        }
        ort = o
        details = null
        modus = "ort"
        karte.ortGewaehlt = -1
        karte.zentrieren(o.lat, o.lon, Math.max(karte.zoom, 16))
        markerSetzen()
        detailsHolen()
    }

    function detailsHolen() {
        if (!ort || !ort.osm)
            return
        var w = jetzt()
        w.osm = ort.osm
        detailsLaden = true
        var gemeint = ort.osm
        fenster.frage("details", w, function (ok, d) {
            if (!ort || ort.osm !== gemeint) return
            detailsLaden = false
            details = ok ? d : null
        })
    }

    function amPunkt(lat, lon) {
        var o = { name: "Punkt auf der Karte", zusatz: lat.toFixed(5) + ", " + lon.toFixed(5),
                  art: "", lat: lat, lon: lon, osm: "" }
        ort = o
        details = null
        modus = "ort"
        markerSetzen()
        fenster.frage("umkehr", { lat: lat, lon: lon }, function (ok, r) {
            if (!ok || !ort || ort.lat !== lat || ort.lon !== lon || !r.name) return
            ort = { name: r.name, zusatz: r.zusatz, art: r.art, lat: lat, lon: lon, osm: r.osm || "" }
            detailsHolen()
        })
    }

    function merken(o, fav) {
        if (!o || !o.name || o.name === "Punkt auf der Karte" && !fav)
            return
        var liste = []
        var war = false
        for (var i = 0; i < zuletzt.length; ++i) {
            var z = zuletzt[i]
            if (Math.abs(z.lat - o.lat) < 1e-5 && Math.abs(z.lon - o.lon) < 1e-5) {
                war = z.fav
                continue
            }
            liste.push(z)
        }
        var neu = { name: o.name, zusatz: o.zusatz || "", art: o.art || "", lat: o.lat, lon: o.lon,
                    osm: o.osm || "", fav: fav || war }
        liste.unshift(neu)
        // keep all favourites, at most 25 others
        var aus = [], andere = 0
        for (var k = 0; k < liste.length; ++k) {
            if (liste[k].fav || andere++ < 25)
                aus.push(liste[k])
        }
        zuletzt = aus
        fenster.frage("orte_schreiben", { orte: aus }, null)
    }

    function istFavorit(o) {
        if (!o) return false
        for (var i = 0; i < zuletzt.length; ++i)
            if (zuletzt[i].fav && Math.abs(zuletzt[i].lat - o.lat) < 1e-5 && Math.abs(zuletzt[i].lon - o.lon) < 1e-5)
                return true
        return false
    }

    function favoritUmschalten(o) {
        if (istFavorit(o)) {
            var liste = []
            for (var i = 0; i < zuletzt.length; ++i) {
                var z = zuletzt[i]
                if (Math.abs(z.lat - o.lat) < 1e-5 && Math.abs(z.lon - o.lon) < 1e-5)
                    z.fav = false
                liste.push(z)
            }
            zuletzt = liste
            fenster.frage("orte_schreiben", { orte: liste }, null)
        } else {
            merken(o, true)
        }
    }

    function orteLaden() {
        if (!fenster.einstDa || !fenster.einst.orte_zeigen || karte.zoom < 16 || karte.width <= 0) {
            if (karte.zoom < 15) karte.orte = []
            return
        }
        var w = jetzt()
        w.n = K.yZuLat(karte.ursprungY, karte.zoom)
        w.s = K.yZuLat(karte.ursprungY + karte.height, karte.zoom)
        w.w = K.xZuLon(karte.ursprungX, karte.zoom)
        w.o = K.xZuLon(karte.ursprungX + karte.width, karte.zoom)
        w.server = fenster.einst.overpass || "auto"
        w.pruefen_tage = fenster.einst.orte_pruefen || 7
        fenster.frage("poi", w, function (ok, r) {
            if (!ok) { orteFehler = r; return }
            orteFehler = r.fehler || ""
            orteStand = r.stand || 0
            alleOrte = r.punkte
            orteFiltern()
        })
    }

    function orteFiltern() {
        var g = fenster.einst.gruppen || []
        var aus = []
        for (var i = 0; i < alleOrte.length; ++i) {
            var p = alleOrte[i]
            for (var k = 0; k < g.length; ++k)
                if (g[k] === p.gruppe) { aus.push(p); break }
        }
        karte.ortGewaehlt = -1
        karte.orte = aus
    }

    Timer { id: orteTimer; interval: 1200; onTriggered: seite.orteLaden() }

    // ---------------------------------------------------------------- routes

    function startMarker() { markerSetzen() }

    function markerSetzen() {
        var m = []
        if (modus === "ort" && ort)
            m.push({ lat: ort.lat, lon: ort.lon, farbe: K.ORANGE, rolle: "ort" })
        if ((modus === "route" || modus === "navi") && ziel)
            m.push({ lat: ziel.lat, lon: ziel.lon, farbe: K.ROT, rolle: "ziel" })
        if ((modus === "route" || modus === "navi" || modus === "karte") && start)
            m.push({ lat: start.lat, lon: start.lon, farbe: K.GRUEN, rolle: "start" })
        karte.marker = m
    }

    function routeHierher(o) {
        ziel = o
        merken(o, false)
        planen()
    }

    function vonHier(o) {
        start = o
        merken(o, false)
        if (ziel) planen()
        else { modus = "karte"; markerSetzen(); sucheOeffnen("ziel") }
    }

    function planen() {
        if (!ziel)
            return
        modus = "route"
        route = null
        routeFehler = ""
        karte.linien = []
        markerSetzen()
        var von = start
        if (!von) {
            if (!fenster.standortDa) {
                wartetAufStandort = true
                routeFehler = ""
                return
            }
            von = { lat: fenster.standortLat, lon: fenster.standortLon }
        }
        wartetAufStandort = false
        routeAnfragen(von, false)
    }

    function routeAnfragen(von, neuBerechnung) {
        routeLaedt = true
        var w = { art: art, punkte: [[von.lat, von.lon], [ziel.lat, ziel.lon]],
                  server: fenster.einst.server || "auto", berge: fenster.einst.berge }
        fenster.frage("route", w, function (ok, r) {
            routeLaedt = false
            if (!ok) {
                routeFehler = r
                return
            }
            route = r
            karte.linien = [{ farbe: K.BLAU, breite: art === "auto" ? 9 : 7, punkte: r.karte }]
            if (modus === "navi") {
                N.laden(r)
                fort = N.fortschritt(fenster.standortLat, fenster.standortLon)
            } else if (!neuBerechnung) {
                karte.einpassen(K.rahmenUm(r.karte))
            }
        })
    }

    function artSetzen(a) {
        if (a === art) return
        fenster.einstSetzen("art", a)
        if (modus === "route") planen()
    }

    function umkehren() {
        if (!ziel) return
        var s = start
        if (!s) {
            if (!fenster.standortDa) return
            s = { name: "Mein Standort", lat: fenster.standortLat, lon: fenster.standortLon }
        }
        start = ziel
        ziel = s
        planen()
    }

    function schliessen() {
        if (modus === "navi") navigationEnde()
        modus = "karte"
        route = null
        ziel = null
        start = null
        ort = null
        karte.linien = []
        karte.ortGewaehlt = -1
        markerSetzen()
    }

    // ------------------------------------------------------------ navigation

    function navigationStart() {
        if (!route) return
        if (start && fenster.standortDa) {
            // navigation always starts where the phone is
            start = null
        }
        N.laden(route)
        modus = "navi"
        angekommen = false
        abweichungen = 0
        folgen = true
        markerSetzen()
        if (fenster.einst.wach) System.wachHalten(true)
        karte.zentrieren(fenster.standortDa ? fenster.standortLat : route.linie[0][0],
                         fenster.standortDa ? fenster.standortLon : route.linie[0][1],
                         art === "auto" ? 16 : 17)
        if (fenster.standortDa) neuerStandort()
    }

    function navigationEnde() {
        System.wachHalten(false)
        N.leeren()
        fort = null
        modus = route ? "route" : "karte"
        folgen = false
        markerSetzen()
    }

    // called by main.qml for every new position
    function neuerStandort() {
        if (folgen)
            karte.schieben(fenster.standortLat, fenster.standortLon)
        if (wartetAufStandort && modus === "route") {
            planen()
            return
        }
        if (modus !== "navi" || !route)
            return
        var f = N.fortschritt(fenster.standortLat, fenster.standortLon)
        if (!f) return
        fort = f
        var schritt = f.naechster >= 0 ? route.schritte[f.naechster] : null
        // arrived?
        if (schritt && schritt.art === "ziel" && f.bis < 20) {
            if (!angekommen) {
                angekommen = true
                if (fenster.einst.vibration) System.vibrieren()
            }
            return
        }
        // buzz before a turn
        var vorlauf = art === "auto" ? 150 : (art === "rad" ? 50 : 25)
        if (schritt && fenster.einst.vibration && f.bis < vorlauf
                && schritt.art !== "weiter" && schritt.art !== "start" && N.meldenFuer(f.naechster))
            System.vibrieren()
        // off the route: three positions in a row clearly away -> new route
        var grenze = art === "auto" ? 60 : (art === "rad" ? 40 : 30)
        var genau = fenster.standortGenau > 0 ? fenster.standortGenau : 20
        if (f.abweichung > grenze + Math.min(genau, 50)) {
            abweichungen++
            var jetztMs = new Date().getTime()
            if (abweichungen >= 3 && !routeLaedt && jetztMs - letzteNeuberechnung > 15000) {
                letzteNeuberechnung = jetztMs
                abweichungen = 0
                routeAnfragen({ lat: fenster.standortLat, lon: fenster.standortLon }, true)
            }
        } else {
            abweichungen = 0
        }
    }

    Component.onCompleted: {
        fenster.frage("orte_lesen", {}, function (ok, l) { if (ok) seite.zuletzt = l })
    }

    // ------------------------------------------------------------------ map

    Karte {
        id: karte
        anchors.fill: parent
        kachelBasis: fenster.kachelBasis
        ebene: fenster.einst.ebene || "osm"
        sparsam: fenster.einst.sparsam === true
        standortSichtbar: fenster.standortDa
        standortLat: fenster.standortLat
        standortLon: fenster.standortLon
        standortGenau: fenster.standortGenau
        standortRichtung: fenster.standortRichtung
        Component.onCompleted: zentrieren(48.2082, 16.3738, 13)
        onBewegt: { seite.folgen = false; orteTimer.restart() }
        onZoomChanged: orteTimer.restart()
        onWidthChanged: orteTimer.restart()
        onGehalten: seite.amPunkt(lat, lon)
        onOrtAngetippt: {
            var p = karte.orte[index]
            karte.ortGewaehlt = index
            seite.ort = { name: p.name || p.art, zusatz: p.name ? p.art : "", art: p.art,
                          lat: p.lat, lon: p.lon, osm: p.osm }
            seite.details = null
            seite.modus = "ort"
            seite.markerSetzen()
            seite.detailsHolen()
        }
        onLeerAngetippt: {
            if (seite.modus === "ort") {
                seite.modus = seite.route ? "route" : "karte"
                karte.ortGewaehlt = -1
                seite.markerSetzen()
            }
        }
    }

    // first fix: go there once
    property bool ersterFix: true
    Connections {
        target: fenster
        onStandortDaChanged: {
            if (fenster.standortDa && seite.ersterFix && seite.modus === "karte") {
                seite.ersterFix = false
                karte.zentrieren(fenster.standortLat, fenster.standortLon, 16)
                orteTimer.restart()
            }
        }
        onEinstDaChanged: orteTimer.restart()
    }

    // ------------------------------------------------------------ search bar

    Rectangle {
        id: suchleiste
        visible: !seite.navigiert
        anchors { top: parent.top; left: parent.left; right: parent.right; margins: 12 }
        height: 60
        radius: 8
        color: "#f7ffffff"
        border.width: 1; border.color: "#40000000"
        Text {
            anchors { left: parent.left; leftMargin: 16; right: parent.right; rightMargin: 16; verticalCenter: parent.verticalCenter }
            elide: Text.ElideRight
            font.pixelSize: 24
            color: seite.ziel || seite.ort ? "#222" : "#888"
            text: seite.modus === "route" && seite.ziel ? "Nach: " + seite.ziel.name
                  : (seite.modus === "ort" && seite.ort ? seite.ort.name : "Ort, Adresse, Lokal suchen …")
        }
        MouseArea { anchors.fill: parent; onClicked: seite.sucheOeffnen("ziel") }
    }

    Text {
        visible: !seite.navigiert && (seite.orteFehler !== "" || (karte.zoom < 16 && fenster.einst.orte_zeigen === true && seite.modus === "karte"))
        anchors { top: suchleiste.bottom; topMargin: 6; horizontalCenter: parent.horizontalCenter }
        width: parent.width - 40
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        font.pixelSize: 16
        color: "#333"
        text: seite.orteFehler !== "" ? "Orte: " + seite.orteFehler : "Näher heranzoomen für Lokale und Geschäfte"
        Rectangle { anchors.fill: parent; anchors.margins: -4; z: -1; radius: 4; color: "#c0ffffff" }
    }

    // ----------------------------------------------------- buttons on the map

    Column {
        anchors { right: parent.right; rightMargin: 12; bottom: unten.top; bottomMargin: 12 }
        spacing: 12
        RundKnopf { text: "+"; onGeklickt: karte.zoomen(karte.zoom + 1, karte.width / 2, karte.height / 2) }
        RundKnopf { text: "−"; onGeklickt: karte.zoomen(karte.zoom - 1, karte.width / 2, karte.height / 2) }
        RundKnopf {
            text: "◎"
            aktiv: seite.folgen
            onGeklickt: {
                if (!fenster.standortDa) {
                    gpsHinweis.open()
                    return
                }
                seite.folgen = true
                karte.zentrieren(fenster.standortLat, fenster.standortLon, Math.max(karte.zoom, 15))
                orteTimer.restart()
            }
        }
    }

    // --------------------------------------------------- navigation banner

    Rectangle {
        id: banner
        visible: seite.navigiert
        anchors { top: parent.top; left: parent.left; right: parent.right }
        height: Math.max(110, bannerText.height + 30)
        color: "#1d3557"
        property variant schritt: seite.fort && seite.route && seite.fort.naechster >= 0
                                  ? seite.route.schritte[seite.fort.naechster] : null
        Pfeil {
            id: bannerPfeil
            anchors { left: parent.left; leftMargin: 16; verticalCenter: parent.verticalCenter }
            width: 72; height: 72
            ziel: banner.schritt ? typeof banner.schritt.pfeil !== "number" : false
            winkel: banner.schritt && typeof banner.schritt.pfeil === "number" ? banner.schritt.pfeil : 0
        }
        Column {
            id: bannerText
            anchors { left: bannerPfeil.right; leftMargin: 16; right: parent.right; rightMargin: 16; verticalCenter: parent.verticalCenter }
            Text {
                text: seite.angekommen ? "Ziel erreicht"
                      : (seite.routeLaedt ? "Neue Route …" : (seite.fort ? K.entfernung(seite.fort.bis) : "Warte auf GPS …"))
                color: "white"; font.pixelSize: 36; font.bold: true
            }
            Text {
                width: parent.width
                wrapMode: Text.WordWrap
                maximumLineCount: 3
                text: seite.angekommen ? (seite.ziel ? seite.ziel.name : "") : (banner.schritt ? banner.schritt.text : "")
                color: "white"; font.pixelSize: 24
            }
        }
    }

    // --------------------------------------------------------- bottom panels

    Rectangle {
        id: unten
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: seite.modus === "karte" ? 0 : Math.min(inhalt.height + 24, seite.height * 0.55)
        color: "#f8f8f8"
        clip: true
        Behavior on height { NumberAnimation { duration: 150 } }
        Rectangle { width: parent.width; height: 1; color: "#30000000" }

        Flickable {
            id: blaettern
            anchors { fill: parent; margins: 12 }
            contentHeight: inhalt.height
            clip: true
            Column {
                id: inhalt
                width: blaettern.width
                spacing: 10

                // ---- a place
                Column {
                    visible: seite.modus === "ort" && !!seite.ort
                    width: parent.width
                    spacing: 6
                    Text {
                        width: parent.width; wrapMode: Text.WordWrap
                        text: seite.ort ? seite.ort.name : ""
                        font.pixelSize: 28; font.bold: true; color: "#222"
                    }
                    Text {
                        width: parent.width; wrapMode: Text.WordWrap
                        visible: text !== ""
                        text: seite.ort ? [seite.ort.art, seite.ort.zusatz].filter(function (x) { return x }).join(" · ") : ""
                        font.pixelSize: 20; color: "#666"
                    }
                    Text {
                        visible: !!seite.details && seite.details.status !== ""
                        text: seite.details ? seite.details.status : ""
                        font.pixelSize: 22; font.bold: true
                        color: seite.details && seite.details.offen === true ? "#1e8e3e" : "#c5221f"
                    }
                    Text {
                        visible: !!seite.ort && seite.ort.osm !== "" && seite.detailsLaden
                        text: "Lade Öffnungszeiten …"; font.pixelSize: 18; color: "#888"
                    }
                    Repeater {
                        model: seite.details ? seite.details.zeiten : []
                        Text { text: modelData; font.pixelSize: 20; color: "#333" }
                    }
                    Text {
                        visible: text !== ""
                        width: parent.width; wrapMode: Text.WordWrap
                        text: seite.details ? [seite.details.kueche ? "Küche: " + seite.details.kueche : "",
                                               seite.details.adresse,
                                               seite.details.telefon ? "☎ " + seite.details.telefon : "",
                                               seite.details.rollstuhl ? "Rollstuhl: " + seite.details.rollstuhl : ""]
                                              .filter(function (x) { return x }).join("\n") : ""
                        font.pixelSize: 18; color: "#555"
                    }
                    Text {
                        visible: !!seite.details && seite.details.web !== ""
                        text: seite.details ? "<a href=\"" + seite.details.web + "\">" + seite.details.web + "</a>" : ""
                        font.pixelSize: 18
                        onLinkActivated: Qt.openUrlExternally(link)
                    }
                    Text {
                        visible: seite.orteStand > 0 && karte.ortGewaehlt >= 0
                        text: "Ortsdaten vom " + Qt.formatDate(new Date(seite.orteStand * 1000), "d.M.yyyy")
                        font.pixelSize: 15; color: "#999"
                    }
                    Row {
                        spacing: 10
                        Button { text: "Route hierher"; width: 210; onClicked: seite.routeHierher(seite.ort) }
                        Button { text: "Von hier"; width: 140; onClicked: seite.vonHier(seite.ort) }
                        Button {
                            text: seite.istFavorit(seite.ort) ? "★" : "☆"
                            width: 70
                            onClicked: { seite.favoritUmschalten(seite.ort); text = seite.istFavorit(seite.ort) ? "★" : "☆" }
                        }
                    }
                }

                // ---- a route
                Column {
                    visible: seite.modus === "route"
                    width: parent.width
                    spacing: 8
                    ButtonRow {
                        width: parent.width
                        checkedButton: seite.art === "rad" ? kRad : (seite.art === "auto" ? kAuto : kFuss)
                        Button { id: kFuss; text: "Zu Fuß"; onClicked: seite.artSetzen("fuss") }
                        Button { id: kRad; text: "Rad"; onClicked: seite.artSetzen("rad") }
                        Button { id: kAuto; text: "Auto"; onClicked: seite.artSetzen("auto") }
                    }
                    Text {
                        width: parent.width; elide: Text.ElideRight
                        text: "Von: " + (seite.start ? seite.start.name : "Mein Standort")
                        font.pixelSize: 20; color: "#555"
                    }
                    Text {
                        visible: seite.wartetAufStandort
                        width: parent.width; wrapMode: Text.WordWrap
                        text: "Warte auf den eigenen Standort … oder einen Start wählen (lange auf die Karte drücken → „Von hier“)."
                        font.pixelSize: 20; color: "#c5221f"
                    }
                    BusyIndicator { visible: seite.routeLaedt; running: visible }
                    Text {
                        visible: seite.routeFehler !== ""
                        width: parent.width; wrapMode: Text.WordWrap
                        text: seite.routeFehler; font.pixelSize: 20; color: "#c5221f"
                    }
                    Text {
                        visible: !!seite.route
                        text: seite.route ? K.entfernung(seite.route.laenge) + " · " + K.dauer(seite.route.dauer)
                                            + " · an " + K.uhr(seite.route.dauer) : ""
                        font.pixelSize: 28; font.bold: true; color: "#222"
                    }
                    Text {
                        visible: !!seite.route
                        text: seite.route ? (seite.route.auf !== null && seite.route.auf !== undefined ? "↑ " + seite.route.auf + " m   ↓ " + seite.route.ab + " m   · " : "")
                                            + ({ brouter: "BRouter", valhalla: "Valhalla", osrm: "OSRM" })[seite.route.server] : ""
                        font.pixelSize: 20; color: "#555"
                    }
                    Profil {
                        visible: !!seite.route && seite.route.profil.length > 1
                        width: parent.width
                        werte: seite.route ? seite.route.profil : []
                    }
                    Row {
                        spacing: 10
                        Button { text: "Los"; width: 120; enabled: !!seite.route; onClicked: seite.navigationStart() }
                        Button {
                            text: "Schritte"; width: 140; enabled: !!seite.route
                            onClicked: pageStack.push(Qt.resolvedUrl("SchritteSeite.qml"), { route: seite.route })
                        }
                        Button { text: "⇅"; width: 70; onClicked: seite.umkehren() }
                        Button { text: "✕"; width: 70; onClicked: seite.schliessen() }
                    }
                }

                // ---- navigation
                Column {
                    visible: seite.modus === "navi"
                    width: parent.width
                    spacing: 8
                    Text {
                        text: seite.fort ? K.entfernung(seite.fort.rest) + " · " + K.dauer(seite.fort.restZeit)
                                           + " · an " + K.uhr(seite.fort.restZeit) : "Warte auf GPS …"
                        font.pixelSize: 26; font.bold: true; color: "#222"
                    }
                    Row {
                        spacing: 10
                        Button {
                            text: "Schritte"; width: 140
                            onClicked: pageStack.push(Qt.resolvedUrl("SchritteSeite.qml"),
                                                      { route: seite.route, aktuell: seite.fort ? seite.fort.naechster : -1 })
                        }
                        Button { text: "Beenden"; width: 160; onClicked: seite.navigationEnde() }
                    }
                }
            }
        }
    }

    QueryDialog {
        id: gpsHinweis
        titleText: "Noch kein Standort"
        message: "Das GPS sucht noch. Unter freiem Himmel dauert der erste Fix ohne Netzhilfe ein bis einige Minuten.\n\n"
                 + "Zustand: " + (fenster.gpsZustand === "aus" ? "aus" : "sucht")
        acceptButtonText: "OK"
    }

    Menu {
        id: ebenenMenue
        MenuLayout {
            MenuItem { text: (karte.ebene === "osm" ? "● " : "○ ") + "OpenStreetMap"; onClicked: fenster.einstSetzen("ebene", "osm") }
            MenuItem { text: (karte.ebene === "topo" ? "● " : "○ ") + "OpenTopoMap (Wandern)"; onClicked: fenster.einstSetzen("ebene", "topo") }
            MenuItem {
                text: (fenster.einst.orte_zeigen ? "☑ " : "☐ ") + "Lokale und Geschäfte zeigen"
                onClicked: { fenster.einstSetzen("orte_zeigen", !fenster.einst.orte_zeigen); orteTimer.restart(); if (!fenster.einst.orte_zeigen) karte.orte = [] }
            }
            MenuItem { text: "Welche Orte …"; onClicked: gruppenDialog.open() }
        }
    }

    Menu {
        id: hauptMenue
        MenuLayout {
            MenuItem { text: "Favoriten und Verlauf"; onClicked: seite.sucheOeffnen("ziel") }
            MenuItem { text: "Einstellungen"; onClicked: pageStack.push(Qt.resolvedUrl("EinstellungenSeite.qml")) }
            MenuItem { text: "Über"; onClicked: ueber.open() }
        }
    }

    MultiSelectionDialog {
        id: gruppenDialog
        titleText: "Orte auf der Karte"
        acceptButtonText: "OK"
        model: ListModel {
            ListElement { name: "Lokale (Restaurant, Café, Bar)" }
            ListElement { name: "Geschäfte" }
            ListElement { name: "Unterkünfte und Hütten" }
            ListElement { name: "Nützliches (Apotheke, WC, Wasser, Bankomat)" }
            ListElement { name: "Sehenswertes" }
        }
        property variant ids: ["essen", "einkauf", "unterkunft", "nuetzlich", "sehenswert"]
        onStatusChanged: {
            if (status !== DialogStatus.Opening) return
            var g = fenster.einst.gruppen || [], sel = []
            for (var i = 0; i < ids.length; ++i)
                for (var k = 0; k < g.length; ++k)
                    if (g[k] === ids[i]) sel.push(i)
            selectedIndexes = sel
        }
        onAccepted: {
            var g = []
            for (var i = 0; i < selectedIndexes.length; ++i)
                g.push(ids[selectedIndexes[i]])
            fenster.einstSetzen("gruppen", g)
            seite.orteFiltern()
        }
    }

    QueryDialog {
        id: ueber
        titleText: "OSM Karte"
        message: "Karte, Suche, Lokale und Geschäfte mit Öffnungszeiten, Routen zu Fuß, mit dem Rad und dem Auto.\n\n"
                 + "Daten: © OpenStreetMap-Mitwirkende (ODbL). Karten: OpenStreetMap, OpenTopoMap. "
                 + "Suche: Photon (komoot), Nominatim. Routen: BRouter, Valhalla und OSRM (FOSSGIS). Orte: Overpass API."
        acceptButtonText: "OK"
    }
}
