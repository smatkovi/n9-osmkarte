.pragma library
// Map maths (Web Mercator in world pixels of a zoom level) and texts.

var KACHEL = 256
var BLAU = "#1a73e8"       // route, own position
var GRUEN = "#2e9d4f"      // start
var ROT = "#e8412f"        // destination
var ORANGE = "#f39200"     // a chosen place

function welt(z) { return KACHEL * Math.pow(2, z) }
function lonZuX(lon, z) { return (lon + 180) / 360 * welt(z) }
function latZuY(lat, z) {
    var r = lat * Math.PI / 180
    return (1 - Math.log(Math.tan(r) + 1 / Math.cos(r)) / Math.PI) / 2 * welt(z)
}
function xZuLon(x, z) { return x / welt(z) * 360 - 180 }
function yZuLat(y, z) {
    var n = Math.PI - 2 * Math.PI * y / welt(z)
    return 180 / Math.PI * Math.atan(0.5 * (Math.exp(n) - Math.exp(-n)))
}

// zoom level at which {n,s,w,o} fits into breite x hoehe
function zoomFuer(r, breite, hoehe, minZ, maxZ) {
    for (var z = maxZ; z > minZ; --z) {
        var bx = lonZuX(r.o, z) - lonZuX(r.w, z)
        var by = latZuY(r.s, z) - latZuY(r.n, z)
        if (bx <= breite && by <= hoehe)
            return z
    }
    return minZ
}

// segments for the map: each one becomes a rotated rectangle (no Canvas in QML 1)
function strecken(linien, z) {
    var aus = []
    for (var i = 0; i < linien.length; ++i) {
        var l = linien[i], p = l.punkte
        for (var j = 1; j < p.length; ++j) {
            var x1 = lonZuX(p[j - 1][1], z), y1 = latZuY(p[j - 1][0], z)
            var x2 = lonZuX(p[j][1], z), y2 = latZuY(p[j][0], z)
            var dx = x2 - x1, dy = y2 - y1
            var len = Math.sqrt(dx * dx + dy * dy)
            if (len < 0.5)
                continue
            aus.push({ x: x1, y: y1, laenge: len, winkel: Math.atan2(dy, dx) * 180 / Math.PI,
                       farbe: l.farbe, breite: l.breite || 7 })
        }
    }
    return aus
}

function rahmenUm(punkte) {
    var r = { n: -90, s: 90, w: 180, o: -180 }
    for (var i = 0; i < punkte.length; ++i) {
        var p = punkte[i]
        r.n = Math.max(r.n, p[0]); r.s = Math.min(r.s, p[0])
        r.w = Math.min(r.w, p[1]); r.o = Math.max(r.o, p[1])
    }
    return r
}

// distance in metres (equirectangular, fine for the distances on screen)
function meter(lat1, lon1, lat2, lon2) {
    var k = Math.cos((lat1 + lat2) / 2 * Math.PI / 180)
    var dx = (lon2 - lon1) * k * 111320, dy = (lat2 - lat1) * 110540
    return Math.sqrt(dx * dx + dy * dy)
}

// direction from 1 to 2 in degrees (0 north, 90 east)
function richtung(lat1, lon1, lat2, lon2) {
    var k = Math.cos((lat1 + lat2) / 2 * Math.PI / 180)
    var w = Math.atan2((lon2 - lon1) * k, lat2 - lat1) * 180 / Math.PI
    return (w + 360) % 360
}

function entfernung(m) {
    if (m === null || m === undefined) return ""
    if (m < 50) return Math.round(m) + " m"
    if (m < 1000) return Math.round(m / 10) * 10 + " m"
    if (m < 10000) return (m / 1000).toFixed(1).replace(".", ",") + " km"
    return Math.round(m / 1000) + " km"
}

function dauer(s) {
    var min = Math.round(s / 60)
    if (min < 60) return min + " min"
    var h = Math.floor(min / 60)
    return h + " h " + (min % 60 < 10 ? "0" : "") + (min % 60) + " min"
}

function uhr(sekundenAbJetzt) {
    var d = new Date(new Date().getTime() + sekundenAbJetzt * 1000)
    return Qt.formatTime(d, "hh:mm")
}

var ARTEN = { fuss: "Zu Fuß", rad: "Fahrrad", auto: "Auto", oev: "Öffis" }

// public transport: the line's own colour, else one per kind
var OEV = { bus: "#00838f", tram: "#c62828", ubahn: "#1565c0", sbahn: "#2e7d32", zug: "#6d4c41",
            faehre: "#0277bd", seilbahn: "#ef6c00", flug: "#455a64", sonst: "#555555" }
function oevFarbe(b) { return b.farbe ? b.farbe : (OEV[b.art] || OEV.sonst) }

// unix seconds -> "14:05", with the day when it is not today
function zeitpunkt(t) {
    var d = new Date(t * 1000), heute = new Date()
    var uhr = Qt.formatTime(d, "hh:mm")
    if (d.toDateString() === heute.toDateString()) return uhr
    var morgen = new Date(heute.getTime() + 86400000)
    if (d.toDateString() === morgen.toDateString()) return "morgen " + uhr
    return Qt.formatDate(d, "d.M.") + " " + uhr
}
function uhrzeit(t) { return Qt.formatTime(new Date(t * 1000), "hh:mm") }
// "+3" for a delay of three minutes, "" when on time or unknown
function verspaetung(ist, plan) {
    var m = Math.round((ist - plan) / 60)
    return m > 0 ? "+" + m : (m < 0 ? "" + m : "")
}

var GRUPPEN = [
    { id: "essen", name: "Lokale", farbe: "#e67e22", zeichen: "L" },
    { id: "einkauf", name: "Geschäfte", farbe: "#7b4fd6", zeichen: "G" },
    { id: "unterkunft", name: "Unterkünfte", farbe: "#8d5a3b", zeichen: "U" },
    { id: "nuetzlich", name: "Nützliches", farbe: "#00897b", zeichen: "N" },
    { id: "sehenswert", name: "Sehenswertes", farbe: "#2e7d32", zeichen: "S" },
    { id: "verkehr", name: "Verkehr", farbe: "#1565c0", zeichen: "V" }
]
function gruppe(id) {
    for (var i = 0; i < GRUPPEN.length; ++i)
        if (GRUPPEN[i].id === id) return GRUPPEN[i]
    return { id: id, name: id, farbe: "#607d8b", zeichen: "?" }
}
function gruppenFarbe(id) { return gruppe(id).farbe }
function gruppenZeichen(id) { return gruppe(id).zeichen }
