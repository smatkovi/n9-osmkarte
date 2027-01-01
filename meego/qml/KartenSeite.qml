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
    property string kartenWahl: ""      // picking on the map: start | ziel
    // public transport: the answer with its connections, the one shown
    property variant oev: null
    property int oevWahl: -1
    property real oevZeit: 0            // unix seconds, 0 = now
    property bool oevAnkunft: false     // oevZeit is the arrival

    // navigation
    property variant fort: null         // N.fortschritt(...)
    property int abweichungen: 0
    property real letzteNeuberechnung: 0
    property bool angekommen: false
    property bool fahrAnsicht: navigiert && !uebersicht   // the driving view
    property bool uebersicht: false     // navigating, but looking at the normal map
    property real hierLat: 0            // the position the navigation works with
    property real hierLon: 0
    property real hierTempo: 0
    property real hierRichtung: -1
    property bool vorfuehrung: false    // riding along the route without GPS
    property real vorfuehrWeg: 0
    property bool gpsFrisch: false

    // places on the map
    property variant alleOrte: []
    property string orteFehler: ""
    property real orteStand: 0

    property variant zuletzt: []        // recent and favourite places
    property variant treffer: []        // a category's results on the map ("Supermärkte")
    property string trefferTitel: ""

    tools: ToolBarLayout {
        visible: !seite.navigiert && seite.kartenWahl === ""
        ToolIcon { iconId: "toolbar-search"; onClicked: seite.sucheOeffnen("ziel") }
        ToolIcon { iconId: "toolbar-directory"; onClicked: ebenenMenue.open() }
        ToolIcon { iconId: "toolbar-view-menu"; onClicked: hauptMenue.open() }
    }

    function kartenMitte() { return { lat: karte.mitteLat(), lon: karte.mitteLon() } }

    // the visible part of the map {s, w, n, o}
    function sichtbar() {
        return { n: K.yZuLat(karte.ursprungY, karte.zoom), s: K.yZuLat(karte.ursprungY + karte.height, karte.zoom),
                 w: K.xZuLon(karte.ursprungX, karte.zoom), o: K.xZuLon(karte.ursprungX + karte.width, karte.zoom) }
    }

    function offlineSeite(v) {
        pageStack.push(Qt.resolvedUrl("OfflineSeite.qml"), { vorschlag: v })
    }

    function gebietZeigen(g) {
        if (modus === "ort") modus = route ? "route" : "karte"
        folgen = false
        markerSetzen()
        karte.einpassen({ s: g.s, w: g.w, n: g.n, o: g.o }, 20, 0, 0)
        orteTimer.restart()
    }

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
            planen()
            return
        }
        if (zweck === "nach") {
            ziel = o
            planen()
            return
        }
        ort = o
        details = null
        modus = "ort"
        karte.ortGewaehlt = -1
        // one of the category's places on the map: drawn bigger
        for (var i = 0; i < treffer.length && trefferTitel !== ""; ++i)
            if (o.osm && treffer[i].osm === o.osm) { karte.ortGewaehlt = i; break }
        // a city: all of it, else the place close up
        if (!(o.rahmen && karte.einpassen({ s: o.rahmen[0], w: o.rahmen[1], n: o.rahmen[2], o: o.rahmen[3] },
                                          40, suchleiste.height + 12, seite.height * 0.4)))
            karte.zentrieren(o.lat, o.lon, Math.max(karte.zoom, 16))
        markerSetzen()
        detailsHolen()
    }

    function detailsHolen() {
        if (!ort || !ort.osm)
            return
        var w = jetzt()
        w.osm = ort.osm
        w.lat = ort.lat         // for the stored tile when offline
        w.lon = ort.lon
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

    // all places of a category on the map, instead of the usual places
    function trefferZeigen(l, titel, einpassen) {
        treffer = l
        trefferTitel = titel
        if (modus === "ort") modus = route || start || ziel ? "route" : "karte"
        ort = null
        markerSetzen()
        karte.ortGewaehlt = -1
        karte.orte = l
        if (!einpassen || l.length === 0) return
        // the nearest ten (the list is sorted by distance), and the phone
        var s = 90, w = 180, n = -90, o = -180
        var bis = Math.min(l.length, 10)
        for (var i = 0; i < bis; ++i) {
            s = Math.min(s, l[i].lat); n = Math.max(n, l[i].lat)
            w = Math.min(w, l[i].lon); o = Math.max(o, l[i].lon)
        }
        if (fenster.standortDa) {
            s = Math.min(s, fenster.standortLat); n = Math.max(n, fenster.standortLat)
            w = Math.min(w, fenster.standortLon); o = Math.max(o, fenster.standortLon)
        }
        folgen = false
        if (n - s < 0.002 && o - w < 0.003) karte.zentrieren((s + n) / 2, (w + o) / 2, 17)
        else karte.einpassen({ s: s, w: w, n: n, o: o }, 50, suchleiste.height + 24, 40)
    }

    function trefferSchliessen() {
        treffer = []
        trefferTitel = ""
        karte.ortGewaehlt = -1
        if (modus === "ort") { modus = route || start || ziel ? "route" : "karte"; markerSetzen() }
        orteFiltern()
        orteTimer.restart()
    }

    function orteLaden() {
        if (trefferTitel !== "") return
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
        if (trefferTitel !== "") { karte.orte = treffer; return }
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
        planen()
        if (!ziel) sucheOeffnen("nach")
    }

    // "Route planen" from the menu: the route panel with Von/Nach to fill in
    function routePlanen() {
        ort = null
        karte.ortGewaehlt = -1
        planen()
    }

    // Start or destination on the map: the map moves under a pin in the
    // middle (or jumps to a tapped point), "Übernehmen" takes the middle.
    function punktWaehlen(zweck) {
        kartenWahl = zweck
        folgen = false
        var p = zweck === "start" ? start : ziel
        if (p) karte.zentrieren(p.lat, p.lon, Math.max(karte.zoom, 16))
        else if (zweck === "start" && fenster.standortDa)
            karte.zentrieren(fenster.standortLat, fenster.standortLon, Math.max(karte.zoom, 16))
    }

    function punktUebernehmen() {
        var zweck = kartenWahl
        var lat = karte.mitteLat(), lon = karte.mitteLon()
        kartenWahl = ""
        var o = { name: "Punkt auf der Karte", zusatz: lat.toFixed(5) + ", " + lon.toFixed(5),
                  art: "", lat: lat, lon: lon, osm: "" }
        if (zweck === "start") start = o
        else ziel = o
        planen()
        // a name for the point (street, place), the route stays as it is
        fenster.frage("umkehr", { lat: lat, lon: lon }, function (ok, r) {
            if (!ok || !r.name) return
            var n = { name: r.name, zusatz: r.zusatz, art: r.art, lat: lat, lon: lon, osm: r.osm || "" }
            if (zweck === "start" && start && start.lat === lat && start.lon === lon) start = n
            else if (zweck === "ziel" && ziel && ziel.lat === lat && ziel.lon === lon) ziel = n
        })
    }

    function planen() {
        modus = "route"
        route = null
        oev = null
        oevWahl = -1
        routeFehler = ""
        wartetAufStandort = false
        karte.linien = []
        markerSetzen()
        if (!ziel)
            return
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
        if (art === "oev") {
            // a bus does not leave the route on purpose: no recalculation
            if (!neuBerechnung) oevAnfragen(von, "")
            return
        }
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
                fort = N.fortschritt(hierLat, hierLon)
                fahr.neueRoute()
            } else if (!neuBerechnung) {
                // the route panel with the profile takes up to 55 % below
                karte.einpassen(K.rahmenUm(r.karte), 60, suchleiste.height + 12, seite.height * 0.55)
            }
        })
    }

    function oevAnfragen(von, cursor) {
        routeLaedt = true
        routeFehler = ""
        var w = { von: [von.lat, von.lon], nach: [ziel.lat, ziel.lon],
                  von_name: start ? start.name : "Mein Standort", nach_name: ziel.name,
                  zeit: cursor ? 0 : Math.round(oevZeit), ankunft: oevAnkunft, cursor: cursor || "",
                  quelle: fenster.einst.oev_quelle || "auto",
                  versatz: -new Date().getTimezoneOffset() * 60 }
        fenster.frage("oev", w, function (ok, r) {
            routeLaedt = false
            if (!ok) {
                routeFehler = r
                return
            }
            seite.oevVon = von
            oev = r
            // the first one that has not left yet
            var jetzt = new Date().getTime() / 1000, erste = 0
            for (var i = 0; i < r.verbindungen.length; ++i)
                if (r.verbindungen[i].abfahrt >= jetzt - 60) { erste = i; break }
            oevWaehlen(erste, !cursor)
        })
    }
    property variant oevVon: null

    function oevWaehlen(i, einpassen) {
        if (!oev || i < 0 || i >= oev.verbindungen.length) return
        oevWahl = i
        route = oev.verbindungen[i]
        var l = [], b = route.beine
        // walking thin and grey under the rides
        for (var k = 0; k < b.length; ++k)
            if (b[k].art === "fuss") l.push({ farbe: "#8a8a8a", breite: 5, punkte: b[k].karte })
        for (k = 0; k < b.length; ++k)
            if (b[k].art !== "fuss") l.push({ farbe: K.oevFarbe(b[k]), breite: 8, punkte: b[k].karte })
        karte.linien = l
        if (einpassen)
            karte.einpassen(K.rahmenUm(route.karte), 60, suchleiste.height + 12, seite.height * 0.55)
    }

    function oevBlaettern(cursor) {
        if (cursor && oevVon) oevAnfragen(oevVon, cursor)
    }

    function oevZeitSetzen(zeit, ankunft) {
        oevZeit = zeit
        oevAnkunft = ankunft
        if (modus === "route") planen()
    }

    // the saved kind arrives after the row was built: follow it
    onArtChanged: artReihe.checkedButton = art === "rad" ? kRad : (art === "auto" ? kAuto : (art === "oev" ? kOev : kFuss))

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
        uebersicht = false
        abweichungen = 0
        folgen = true
        hierLat = route.linie[0][0]; hierLon = route.linie[0][1]
        hierTempo = 0; hierRichtung = -1
        markerSetzen()
        if (fenster.einst.wach) System.wachHalten(true)
        karte.zentrieren(fenster.standortDa ? fenster.standortLat : route.linie[0][0],
                         fenster.standortDa ? fenster.standortLon : route.linie[0][1],
                         art === "auto" ? 16 : 17)
        fort = N.fortschritt(hierLat, hierLon)
        fahr.neueRoute()
        sagen("start")
        if (fenster.standortDa) neuerStandort()
    }

    // the same ride without moving: along the route at a usual speed
    function vorfuehren() {
        vorfuehrung = true
        vorfuehrWeg = 0
        navigationStart()
    }
    Timer {
        interval: 1000; repeat: true
        running: seite.vorfuehrung && seite.navigiert && !seite.angekommen && !seite.routeLaedt
        onTriggered: {
            var v = seite.art === "auto" ? 13 : (seite.art === "rad" ? 5 : 1.4)
            seite.vorfuehrWeg += v
            var p = N.punktBei(seite.vorfuehrWeg)
            seite.fahren(p[0], p[1], v, N.kursBei(seite.vorfuehrWeg), 5)
        }
    }
    Timer {      // no position for a while: say so on the strip
        id: gpsWache
        interval: 8000
        onTriggered: seite.gpsFrisch = false
    }

    function sagen(satz) {
        if (satz === "" || fenster.einst.ansage === "aus") return
        if (stimme.status === Loader.Ready)
            stimme.item.sagen(Qt.resolvedUrl("ansagen/" + (fenster.einst.ansage || "de") + "/" + satz + ".mp3"))
    }
    Loader { id: stimme; source: typeof probeHochkant === "undefined" ? "Stimme.qml" : "" }

    function navigationEnde() {
        vorfuehrung = false
        uebersicht = false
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
        if (modus !== "navi" || !route || vorfuehrung)
            return
        gpsFrisch = true
        gpsWache.restart()
        fahren(fenster.standortLat, fenster.standortLon, fenster.standortTempo, fenster.standortRichtung, fenster.standortGenau)
    }

    function fahren(lat, lon, tempo, richtung, genauigkeit) {
        hierLat = lat; hierLon = lon
        hierRichtung = richtung
        hierTempo = tempo
        var f = N.fortschritt(lat, lon)
        if (!f) return
        fort = f
        var schritt = f.naechster >= 0 ? route.schritte[f.naechster] : null
        // arrived?
        if (schritt && schritt.art === "ziel" && f.bis < 20) {
            if (!angekommen) {
                angekommen = true
                sagen("angekommen")
                if (fenster.einst.vibration) System.vibrieren()
            }
            return
        }
        // the spoken hint: early enough to finish the sentence before the turn
        if (f.abweichung < 40)
            sagen(N.ansage(f, schritt, art === "auto" ? [500, 200] : (art === "rad" ? [200, 50] : [50]),
                           Math.max(art === "fuss" ? 12 : 20, tempo * 4)))
        // buzz before a turn
        var vorlauf = art === "auto" ? 150 : (art === "rad" ? 50 : 25)
        if (schritt && fenster.einst.vibration && f.bis < vorlauf
                && schritt.art !== "weiter" && schritt.art !== "start" && N.meldenFuer(f.naechster))
            System.vibrieren()
        // off the route: three positions in a row clearly away -> new route
        var grenze = art === "auto" ? 60 : (art === "rad" ? 40 : 30)
        var genau = genauigkeit > 0 ? genauigkeit : 20
        if (f.abweichung > grenze + Math.min(genau, 50)) {
            abweichungen++
            var jetztMs = new Date().getTime()
            if (abweichungen >= 3 && !routeLaedt && jetztMs - letzteNeuberechnung > 15000) {
                letzteNeuberechnung = jetztMs
                abweichungen = 0
                sagen("neu")
                routeAnfragen({ lat: lat, lon: lon }, true)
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
        waehlt: seite.kartenWahl !== ""
        onGehalten: seite.amPunkt(lat, lon)
        onAngetippt: karte.zentrieren(lat, lon, karte.zoom)
        onOrtAngetippt: {
            var p = karte.orte[index]
            karte.ortGewaehlt = index
            seite.ort = { name: p.name || p.art, zusatz: p.zusatz || "", art: p.art,
                          lat: p.lat, lon: p.lon, osm: p.osm }
            seite.details = null
            seite.modus = "ort"
            seite.markerSetzen()
            seite.detailsHolen()
        }
        onLeerAngetippt: {
            if (seite.modus === "ort") {
                seite.modus = seite.route || seite.start || seite.ziel ? "route" : "karte"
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
        visible: !seite.navigiert && seite.kartenWahl === ""
        anchors { top: parent.top; left: parent.left; right: parent.right; margins: 12 }
        height: 60
        radius: 8
        color: "#f7ffffff"
        border.width: 1; border.color: "#40000000"
        Text {
            anchors { left: parent.left; leftMargin: 16; right: parent.right; rightMargin: seite.trefferTitel !== "" ? 70 : 16; verticalCenter: parent.verticalCenter }
            elide: Text.ElideRight
            font.pixelSize: 24
            color: seite.ziel || seite.ort || seite.trefferTitel !== "" ? "#222" : "#888"
            text: seite.modus === "route" ? (seite.ziel ? "Nach: " + seite.ziel.name : "Ziel suchen …")
                  : (seite.modus === "ort" && seite.ort ? seite.ort.name
                     : (seite.trefferTitel !== "" ? seite.trefferTitel + " · " + seite.treffer.length : "Ort, Adresse, Supermarkt …"))
        }
        MouseArea { anchors.fill: parent; onClicked: seite.sucheOeffnen(seite.modus === "route" ? "nach" : "ziel") }
        // close the category's places
        Item {
            visible: seite.trefferTitel !== ""
            anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
            width: 64
            Text { anchors.centerIn: parent; text: "✕"; font.pixelSize: 28; color: "#555" }
            MouseArea { anchors.fill: parent; onClicked: seite.trefferSchliessen() }
        }
    }

    Text {
        visible: !seite.navigiert && seite.kartenWahl === "" && seite.trefferTitel === "" && (seite.orteFehler !== "" || (karte.zoom < 16 && fenster.einst.orte_zeigen === true && seite.modus === "karte"))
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
        visible: !seite.fahrAnsicht
        anchors { right: parent.right; rightMargin: 12; bottom: seite.kartenWahl !== "" ? wahlUnten.top : unten.top; bottomMargin: 12 }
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
        visible: seite.navigiert && !seite.fahrAnsicht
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
        height: seite.modus === "karte" || seite.kartenWahl !== "" ? 0 : Math.min(inhalt.height + 24, seite.height * 0.55)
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
                        visible: seite.orteStand > 0 && karte.ortGewaehlt >= 0 && seite.trefferTitel === ""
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
                    Button {
                        visible: !!seite.ort && (seite.ort.art === "Haltestelle" || seite.ort.art === "Bahnhof")
                        text: "Abfahrten"; width: 210
                        onClicked: pageStack.push(Qt.resolvedUrl("AbfahrtenSeite.qml"), { ort: seite.ort })
                    }
                    Button {
                        // cities and districts come with their outline from the search
                        visible: !!seite.ort && !!seite.ort.rahmen
                        text: "Offline laden (Karte und Orte)"; width: 440
                        onClicked: {
                            var r = seite.ort.rahmen
                            seite.offlineSeite({ name: seite.ort.name, s: r[0], w: r[1], n: r[2], o: r[3] })
                        }
                    }
                }

                // ---- a route
                Column {
                    visible: seite.modus === "route"
                    width: parent.width
                    spacing: 8
                    ButtonRow {
                        id: artReihe
                        width: parent.width
                        checkedButton: seite.art === "rad" ? kRad : (seite.art === "auto" ? kAuto : (seite.art === "oev" ? kOev : kFuss))
                        Button { id: kFuss; text: "Fuß"; onClicked: seite.artSetzen("fuss") }
                        Button { id: kRad; text: "Rad"; onClicked: seite.artSetzen("rad") }
                        Button { id: kOev; text: "Öffis"; onClicked: seite.artSetzen("oev") }
                        Button { id: kAuto; text: "Auto"; onClicked: seite.artSetzen("auto") }
                    }
                    WahlZeile {
                        width: parent.width
                        punkt: "start"
                        text: "Von: " + (seite.start ? seite.start.name : "Mein Standort")
                        onGeklickt: startMenue.open()
                    }
                    WahlZeile {
                        width: parent.width
                        punkt: "ziel"
                        leer: !seite.ziel
                        text: seite.ziel ? "Nach: " + seite.ziel.name : "Nach: Ziel wählen …"
                        onGeklickt: zielMenue.open()
                    }
                    Text {
                        visible: seite.wartetAufStandort
                        width: parent.width; wrapMode: Text.WordWrap
                        text: "Warte auf den eigenen Standort … oder bei „Von“ einen Start wählen."
                        font.pixelSize: 20; color: "#c5221f"
                    }
                    BusyIndicator { visible: seite.routeLaedt; running: visible }
                    Text {
                        visible: seite.routeFehler !== ""
                        width: parent.width; wrapMode: Text.WordWrap
                        text: seite.routeFehler; font.pixelSize: 20; color: "#c5221f"
                    }
                    // ---- public transport: time, connections, paging
                    Row {
                        visible: seite.art === "oev"
                        spacing: 10
                        Button {
                            width: 200
                            text: seite.oevZeit > 0 ? (seite.oevAnkunft ? "An " : "Ab ") + K.zeitpunkt(seite.oevZeit) : "Ab jetzt"
                            onClicked: zeitMenue.open()
                        }
                        Button { text: "Früher"; width: 120; enabled: !!seite.oev && !!seite.oev.frueher && !seite.routeLaedt
                                 onClicked: seite.oevBlaettern(seite.oev.frueher) }
                        Button { text: "Später"; width: 120; enabled: !!seite.oev && !!seite.oev.spaeter && !seite.routeLaedt
                                 onClicked: seite.oevBlaettern(seite.oev.spaeter) }
                    }
                    Repeater {
                        model: seite.art === "oev" && seite.oev ? seite.oev.verbindungen : []
                        Verbindung {
                            width: inhalt.width
                            v: modelData
                            gewaehlt: index === seite.oevWahl
                            onGeklickt: seite.oevWaehlen(index, true)
                        }
                    }
                    Text {
                        visible: seite.art === "oev" && !!seite.oev
                        width: parent.width; wrapMode: Text.WordWrap
                        text: !seite.oev ? "" : (seite.oev.quelle === "transitous" ? "Transitous · Verspätungen, wo der Betreiber sie meldet"
                                                 : "Offline-Fahrplan: " + seite.oev.hinweis)
                        font.pixelSize: 16; color: "#888"
                    }
                    Text {
                        visible: !!seite.route && seite.art !== "oev"
                        text: seite.route ? K.entfernung(seite.route.laenge) + " · " + K.dauer(seite.route.dauer)
                                            + " · an " + K.uhr(seite.route.dauer) : ""
                        width: parent.width; elide: Text.ElideRight
                        font.pixelSize: 26; font.bold: true; color: "#222"
                    }
                    Text {
                        visible: !!seite.route && seite.art !== "oev"
                        text: seite.route ? (seite.route.auf !== null && seite.route.auf !== undefined ? "↑ " + seite.route.auf + " m   ↓ " + seite.route.ab + " m   · " : "")
                                            + ({ brouter: "BRouter", valhalla: "Valhalla", osrm: "OSRM", offline: "auf dem Telefon (BRouter-Profil)" })[seite.route.server] : ""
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
                            text: seite.art === "oev" ? "Details" : "Schritte"; width: 140; enabled: !!seite.route
                            onClicked: pageStack.push(Qt.resolvedUrl(seite.art === "oev" ? "OevSeite.qml" : "SchritteSeite.qml"), { route: seite.route })
                        }
                        Button { text: "⇅"; width: 70; enabled: !!seite.ziel; onClicked: seite.umkehren() }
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
                        Button { text: "Beenden"; width: 140; onClicked: seite.navigationEnde() }
                        Button { text: "Zur Fahrt"; width: 150; onClicked: seite.uebersicht = false }
                    }
                }
            }
        }
    }

    // -------------------------------------------------- the driving view

    FahrAnsicht {
        id: fahr
        anchors.fill: parent
        visible: seite.fahrAnsicht
        property int k: seite.fort ? seite.fort.naechster : -1
        fort: seite.fort
        schritt: seite.route && k >= 0 ? seite.route.schritte[k] : null
        schrittJetzt: seite.route && k > 0 ? seite.route.schritte[k - 1] : null
        art: seite.art
        neuBerechnung: seite.routeLaedt
        angekommen: seite.angekommen
        zielName: seite.ziel ? seite.ziel.name : ""
        gps: seite.gpsFrisch || seite.vorfuehrung
        lat: seite.hierLat; lon: seite.hierLon
        richtung: seite.hierRichtung
        tempo: seite.hierTempo
        dreiD: fenster.einst.fahrt3d !== false
        kachelBasis: fenster.kachelBasis
        ebene: fenster.einst.ebene || "osm"
        drive: System.driveBilder()
        onMenue: fahrMenue.open()
        onKarteAngetippt: {
            seite.folgen = false
            karte.zentrieren(seite.hierLat, seite.hierLon, 16)
            seite.uebersicht = true
        }
        onWiederholen: if (seite.angekommen) seite.sagen("angekommen")
                       else if (seite.fort) seite.sagen(N.wiederholung(seite.fort, fahr.schritt))
    }
    Menu {
        id: fahrMenue
        visualParent: pageStack
        MenuLayout {
            MenuItem { text: "Navigation beenden"; onClicked: seite.navigationEnde() }
            MenuItem {
                text: "Schritte"
                onClicked: pageStack.push(Qt.resolvedUrl("SchritteSeite.qml"), { route: seite.route, aktuell: seite.fort ? seite.fort.naechster : -1 })
            }
            MenuItem {
                text: fenster.einst.fahrt3d !== false ? "Karte flach (2D)" : "Karte gekippt (3D)"
                onClicked: fenster.einstSetzen("fahrt3d", fenster.einst.fahrt3d === false)
            }
            MenuItem {
                text: fenster.einst.ansage === "aus" ? "Ansagen einschalten" : "Ansagen ausschalten"
                onClicked: fenster.einstSetzen("ansage", fenster.einst.ansage === "aus" ? "de" : "aus")
            }
        }
    }

    // ------------------------------------------- picking a point on the map

    Item {      // the pin in the middle of the map
        visible: seite.kartenWahl !== ""
        x: karte.width / 2; y: karte.height / 2
        z: 5
        Rectangle { width: 2; height: 60; x: -1; y: -30; color: "#80000000" }
        Rectangle { width: 60; height: 2; x: -30; y: -1; color: "#80000000" }
        Rectangle {
            visible: seite.kartenWahl === "start"
            width: 26; height: 26; radius: 13; x: -13; y: -13
            color: "white"; border.width: 6; border.color: K.GRUEN; smooth: true
        }
        Item {
            visible: seite.kartenWahl === "ziel"
            Rectangle { width: 14; height: 14; x: -7; y: -16; rotation: 45; color: K.ROT; smooth: true }
            Rectangle {
                width: 30; height: 30; radius: 15; x: -15; y: -42
                color: K.ROT; border.width: 3; border.color: "white"; smooth: true
                Rectangle { width: 10; height: 10; radius: 5; anchors.centerIn: parent; color: "white" }
            }
        }
    }

    Rectangle {
        visible: seite.kartenWahl !== ""
        anchors { top: parent.top; left: parent.left; right: parent.right; margins: 12 }
        height: wahlText.paintedHeight + 24
        radius: 8
        color: "#f7ffffff"
        border.width: 1; border.color: "#40000000"
        Text {
            id: wahlText
            anchors { left: parent.left; right: parent.right; margins: 16; verticalCenter: parent.verticalCenter }
            wrapMode: Text.WordWrap
            font.pixelSize: 22; color: "#222"
            text: (seite.kartenWahl === "start" ? "Start" : "Ziel")
                  + " wählen: Karte verschieben, bis die Stelle unter dem Kreuz liegt, oder auf die Stelle tippen."
        }
    }

    Rectangle {
        id: wahlUnten
        visible: seite.kartenWahl !== ""
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: visible ? 96 : 0
        color: "#f8f8f8"
        Rectangle { width: parent.width; height: 1; color: "#30000000" }
        Row {
            anchors.centerIn: parent
            spacing: 16
            Button {
                text: seite.kartenWahl === "start" ? "Hier starten" : "Ziel hier"
                width: 230
                onClicked: seite.punktUebernehmen()
            }
            Button { text: "Abbrechen"; width: 190; onClicked: seite.kartenWahl = "" }
        }
    }

    Menu {
        id: startMenue
        MenuLayout {
            MenuItem { text: "Mein Standort"; onClicked: { seite.start = null; seite.planen() } }
            MenuItem { text: "Start suchen …"; onClicked: seite.sucheOeffnen("start") }
            MenuItem { text: "Start auf der Karte wählen"; onClicked: seite.punktWaehlen("start") }
        }
    }

    Menu {
        id: zielMenue
        MenuLayout {
            MenuItem { text: "Ziel suchen …"; onClicked: seite.sucheOeffnen("nach") }
            MenuItem { text: "Ziel auf der Karte wählen"; onClicked: seite.punktWaehlen("ziel") }
        }
    }

    // when to travel: now, or leave / arrive at a time (today, or tomorrow
    // when that time has passed already)
    ContextMenu {
        id: zeitMenue
        MenuLayout {
            MenuItem { text: "Jetzt"; onClicked: seite.oevZeitSetzen(0, false) }
            MenuItem { text: "Abfahrt um …"; onClicked: seite.uhrZeigen(false) }
            MenuItem { text: "Ankunft um …"; onClicked: seite.uhrZeigen(true) }
        }
    }
    // the time picker comes from com.nokia.extras: loaded only when needed
    Loader { id: uhrLader }
    function uhrZeigen(ankunft) {
        if (!uhrLader.item) uhrLader.source = "ZeitDialog.qml"
        uhrLader.item.zeigen(ankunft)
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
            MenuItem { text: "Route planen"; onClicked: seite.routePlanen() }
            MenuItem { text: "Route vorführen"; visible: seite.modus === "route" && seite.art !== "oev" && !!seite.route; onClicked: seite.vorfuehren() }
            MenuItem { text: "Favoriten und Verlauf"; onClicked: seite.sucheOeffnen("ziel") }
            MenuItem { text: "Offline-Gebiete"; onClicked: seite.offlineSeite(null) }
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
