import QtQuick 1.1
import "karte.js" as K

// Slippy map (Web Mercator, 256 px tiles) with the route, markers and the
// own position on it -- no map library, after the map in Fahrplan AT and
// wegfinder.
// * Tiles come through osm-dienst (127.0.0.1, see dienst/src/kacheln.rs):
//   the N9's Qt 4.7 cannot reach the tile servers itself.
// * No Canvas: every segment of a line is a rotated rectangle.
// * Everything lies in one layer relative to a reference point; panning only
//   moves that layer, and numbers stay small (qreal is float on ARM).
// * sparsam: tiles one zoom level lower, shown twice as large -- a quarter
//   of the data, for 2G.
Item {
    id: karte
    clip: !eingebettet

    // true inside the driving view, which turns and tilts this whole item:
    // no clipping (a turned clip is slow), no touch, no credits of its own.
    property bool eingebettet: false

    property int zoom: 14
    property real mitteX: 0          // world pixels of the zoom level
    property real mitteY: 0
    property int minZoom: 3
    property string ebene: "osm"     // osm | topo
    property int maxZoom: ebene === "topo" ? 17 : 19
    property string kachelBasis: ""  // "http://127.0.0.1:<port>", empty = no tiles
    property bool sparsam: false
    property variant linien: []      // [{farbe, breite, punkte: [[lat, lon], ...]}]
    property variant marker: []      // [{lat, lon, farbe, rolle: start|ziel|ort}]
    property variant orte: []        // places: [{lat, lon, name, art, gruppe, osm, offen}]
    property int ortGewaehlt: -1
    property bool standortSichtbar: false
    property real standortLat: 0
    property real standortLon: 0
    property real standortRichtung: -1   // degrees, -1 = unknown
    property real standortGenau: 0       // metres

    signal leerAngetippt()
    signal ortAngetippt(int index)
    signal gehalten(real lat, real lon)
    signal angetippt(real lat, real lon)     // only while waehlt
    property bool waehlt: false      // picking a point: taps report coordinates
    signal bewegt()                  // moved by the user

    property real ursprungX: mitteX - width / 2
    property real ursprungY: mitteY - height / 2
    property int kachelZoom: sparsam && zoom > minZoom ? zoom - 1 : zoom
    property int kachelGroesse: kachelZoom < zoom ? 512 : 256
    property int ersteX: Math.floor(ursprungX / kachelGroesse)
    property int ersteY: Math.floor(ursprungY / kachelGroesse)
    property int spalten: Math.ceil(width / kachelGroesse) + 1
    property int zeilen: Math.ceil(height / kachelGroesse) + 1
    property int kachelnJeAchse: Math.pow(2, kachelZoom)
    property real bezugX: 0
    property real bezugY: 0
    property variant strecken: []
    // Middle relative to the reference point, computed in double precision:
    // world pixels do not fit a float (qreal on ARM) exactly, at zoom 18 they
    // move in steps of 4. Only the driving view needs it, it glides.
    property real feinX: 0
    property real feinY: 0
    function fein(lat, lon) {
        feinX = K.lonZuX(lon, zoom) - bezugX
        feinY = K.latZuY(lat, zoom) - bezugY
    }
    property real meterJePixel: 156543.03 * Math.cos(mitteLat() * Math.PI / 180) / Math.pow(2, zoom)

    function mitteLat() { return K.yZuLat(mitteY, zoom) }
    function mitteLon() { return K.xZuLon(mitteX, zoom) }

    function neuBezug() {
        bezugX = Math.round(mitteX)
        bezugY = Math.round(mitteY)
        var s = K.strecken(linien, zoom)
        for (var i = 0; i < s.length; ++i) {
            s[i].x -= bezugX
            s[i].y -= bezugY
        }
        strecken = s
    }
    onLinienChanged: neuBezug()
    onMaxZoomChanged: if (zoom > maxZoom) zentrieren(mitteLat(), mitteLon(), maxZoom)

    function zentrieren(lat, lon, z) {
        zoom = Math.max(minZoom, Math.min(maxZoom, z))
        mitteX = K.lonZuX(lon, zoom)
        mitteY = K.latZuY(lat, zoom)
        // far from the reference point: new one (float precision)
        neuBezug()
        fein(lat, lon)
    }

    // keep the zoom, only move (navigation follows the position)
    function schieben(lat, lon) {
        mitteX = K.lonZuX(lon, zoom)
        mitteY = K.latZuY(lat, zoom)
        if (Math.abs(mitteX - bezugX) > 20000 || Math.abs(mitteY - bezugY) > 20000)
            neuBezug()
        fein(lat, lon)
    }

    // oben/unten: pixels covered by the search bar and the bottom panel;
    // the frame goes into the free part between them.
    function einpassen(r, rand, oben, unten) {
        if (!r || r.n < r.s || r.o < r.w || width <= 0)
            return false
        rand = rand || 60
        oben = oben === undefined ? 80 : oben
        unten = unten === undefined ? 80 : unten
        var frei = Math.max(120, height - oben - unten)
        var z = K.zoomFuer(r, width - rand, frei - rand, minZoom, Math.min(17, maxZoom))
        zoom = z
        mitteX = (K.lonZuX(r.w, z) + K.lonZuX(r.o, z)) / 2
        mitteY = (K.latZuY(r.n, z) + K.latZuY(r.s, z)) / 2 + (unten - oben) / 2
        neuBezug()
        return true
    }

    function zoomen(neu, ax, ay) {
        neu = Math.max(minZoom, Math.min(maxZoom, neu))
        if (neu === zoom)
            return
        var wx = ursprungX + ax, wy = ursprungY + ay
        var f = Math.pow(2, neu - zoom)
        mitteX = wx * f - (ax - width / 2)
        mitteY = wy * f - (ay - height / 2)
        zoom = neu
        neuBezug()
    }

    function punktX(lon) { return K.lonZuX(lon, zoom) - bezugX }
    function punktY(lat) { return K.latZuY(lat, zoom) - bezugY }

    Rectangle {
        anchors.fill: parent
        color: karte.kachelBasis !== "" ? "#e8e6e1" : "#dcdcd6"
    }

    Item {
        id: ebeneItem
        x: karte.eingebettet ? karte.width / 2 - karte.feinX : karte.bezugX - karte.ursprungX
        y: karte.eingebettet ? karte.height / 2 - karte.feinY : karte.bezugY - karte.ursprungY
        transform: Scale { id: zwick; origin.x: 0; origin.y: 0; xScale: 1; yScale: 1 }

        Repeater {
            model: karte.kachelBasis !== "" ? karte.spalten * karte.zeilen : 0
            // A tile; when it cannot be had (offline, or zoom 17+ beyond an
            // offline area's zoom 16) the coarser tile above it, enlarged:
            // "hoch" levels up, clipped to this tile's part of it.
            Item {
                id: kachel
                property int tx: karte.ersteX + (index % karte.spalten)
                property int ty: karte.ersteY + Math.floor(index / karte.spalten)
                property int wx: ((tx % karte.kachelnJeAchse) + karte.kachelnJeAchse) % karte.kachelnJeAchse
                property int hoch: 0
                property int f: Math.pow(2, hoch)
                property string schluessel: karte.ebene + "/" + karte.kachelZoom + "/" + wx + "/" + ty
                onSchluesselChanged: hoch = 0
                x: tx * karte.kachelGroesse - karte.bezugX
                y: ty * karte.kachelGroesse - karte.bezugY
                width: karte.kachelGroesse
                height: karte.kachelGroesse
                visible: ty >= 0 && ty < karte.kachelnJeAchse
                clip: hoch > 0
                Image {
                    x: -(kachel.wx % kachel.f) * karte.kachelGroesse
                    y: -(kachel.ty % kachel.f) * karte.kachelGroesse
                    width: karte.kachelGroesse * kachel.f
                    height: karte.kachelGroesse * kachel.f
                    asynchronous: true
                    smooth: karte.kachelGroesse > 256 || kachel.hoch > 0
                    source: kachel.visible ? karte.kachelBasis + "/" + karte.ebene + "/" + (karte.kachelZoom - kachel.hoch) + "/"
                                             + Math.floor(kachel.wx / kachel.f) + "/" + Math.floor(kachel.ty / kachel.f) + ".png" : ""
                    onStatusChanged: if (status === Image.Error && kachel.hoch < 8 && karte.kachelZoom - kachel.hoch > 0) kachel.hoch++
                }
            }
        }

        // lines: a white edge first, then the colour
        Repeater {
            model: karte.strecken
            Rectangle {
                x: modelData.x
                y: modelData.y - height / 2
                width: modelData.laenge + height / 2
                height: modelData.breite + 4
                radius: height / 2
                color: "#ffffff"
                opacity: 0.9
                smooth: true
                transformOrigin: Item.Left
                rotation: modelData.winkel
            }
        }
        Repeater {
            model: karte.strecken
            Rectangle {
                x: modelData.x
                y: modelData.y - height / 2
                width: modelData.laenge + height / 2
                height: modelData.breite
                radius: height / 2
                color: modelData.farbe
                smooth: true
                transformOrigin: Item.Left
                rotation: modelData.winkel
            }
        }

        // places: a dot in the colour of the group, the rim green when
        // open now, red when closed
        Repeater {
            model: karte.orte
            Rectangle {
                property bool gew: index === karte.ortGewaehlt
                width: gew ? 30 : 20; height: width; radius: width / 2
                x: karte.punktX(modelData.lon) - width / 2
                y: karte.punktY(modelData.lat) - height / 2
                z: gew ? 1 : 0
                color: K.gruppenFarbe(modelData.gruppe)
                border.width: modelData.offen === true || modelData.offen === false ? 3 : 2
                border.color: modelData.offen === true ? "#2ecc40" : (modelData.offen === false ? "#e8412f" : "white")
                smooth: true
                Text {
                    anchors.centerIn: parent
                    text: K.gruppenZeichen(modelData.gruppe)
                    color: "white"; font.pixelSize: parent.width * 0.55; font.bold: true
                }
            }
        }

        // start: green dot; destination and chosen place: pins
        Repeater {
            model: karte.marker
            Item {
                x: karte.punktX(modelData.lon)
                y: karte.punktY(modelData.lat)
                z: 2
                Rectangle {
                    visible: modelData.rolle === "start"
                    width: 22; height: 22; radius: 11
                    x: -11; y: -11
                    color: "white"; border.width: 5; border.color: K.GRUEN
                    smooth: true
                }
                Item {
                    visible: modelData.rolle !== "start"
                    Rectangle {      // the pin's point
                        width: 14; height: 14; x: -7; y: -16
                        rotation: 45; color: modelData.farbe; smooth: true
                    }
                    Rectangle {
                        width: 30; height: 30; radius: 15; x: -15; y: -42
                        color: modelData.farbe; border.width: 3; border.color: "white"; smooth: true
                        Rectangle { width: 10; height: 10; radius: 5; anchors.centerIn: parent; color: "white" }
                    }
                }
            }
        }

        // own position: accuracy halo, direction nose, blue dot
        Item {
            visible: karte.standortSichtbar
            x: karte.punktX(karte.standortLon)
            y: karte.punktY(karte.standortLat)
            z: 3
            Rectangle {
                property real r: Math.max(14, Math.min(400, karte.standortGenau / karte.meterJePixel))
                width: 2 * r; height: 2 * r; radius: r; x: -r; y: -r
                color: "#331a73e8"; border.width: 1; border.color: "#661a73e8"
                visible: karte.standortGenau > 0
                smooth: true
            }
            Item {
                visible: karte.standortRichtung >= 0
                rotation: karte.standortRichtung
                Rectangle {
                    width: 16; height: 16; x: -8; y: -22
                    rotation: 45; color: K.BLAU; smooth: true
                }
            }
            Rectangle {
                width: 24; height: 24; radius: 12; x: -12; y: -12
                color: K.BLAU; border.width: 4; border.color: "white"; smooth: true
            }
        }
    }

    PinchArea {
        id: zwicken
        anchors.fill: parent
        enabled: !karte.eingebettet
        property bool laeuft: false
        onPinchStarted: {
            laeuft = true
            zwick.origin.x = pinch.center.x - ebeneItem.x
            zwick.origin.y = pinch.center.y - ebeneItem.y
        }
        onPinchUpdated: {
            var s = Math.max(0.25, Math.min(4.0, pinch.scale))
            zwick.xScale = s
            zwick.yScale = s
        }
        onPinchFinished: {
            var s = zwick.xScale
            zwick.xScale = 1
            zwick.yScale = 1
            laeuft = false
            var stufen = Math.round(Math.log(s) / Math.LN2)
            if (stufen !== 0) {
                karte.zoomen(karte.zoom + stufen, pinch.center.x, pinch.center.y)
                karte.bewegt()
            }
        }

        MouseArea {
            id: maus
            anchors.fill: parent
            enabled: !karte.eingebettet
            property real letzteX
            property real letzteY
            property real weg: 0
            onPressed: { letzteX = mouse.x; letzteY = mouse.y; weg = 0 }
            onPositionChanged: {
                if (zwicken.laeuft) {
                    letzteX = mouse.x
                    letzteY = mouse.y
                    return
                }
                var dx = mouse.x - letzteX, dy = mouse.y - letzteY
                weg += Math.abs(dx) + Math.abs(dy)
                karte.mitteX -= dx
                karte.mitteY -= dy
                letzteX = mouse.x
                letzteY = mouse.y
                if (weg > 12)
                    karte.bewegt()
            }
            onClicked: {
                if (weg > 12)
                    return
                if (karte.waehlt) {
                    karte.angetippt(K.yZuLat(karte.ursprungY + mouse.y, karte.zoom),
                                    K.xZuLon(karte.ursprungX + mouse.x, karte.zoom))
                    return
                }
                // nearest place within 30 px
                var beste = -1, abst = 30 * 30
                for (var i = 0; i < karte.orte.length; ++i) {
                    var p = karte.orte[i]
                    var px = K.lonZuX(p.lon, karte.zoom) - karte.ursprungX
                    var py = K.latZuY(p.lat, karte.zoom) - karte.ursprungY
                    var d = (px - mouse.x) * (px - mouse.x) + (py - mouse.y) * (py - mouse.y)
                    if (d < abst) { abst = d; beste = i }
                }
                if (beste >= 0)
                    karte.ortAngetippt(beste)
                else
                    karte.leerAngetippt()
            }
            onDoubleClicked: { karte.zoomen(karte.zoom + 1, mouse.x, mouse.y); karte.bewegt() }
            onPressAndHold: {
                if (weg > 12)
                    return
                if (karte.waehlt) {
                    karte.angetippt(K.yZuLat(karte.ursprungY + mouse.y, karte.zoom),
                                    K.xZuLon(karte.ursprungX + mouse.x, karte.zoom))
                    return
                }
                karte.gehalten(K.yZuLat(karte.ursprungY + mouse.y, karte.zoom),
                               K.xZuLon(karte.ursprungX + mouse.x, karte.zoom))
            }
        }
    }

    Text {
        anchors { right: parent.right; bottom: parent.bottom; margins: 4 }
        visible: karte.kachelBasis !== "" && !karte.eingebettet
        text: karte.ebene === "topo" ? "© OpenStreetMap-Mitwirkende, SRTM | © OpenTopoMap (CC-BY-SA)"
                                     : "© OpenStreetMap-Mitwirkende"
        color: "#444444"
        font.pixelSize: 13
        Rectangle { anchors.fill: parent; anchors.margins: -2; z: -1; color: "#b3ffffff" }
    }
}
