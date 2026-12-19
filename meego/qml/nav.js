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
          dauer: route.dauer, seg: 0, gemeldet: -1 }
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
            naechster = k
            break
        }
    }
    var bisSchritt = naechster >= 0 ? Math.max(0, L.kum[L.schritte[naechster].idx] - entlang) : 0
    var rest = Math.max(0, L.gesamt - entlang)
    return { abweichung: beste.d, entlang: entlang, naechster: naechster, bis: bisSchritt,
             rest: rest, restZeit: L.dauer * rest / L.gesamt }
}

// true once per step: the moment to buzz before a turn
function meldenFuer(k) {
    if (!L || k === L.gemeldet)
        return false
    L.gemeldet = k
    return true
}
