.pragma library
// Navigation along a route: where on the line are we, what comes next.
// The route is the one from osm-dienst: linie [[lat,lon]...], schritte
// [{idx, ...}] with idx pointing into linie.

var L = null

function m(a, b) {
    var k = Math.cos((a[0] + b[0]) / 2 * Math.PI / 180)
    var dx = (b[1] - a[1]) * k * 111320, dy = (b[0] - a[0]) * 110540
    return Math.sqrt(dx * dx + dy * dy)
}

function laden(route) {
    var p = route.linie
    var kum = [0]
    for (var i = 1; i < p.length; ++i)
        kum.push(kum[i - 1] + m(p[i - 1], p[i]))
    L = { p: p, kum: kum, schritte: route.schritte, gesamt: kum[kum.length - 1] || 1,
          dauer: route.dauer, seg: 0, gemeldet: -1, gesagt: {},
          auf: route.auf, profil: route.profil || [] }
}

function leeren() { L = null }

// nearest point on segment i to (lat, lon): {d (m), t (0..1)}
function aufSegment(i, lat, lon) {
    var a = L.p[i], b = L.p[i + 1]
    var k = Math.cos(lat * Math.PI / 180)
    var ax = a[1] * k * 111320, ay = a[0] * 110540
    var bx = b[1] * k * 111320, by = b[0] * 110540
    var px = lon * k * 111320, py = lat * 110540
    var dx = bx - ax, dy = by - ay
    var l2 = dx * dx + dy * dy
    var t = l2 > 0 ? ((px - ax) * dx + (py - ay) * dy) / l2 : 0
    t = Math.max(0, Math.min(1, t))
    var qx = ax + t * dx, qy = ay + t * dy
    return { d: Math.sqrt((px - qx) * (px - qx) + (py - qy) * (py - qy)), t: t }
}

// {abweichung, entlang, naechster (step index or -1), bis (m to it), rest, restZeit}
function fortschritt(lat, lon) {
    if (!L || L.p.length < 2)
        return null
    var n = L.p.length - 1
    var beste = { d: 1e12, i: 0, t: 0 }
    var von = Math.max(0, L.seg - 3), bis = Math.min(n - 1, L.seg + 200)
    for (var durchgang = 0; durchgang < 2; ++durchgang) {
        for (var i = von; i <= bis; ++i) {
            var s = aufSegment(i, lat, lon)
            if (s.d < beste.d)
                beste = { d: s.d, i: i, t: s.t }
        }
        // far off the expected part: search the whole line once
        if (beste.d < 80 || (von === 0 && bis === n - 1))
            break
        von = 0; bis = n - 1
    }
    L.seg = beste.i
    var seglen = L.kum[beste.i + 1] - L.kum[beste.i]
    var entlang = L.kum[beste.i] + beste.t * seglen
    var naechster = -1
    for (var k = 0; k < L.schritte.length; ++k) {
        var st = L.schritte[k]
        if (st.idx > beste.i || (st.idx === beste.i + 1) || (k === L.schritte.length - 1 && L.kum[st.idx] > entlang)) {
            if (st.art === "start" && k === 0 && entlang > 5)
                continue
            // going straight on is no turn: show the next real one
            if ((st.art === "weiter" || st.art === "start") && k < L.schritte.length - 1)
                continue
            naechster = k
            break
        }
    }
    var bisSchritt = naechster >= 0 ? Math.max(0, L.kum[L.schritte[naechster].idx] - entlang) : 0
    var rest = Math.max(0, L.gesamt - entlang)
    return { abweichung: beste.d, entlang: entlang, naechster: naechster, bis: bisSchritt,
             rest: rest, restZeit: L.dauer * rest / L.gesamt,
             punkt: punktBei(entlang), kurs: kursBei(entlang), restAuf: restAnstieg(entlang) }
}

// the segment that contains the distance (m from the start)
function segmentBei(weg) {
    var a = 0, b = L.kum.length - 1
    while (b - a > 1) {
        var c = (a + b) >> 1
        if (L.kum[c] <= weg) a = c; else b = c
    }
    return a
}

function punktBei(weg) {
    weg = Math.max(0, Math.min(L.gesamt, weg))
    var i = segmentBei(weg), l = L.kum[i + 1] - L.kum[i]
    var t = l > 0 ? (weg - L.kum[i]) / l : 0
    return [L.p[i][0] + t * (L.p[i + 1][0] - L.p[i][0]), L.p[i][1] + t * (L.p[i + 1][1] - L.p[i][1])]
}

// direction of travel (degrees), over the next metres so that small kinks
// of the line do not throw the map about
function kursBei(weg) {
    var a = punktBei(Math.min(weg, L.gesamt - 2)), b = punktBei(weg + 12)
    var k = Math.cos(a[0] * Math.PI / 180)
    var g = Math.atan2((b[1] - a[1]) * k, b[0] - a[0]) * 180 / Math.PI
    return g < 0 ? g + 360 : g
}

// climbing still to do (m), null when the route has no heights
function restAnstieg(weg) {
    var h = L.profil, n = h.length
    if (n < 2 || L.auf === null || L.auf === undefined) return null
    var ab = weg / L.gesamt * (n - 1), alles = 0, rest = 0
    for (var i = 1; i < n; ++i) {
        var d = Math.max(0, h[i] - h[i - 1])
        alles += d
        rest += d * Math.max(0, Math.min(1, i - ab))
    }
    return alles > 0 ? Math.round(L.auf * rest / alles) : 0
}

// the part of the line around the position, for drawing at close range
function ausschnitt(weg, zurueck, voraus, hoechstens) {
    if (!L) return []
    var i = segmentBei(Math.max(0, weg - zurueck)), aus = []
    for (; i < L.p.length && aus.length < hoechstens; ++i) {
        aus.push(L.p[i])
        if (L.kum[i] > weg + voraus) break
    }
    return aus
}

// Which sentence is due now? "" or a file name of ansagen/<language>/.
//   ferne   announcement distances, farthest first
//   nah     metres before the turn at which "now" comes
function ansage(f, schritt, ferne, nah) {
    if (!L || !schritt) return ""
    var was = satz(schritt), k = f.naechster
    if (was === "") return ""
    var schon = L.gesagt[k] === undefined ? 1e9 : L.gesagt[k]
    if (f.bis <= nah) {
        if (schon === 0) return ""
        L.gesagt[k] = 0
        return was === "ziel" ? "" : was + "_0"
    }
    for (var i = 0; i < ferne.length; ++i) {
        var d = ferne[i]
        if (d < schon && f.bis <= d * 1.05 && f.bis >= d * 0.75) {
            L.gesagt[k] = d
            return was + "_" + d
        }
    }
    return ""
}

// the sentence again, for the distance there is now
function wiederholung(f, schritt) {
    var was = satz(schritt)
    if (was === "" || f.bis > 650) return "folgen"
    var b = f.bis > 350 ? 500 : (f.bis > 150 ? 200 : (f.bis > 75 ? 100 : (f.bis > 30 ? 50 : 0)))
    return was === "ziel" && b === 0 ? "ziel_50" : was + "_" + b
}

function satz(s) {
    if (!s) return ""
    if (s.art === "ziel") return "ziel"
    if (s.art === "wenden") return "wenden"
    if (s.art === "kreisel") return s.ausfahrt > 0 && s.ausfahrt < 9 ? "kreisel" + s.ausfahrt : (s.pfeil ? "" : "kreisel")
    if (s.art === "faehre" || s.art === "treppe") return s.art
    if (s.art !== "abbiegen" || typeof s.pfeil !== "number") return ""
    var g = Math.abs(s.pfeil), seite = s.pfeil < 0 ? "links" : "rechts"
    return (g < 40 ? "halten_" : (g < 70 ? "leicht_" : (g > 115 ? "scharf_" : ""))) + seite
}

// Number of the turn picture. The numbers are those of Nokia Drive, whose
// pictures are used when that app is on the phone; ours have the same.
function bild(s) {
    if (!s) return 1
    if (s.art === "ziel" || s.art === "zwischenziel") return 43
    if (s.art === "faehre") return 44
    if (s.art === "wenden") return s.pfeil < 0 ? 3 : 2
    if (s.art === "kreisel" && s.ausfahrt > 0) return 17 + Math.min(12, s.ausfahrt)
    var w = typeof s.pfeil === "number" ? s.pfeil : 0, g = Math.abs(w)
    if (g < 15) return 1
    var r = g < 40 ? 4 : (g < 70 ? 5 : (g > 115 ? 7 : 6))
    return w > 0 ? r : r + 4
}

// true once per step: the moment to buzz before a turn
function meldenFuer(k) {
    if (!L || k === L.gemeldet)
        return false
    L.gemeldet = k
    return true
}
