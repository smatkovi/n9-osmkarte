//! The route search on the phone: BRouter's way of costing (StdPath:
//! costfactor per metre, turn cost by angle, elevation buffers with
//! up/downhill costs, initial costs when the way class changes, node
//! costs, turn restrictions) with an A* over the links. A port of the
//! essential parts of btools.router (BRouter, MIT licence).

use super::daten::{abstand, aus_id, id, Graph, Tags};
use super::profil::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::rc::Rc;

const KEIN: u32 = u32::MAX;
const ZIEL_KNOTEN: u32 = u32::MAX - 1;

/// how a path got to its node
#[derive(Clone, Copy)]
enum Schritt {
    /// along kante k of node `von`
    Kante(u32, u16),
    /// from the start point along the partial link to its end
    Start(bool),
    /// from node `von` along kante k, ending at the destination point
    Ziel(u32, u16),
    /// start and destination on the same link
    Direkt,
}

#[derive(Clone)]
struct Pfad {
    kosten: i32,
    knoten: u32,
    /// id of the node before (or of the start point)
    von_id: u64,
    schritt: Schritt,
    vor: u32,
    selev: i16,
    /// the last point before `knoten` (for the turn angle)
    origin: (i32, i32),
    last_classifier: f32,
    last_initialcost: f32,
    prio: i32,
    ehbd: i32,
    ehbu: i32,
    updiv: i32,
    downdiv: i32,
    luft: i32,
}

impl Pfad {
    fn hoehen_korrektur(&self) -> i32 {
        (if self.downdiv > 0 { self.ehbd / self.downdiv } else { 0 }) + (if self.updiv > 0 { self.ehbu / self.updiv } else { 0 })
    }
    fn sicher_schlechter(&self, p: &Pfad) -> bool {
        let mut c = p.kosten;
        if p.downdiv > 0 {
            let d = p.ehbd / p.downdiv - if self.downdiv > 0 { self.ehbd / self.downdiv } else { 0 };
            if d > 0 {
                c += d;
            }
        }
        if p.updiv > 0 {
            let d = p.ehbu / p.updiv - if self.updiv > 0 { self.ehbu / self.updiv } else { 0 };
            if d > 0 {
                c += d;
            }
        }
        self.kosten > c
    }
}

struct Regeln {
    fuss: bool,
    rad: bool,
    auto: bool,
    verbote: bool,
    puffer: i32,
    maxpuffer: i32,
    pufferabbau: i32,
    fang: f64,
    max_tempo: f64,
    s_c_x: f64,
    c_r: f64,
    leistung: f64,
    masse: f64,
}

/// A point on the street network next to a wanted position.
#[derive(Clone)]
struct Treffer {
    /// the link in way direction: from n1 to n2 (node indices)
    n1: u32,
    n2: u32,
    tags: Tags,
    /// all points n1 .. n2 and where the position falls: after point `seg`
    punkte: Vec<(i32, i32, i16)>,
    seg: usize,
    kreuz: (i32, i32, i16),
}

pub struct Ergebnis {
    pub punkte: Vec<(f64, f64)>,
    pub hoehen: Vec<f64>,
    pub laenge: f64,
    pub dauer: f64,
    /// (index into punkte, text, kind, arrow)
    pub schritte: Vec<(usize, String, &'static str, Option<f64>)>,
    pub knoten_besucht: usize,
}

pub struct Router {
    pub g: Graph,
    pub p: Profil,
    r: Regeln,
}

fn winkel(lon0: i32, lat0: i32, lon1: i32, lat1: i32, lon2: i32, lat2: i32) -> (f64, f64) {
    let (kx, ky) = super::daten::massstab(lat1);
    let dx10 = (lon1 - lon0) as f64 * kx;
    let dy10 = (lat1 - lat0) as f64 * ky;
    let dx21 = (lon2 - lon1) as f64 * kx;
    let dy21 = (lat2 - lat1) as f64 * ky;
    let dd = ((dx10 * dx10 + dy10 * dy10) * (dx21 * dx21 + dy21 * dy21)).sqrt();
    if dd == 0.0 {
        return (0.0, 1.0);
    }
    let sinp = (dy10 * dx21 - dx10 * dy21) / dd;
    let cosp = (dy10 * dy21 + dx10 * dx21) / dd;
    // the exact angle; BRouter approximates it, the cost uses the cosine
    (sinp.atan2(cosp).to_degrees(), cosp)
}

impl Router {
    pub fn neu(g: Graph, p: Profil) -> Router {
        let fuss = p.global("validForFoot", 0.0) != 0.0;
        let rad = p.global("validForBikes", 0.0) != 0.0;
        let auto = p.global("validForCars", 0.0) != 0.0;
        let r = Regeln {
            fuss, rad, auto,
            verbote: p.global("considerTurnRestrictions", if fuss { 0.0 } else { 1.0 }) != 0.0,
            puffer: (p.global("elevationpenaltybuffer", 5.0) * 1e6) as i32,
            maxpuffer: (p.global("elevationmaxbuffer", 10.0) * 1e6) as i32,
            pufferabbau: (p.global("elevationbufferreduce", 0.0) * 1e4) as i32,
            fang: p.global("waypointCatchingRange", 250.0) as f64,
            max_tempo: p.global("maxSpeed", if fuss { 6.0 } else { 45.0 }) as f64 / 3.6,
            s_c_x: p.global("S_C_x", 0.5 * 0.45) as f64,
            c_r: p.global("C_r", 0.01) as f64,
            leistung: p.global("bikerPower", 100.0) as f64,
            masse: p.global("totalMass", 90.0) as f64,
        };
        Router { g, p, r }
    }

    fn befahrbar(&mut self, tags: &Tags) -> bool {
        self.p.weg(tags, false)[COSTFACTOR] < 9999.0 || self.p.weg(tags, true)[COSTFACTOR] < 9999.0
    }

    /// the nearest usable link to (ilon, ilat)
    fn fangen(&mut self, lon: i32, lat: i32) -> Result<Treffer, String> {
        let (zx, zy) = super::daten::zelle_von(lon, lat);
        let mut da = false;
        for dx in -1..=1 {
            for dy in -1..=1 {
                da |= self.g.zelle((zx + dx, zy + dy));
            }
        }
        if !da {
            return Err("Hier sind keine Wegedaten gespeichert".into());
        }
        let mut best: Option<(f64, Treffer)> = None;
        let mut kandidaten: Vec<u32> = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(l) = self.g.in_zelle.get(&(zx + dx, zy + dy)) {
                    kandidaten.extend(l.iter().copied());
                }
            }
        }
        for a in kandidaten {
            let a = a as usize;
            let (alon, alat) = (self.g.knoten[a].ilon, self.g.knoten[a].ilat);
            // a quick look: nodes more than ~3 km away cannot matter
            if (alon - lon).abs() > 60_000 || (alat - lat).abs() > 30_000 {
                continue;
            }
            for k in 0..self.g.knoten[a].kanten.len() {
                let (rueck, tags) = {
                    let e = &self.g.knoten[a].kanten[k];
                    (e.rueck, e.tags.clone())
                };
                let tags = match tags { Some(t) if !rueck => t, _ => continue };
                if !self.befahrbar(&tags) {
                    continue;
                }
                let mut pkt = vec![(alon, alat, self.g.knoten[a].selev)];
                pkt.extend(self.g.kantenpunkte(a as u32, k));
                for s in 0..pkt.len() - 1 {
                    let (p1, p2) = (pkt[s], pkt[s + 1]);
                    let (kx, ky) = super::daten::massstab(lat);
                    let (ax, ay) = ((p1.0 - lon) as f64 * kx, (p1.1 - lat) as f64 * ky);
                    let (bx, by) = ((p2.0 - lon) as f64 * kx, (p2.1 - lat) as f64 * ky);
                    let (dx, dy) = (bx - ax, by - ay);
                    let l2 = dx * dx + dy * dy;
                    let t = if l2 > 0.0 { (-(ax * dx + ay * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
                    let (qx, qy) = (ax + t * dx, ay + t * dy);
                    let d = (qx * qx + qy * qy).sqrt();
                    if best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                        let ziel = self.g.knoten[a].kanten[k].ziel;
                        let n2 = match self.g.knoten(ziel) { Some(z) => z, None => continue };
                        let ele = if p1.2 == i16::MIN || p2.2 == i16::MIN { i16::MIN } else { (p1.2 as f64 * (1.0 - t) + p2.2 as f64 * t) as i16 };
                        let kreuz = (p1.0 + ((p2.0 - p1.0) as f64 * t).round() as i32, p1.1 + ((p2.1 - p1.1) as f64 * t).round() as i32, ele);
                        best = Some((d, Treffer { n1: a as u32, n2, tags: tags.clone(), punkte: pkt.clone(), seg: s, kreuz }));
                    }
                }
            }
        }
        match best {
            Some((d, t)) if d <= self.r.fang.max(250.0) => Ok(t),
            Some((d, _)) => Err(format!("Kein Weg näher als {:.0} m", d)),
            None => Err("Kein Weg in der Nähe".into()),
        }
    }

    /// Walks a way over the given points (the first is where we stand)
    /// and adds the cost to p, BRouter's OsmPath.addAddionalPenalty +
    /// StdPath.processWaySection. False = not allowed.
    fn gehen(&mut self, p: &mut Pfad, tags: &Tags, rueck: bool, pkt: &[(i32, i32, i16)], von_knoten: Option<u32>, start: bool) -> bool {
        let w = self.p.weg(tags, rueck);
        let costfactor = w[COSTFACTOR];
        if costfactor >= 9999.0 {
            return false;
        }
        let backbone = p.kosten == 0 && w[ISTRAFFICBACKBONE] > 0.0;
        let last_prio = p.prio;
        p.prio = w[PRIORITYCLASSIFIER] as i32;
        let neu_class = w[INITIALCLASSIFIER];
        let neu_init = w[INITIALCOST];
        let diff = neu_class - p.last_classifier;
        if neu_class != 0.0 && p.last_classifier != 0.0 && (diff > 0.0005 || diff < -0.0005) {
            if neu_init >= 1_000_000.0 {
                return false;
            }
            p.kosten += neu_init as i32;
        }
        p.last_classifier = neu_class;
        p.last_initialcost = neu_init;
        // destination-only ways (classifiermask 64) are left out here:
        // the offline areas are cities, the case is rare

        let (mut lon0, mut lat0) = if start { (-1, -1) } else { p.origin };
        let (mut lon1, mut lat1, mut ele1) = (pkt[0].0, pkt[0].1, p.selev);
        for (ns, &(lon2, lat2, ele2o)) in pkt.iter().enumerate().skip(1) {
            let ist_start = lon0 == -1 && lat0 == -1;
            if ns == 1 && self.r.verbote && !ist_start {
                if let Some(v) = von_knoten {
                    let verbote = &self.g.knoten[v as usize].verbote;
                    if !verbote.is_empty() && abbiegen_verboten(verbote, (lon0, lat0), (lon2, lat2), self.r.rad || self.r.fuss, self.r.auto) {
                        return false;
                    }
                }
            }
            let dist = abstand(lon1, lat1, lon2, lat2).round().max(if lon1 == lon2 && lat1 == lat2 { 0.0 } else { 1.0 }) as i32;
            if ist_start {
                lon0 = lon1 - (lon2 - lon1);
                lat0 = lat1 - (lat2 - lat1);
            }
            let (_winkel, cosw) = winkel(lon0, lat0, lon1, lat1, lon2, lat2);
            let ele2 = if ele2o == i16::MIN { ele1 } else { ele2o };
            let delta_h = if ele1 != i16::MIN { (ele2 as f64 - ele1 as f64) / 4.0 } else { 0.0 };
            let mut c = self.abschnitt(p, &w, dist, delta_h, cosw);
            if c < 0.0 || c + p.kosten as f64 >= 2e9 {
                return false;
            }
            if backbone {
                c = 0.0;
            }
            p.kosten += c as i32;
            lon0 = lon1;
            lat0 = lat1;
            lon1 = lon2;
            lat1 = lat2;
            ele1 = ele2;
        }
        let _ = last_prio;
        p.origin = (lon0, lat0);
        p.selev = ele1;
        true
    }

    fn abschnitt(&self, p: &mut Pfad, w: &[f32], dist: i32, delta_h: f64, cosw: f64) -> f64 {
        let r = &self.r;
        let uphillcutoff = w[UPHILLCUTOFF] * 10000.0;
        let downhillcutoff = w[DOWNHILLCUTOFF] * 10000.0;
        let uphillmaxslope = w[UPHILLMAXSLOPE] * 10000.0;
        let downhillmaxslope = w[DOWNHILLMAXSLOPE] * 10000.0;
        let cf = w[COSTFACTOR];
        let cfup = if w[UPHILLCOSTFACTOR] == 0.0 { cf } else { w[UPHILLCOSTFACTOR] };
        let cfdown = if w[DOWNHILLCOSTFACTOR] == 0.0 { cf } else { w[DOWNHILLCOSTFACTOR] };
        p.downdiv = w[DOWNHILLCOST] as i32;
        if p.downdiv > 0 {
            p.downdiv = 1_000_000 / p.downdiv;
        }
        let mut downmaxdiv = w[DOWNHILLMAXSLOPECOST] as i32;
        downmaxdiv = if downmaxdiv > 0 { 1_000_000 / downmaxdiv } else { p.downdiv };
        p.updiv = w[UPHILLCOST] as i32;
        if p.updiv > 0 {
            p.updiv = 1_000_000 / p.updiv;
        }
        let mut upmaxdiv = w[UPHILLMAXSLOPECOST] as i32;
        upmaxdiv = if upmaxdiv > 0 { 1_000_000 / upmaxdiv } else { p.updiv };

        let turncost = ((1.0 - cosw) * w[TURNCOST] as f64 + 0.2) as i32;
        let mut cost = turncost as f64;
        let dh = (1_000_000.0 * delta_h) as i32;
        p.ehbd = p.ehbd.saturating_add((-dh as f32 - dist as f32 * downhillcutoff) as i32);
        p.ehbu = p.ehbu.saturating_add((dh as f32 - dist as f32 * uphillcutoff) as i32);
        let mut downweight = 0f32;
        if p.ehbd > r.puffer {
            downweight = 1.0;
            let mut excess = p.ehbd - r.puffer;
            let mut reduce = dist.saturating_mul(r.pufferabbau);
            if reduce > excess {
                downweight = excess as f32 / reduce as f32;
                reduce = excess;
            }
            excess = p.ehbd - r.maxpuffer;
            if reduce < excess {
                reduce = excess;
            }
            p.ehbd -= reduce;
            let mut ec = 0f32;
            if p.downdiv > 0 {
                ec += (reduce as f32).min(dist as f32 * downhillmaxslope) / p.downdiv as f32;
            }
            if downmaxdiv > 0 {
                ec += (reduce as f32 - dist as f32 * downhillmaxslope).max(0.0) / downmaxdiv as f32;
            }
            if ec > 0.0 {
                cost += ec as f64;
            }
        } else if p.ehbd < 0 {
            p.ehbd = 0;
        }
        let mut upweight = 0f32;
        if p.ehbu > r.puffer {
            upweight = 1.0;
            let mut excess = p.ehbu - r.puffer;
            let mut reduce = dist.saturating_mul(r.pufferabbau);
            if reduce > excess {
                upweight = excess as f32 / reduce as f32;
                reduce = excess;
            }
            excess = p.ehbu - r.maxpuffer;
            if reduce < excess {
                reduce = excess;
            }
            p.ehbu -= reduce;
            let mut ec = 0f32;
            if p.updiv > 0 {
                ec += (reduce as f32).min(dist as f32 * uphillmaxslope) / p.updiv as f32;
            }
            if upmaxdiv > 0 {
                ec += (reduce as f32 - dist as f32 * uphillmaxslope).max(0.0) / upmaxdiv as f32;
            }
            if ec > 0.0 {
                cost += ec as f64;
            }
        } else if p.ehbu < 0 {
            p.ehbu = 0;
        }
        let costfactor = cfup * upweight + cf * (1.0 - upweight - downweight) + cfdown * downweight;
        cost + (dist as f32 * costfactor + 0.5) as f64
    }

    /// node costs at the end of a link (barriers, ...); None = not passable
    fn knotenkosten(&mut self, knoten: u32, w: &[f32]) -> Option<i32> {
        let tags = self.g.knoten[knoten as usize].tags.clone()?;
        let zugang = w[NODEACCESSGRANTED] != 0.0;
        let c = self.p.knoten(&tags, zugang, w);
        if c >= 1_000_000.0 { None } else { Some(c as i32) }
    }

    pub fn suchen(&mut self, von: (f64, f64), nach: (f64, f64), max_knoten: usize) -> Result<Ergebnis, String> {
        // weight of the straight-line distance: 1 finds the cheapest route,
        // more is faster and a little less exact (BRouter's pass1coefficient)
        // (measured across Vienna: 1.3 gives brouter.de's route with a
        // fifth to a tenth of the work of 1.0)
        let faktor: f64 = std::env::var("OK_FAKTOR").ok().and_then(|x| x.parse().ok()).unwrap_or(1.3);
        let (slon, slat) = (super::daten::ilon(von.1), super::daten::ilat(von.0));
        let (zlon, zlat) = (super::daten::ilon(nach.1), super::daten::ilat(nach.0));
        let start = self.fangen(slon, slat).map_err(|e| format!("Start: {}", e))?;
        let ziel = self.fangen(zlon, zlat).map_err(|e| format!("Ziel: {}", e))?;
        let ziel_ids = (self.kid(ziel.n1), self.kid(ziel.n2));

        let mut pfade: Vec<Pfad> = Vec::new();
        let mut offen: BinaryHeap<Reverse<(i32, u32)>> = BinaryHeap::new();
        let mut halter: HashMap<(u64, u64), Vec<u32>> = HashMap::new();
        // links done with (BRouter unlinks them): never entered again
        let mut erledigt: std::collections::HashSet<(u64, u64)> = std::collections::HashSet::new();
        let leer = Pfad {
            kosten: 0, knoten: KEIN, von_id: id(start.kreuz.0, start.kreuz.1), schritt: Schritt::Direkt, vor: KEIN,
            selev: start.kreuz.2, origin: (-1, -1), last_classifier: 0.0, last_initialcost: 0.0, prio: 0,
            ehbd: 0, ehbu: 0, updiv: 0, downdiv: 0, luft: 0,
        };
        // from the start point to both ends of its link
        for vorwaerts in [true, false] {
            let mut pkt: Vec<(i32, i32, i16)> = vec![start.kreuz];
            if vorwaerts {
                pkt.extend(start.punkte[start.seg + 1..].iter().cloned());
            } else {
                pkt.extend(start.punkte[..=start.seg].iter().rev().cloned());
            }
            let ende = if vorwaerts { start.n2 } else { start.n1 };
            let mut p = leer.clone();
            p.schritt = Schritt::Start(vorwaerts);
            if !self.gehen(&mut p, &start.tags, !vorwaerts, &pkt, None, true) {
                continue;
            }
            let w = self.p.weg(&start.tags, !vorwaerts);
            match self.knotenkosten(ende, &w) {
                Some(c) => p.kosten += c,
                None if self.g.knoten[ende as usize].tags.is_some() => continue,
                None => {}
            }
            p.knoten = ende;
            p.von_id = self.kid(if vorwaerts { start.n1 } else { start.n2 });
            let (elon, elat) = (self.g.knoten[ende as usize].ilon, self.g.knoten[ende as usize].ilat);
            p.luft = abstand(elon, elat, zlon, zlat) as i32;
            let schluessel = (p.von_id, self.kid(ende));
            let i = pfade.len() as u32;
            offen.push(Reverse((p.kosten + (p.luft as f64 * faktor) as i32, i)));
            pfade.push(p);
            halter.entry(schluessel).or_default().push(i);
        }
        // start and destination on the same link
        if start.n1 == ziel.n1 && start.n2 == ziel.n2 {
            let vorwaerts = (ziel.seg, abstand(start.punkte[ziel.seg].0, start.punkte[ziel.seg].1, ziel.kreuz.0, ziel.kreuz.1))
                >= (start.seg, abstand(start.punkte[start.seg].0, start.punkte[start.seg].1, start.kreuz.0, start.kreuz.1));
            let mut pkt = vec![start.kreuz];
            if vorwaerts {
                pkt.extend(start.punkte[start.seg + 1..=ziel.seg].iter().cloned());
            } else {
                pkt.extend(start.punkte[ziel.seg + 1..=start.seg].iter().rev().cloned());
            }
            pkt.push(ziel.kreuz);
            let mut p = leer.clone();
            p.schritt = Schritt::Direkt;
            if self.gehen(&mut p, &start.tags, !vorwaerts, &pkt, None, true) {
                p.knoten = ZIEL_KNOTEN;
                let i = pfade.len() as u32;
                offen.push(Reverse((p.kosten, i)));
                pfade.push(p);
            }
        }

        let mut besucht = 0usize;
        while let Some(Reverse((_, pi))) = offen.pop() {
            if pfade[pi as usize].knoten == ZIEL_KNOTEN {
                return Ok(self.ergebnis(&pfade, pi, &start, &ziel, besucht));
            }
            if pfade[pi as usize].luft == -1 {
                continue;
            }
            // as BRouter: every path still waiting on this link goes on
            // now, together; the best of them per next link is kept
            let u = pfade[pi as usize].knoten;
            let uid = self.kid(u);
            let von_id = pfade[pi as usize].von_id;
            let mut quellen: Vec<u32> = halter.get(&(von_id, uid)).map(|l| l.iter().copied()
                .filter(|&h| pfade[h as usize].luft != -1 && pfade[h as usize].knoten == u).collect()).unwrap_or_default();
            if !quellen.contains(&pi) {
                quellen.push(pi);
            }
            for &h in &quellen {
                pfade[h as usize].luft = -1;
            }
            erledigt.insert((von_id, uid));
            besucht += 1;
            if besucht > max_knoten {
                return Err("Zu weit für die Suche auf dem Telefon".into());
            }
            let nk = self.g.knoten[u as usize].kanten.len();
            for k in 0..nk {
                let (ziel_id, rueck, tags) = {
                    let e = &self.g.knoten[u as usize].kanten[k];
                    (e.ziel, e.rueck, e.tags.clone())
                };
                if ziel_id == von_id || erledigt.contains(&(uid, ziel_id)) {
                    continue;
                }
                let tags = match tags { Some(t) => t, None => continue };
                let v = match self.g.knoten(ziel_id) { Some(v) => v, None => continue };
                // the destination's link: stop at the destination point
                if (uid == ziel_ids.0 && ziel_id == ziel_ids.1) || (uid == ziel_ids.1 && ziel_id == ziel_ids.0) {
                    let vorwaerts = uid == ziel_ids.0;
                    let mut pkt: Vec<(i32, i32, i16)> = Vec::new();
                    if vorwaerts {
                        pkt.extend(ziel.punkte[..=ziel.seg].iter().cloned());
                    } else {
                        pkt.extend(ziel.punkte[ziel.seg + 1..].iter().rev().cloned());
                    }
                    pkt.push(ziel.kreuz);
                    let mut best: Option<Pfad> = None;
                    for &h in &quellen {
                        let mut q = pfade[h as usize].clone();
                        q.vor = h;
                        q.schritt = Schritt::Ziel(u, k as u16);
                        if self.gehen(&mut q, &tags, rueck, &pkt, Some(u), false)
                            && best.as_ref().map(|b| q.kosten < b.kosten).unwrap_or(true) {
                            best = Some(q);
                        }
                    }
                    if let Some(mut q) = best {
                        q.knoten = ZIEL_KNOTEN;
                        q.luft = 0;
                        let i = pfade.len() as u32;
                        offen.push(Reverse((q.kosten, i)));
                        pfade.push(q);
                    }
                }
                let pkt_ab: Vec<(i32, i32, i16)> = {
                    let n = &self.g.knoten[u as usize];
                    let mut x = vec![(n.ilon, n.ilat, n.selev)];
                    x.extend(self.g.kantenpunkte(u, k));
                    x
                };
                let w = self.p.weg(&tags, rueck);
                let knoten_c = match self.knotenkosten(v, &w) {
                    Some(c) => c,
                    None if self.g.knoten[v as usize].tags.is_some() => continue,
                    None => 0,
                };
                let mut best: Option<Pfad> = None;
                for &h in &quellen {
                    let mut q = pfade[h as usize].clone();
                    q.vor = h;
                    q.von_id = uid;
                    q.schritt = Schritt::Kante(u, k as u16);
                    if !self.gehen(&mut q, &tags, rueck, &pkt_ab, Some(u), false) {
                        continue;
                    }
                    q.kosten += knoten_c;
                    if q.kosten >= 0 && best.as_ref().map(|b| q.kosten < b.kosten).unwrap_or(true) {
                        best = Some(q);
                    }
                }
                let mut q = match best { Some(q) => q, None => continue };
                q.knoten = v;
                let (vlon, vlat) = (self.g.knoten[v as usize].ilon, self.g.knoten[v as usize].ilat);
                q.luft = abstand(vlon, vlat, zlon, zlat) as i32;
                let liste = halter.entry((uid, ziel_id)).or_default();
                // dominated by a path still waiting there: not needed
                if liste.iter().any(|&h| pfade[h as usize].luft != -1 && q.sicher_schlechter(&pfade[h as usize])) {
                    continue;
                }
                let i = pfade.len() as u32;
                liste.push(i);
                offen.push(Reverse((q.kosten + (q.luft as f64 * faktor) as i32, i)));
                pfade.push(q);
            }
        }
        Err("Keine Route gefunden (die gespeicherten Wegedaten reichen nicht bis dorthin?)".into())
    }

    fn kid(&self, k: u32) -> u64 {
        let n = &self.g.knoten[k as usize];
        id(n.ilon, n.ilat)
    }

    /// The found path as points with elevation, length, time, turns.
    fn ergebnis(&mut self, pfade: &[Pfad], ende: u32, start: &Treffer, ziel: &Treffer, besucht: usize) -> Ergebnis {
        let mut kette = Vec::new();
        let mut i = ende;
        while i != KEIN {
            kette.push(i);
            i = pfade[i as usize].vor;
        }
        kette.reverse();
        let mut pkt: Vec<(i32, i32, i16)> = vec![start.kreuz];
        // where real nodes are on the line (for the turns): (index, node)
        let mut kreuzungen: Vec<(usize, u32)> = Vec::new();
        let mut tagsliste: Vec<(usize, Tags, bool)> = Vec::new();
        for &pi in &kette {
            let p = &pfade[pi as usize];
            match p.schritt {
                Schritt::Start(vorwaerts) => {
                    if vorwaerts {
                        pkt.extend(start.punkte[start.seg + 1..].iter().cloned());
                    } else {
                        pkt.extend(start.punkte[..=start.seg].iter().rev().cloned());
                    }
                    tagsliste.push((0, start.tags.clone(), !vorwaerts));
                    kreuzungen.push((pkt.len() - 1, p.knoten));
                }
                Schritt::Kante(u, k) => {
                    let ab = pkt.len() - 1;
                    let x = self.g.kantenpunkte(u, k as usize);
                    let e = &self.g.knoten[u as usize].kanten[k as usize];
                    if let Some(t) = e.tags.clone() {
                        tagsliste.push((ab, t, e.rueck));
                    }
                    pkt.extend(x);
                    kreuzungen.push((pkt.len() - 1, p.knoten));
                }
                Schritt::Ziel(u, k) => {
                    let vorwaerts = self.kid(u) == self.kid(ziel.n1);
                    if vorwaerts {
                        pkt.extend(ziel.punkte[1..=ziel.seg].iter().cloned());
                    } else {
                        pkt.extend(ziel.punkte[ziel.seg + 1..ziel.punkte.len() - 1].iter().rev().cloned());
                    }
                    let e = &self.g.knoten[u as usize].kanten[k as usize];
                    if let Some(t) = e.tags.clone() {
                        tagsliste.push((pkt.len() - 1, t, e.rueck));
                    }
                    pkt.push(ziel.kreuz);
                }
                Schritt::Direkt => {
                    let vorwaerts = ziel.seg >= start.seg;
                    if vorwaerts {
                        pkt.extend(start.punkte[start.seg + 1..=ziel.seg].iter().cloned());
                    } else {
                        pkt.extend(start.punkte[ziel.seg + 1..=start.seg].iter().rev().cloned());
                    }
                    pkt.push(ziel.kreuz);
                }
            }
        }
        pkt.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);

        // length and time (StdPath.computeKinematic)
        let mut laenge = 0.0;
        let mut zeit = 0.0;
        let mut puffer = 0f64;
        let mut ti = 0usize;
        let mut tempo_grenze = 0.0f64;
        for j in 1..pkt.len() {
            while ti < tagsliste.len() && tagsliste[ti].0 < j {
                let w = self.p.weg(&tagsliste[ti].1, tagsliste[ti].2);
                tempo_grenze = w[MAXSPEED] as f64 / 3.6;
                ti += 1;
            }
            let d = abstand(pkt[j - 1].0, pkt[j - 1].1, pkt[j].0, pkt[j].1);
            if d <= 0.0 {
                continue;
            }
            laenge += d;
            let dh = if pkt[j].2 != i16::MIN && pkt[j - 1].2 != i16::MIN { (pkt[j].2 - pkt[j - 1].2) as f64 / 4.0 } else { 0.0 };
            puffer += dh;
            let min_delta = 3.0;
            let shift = if puffer > min_delta { -min_delta } else if puffer < -min_delta { min_delta } else { 0.0 };
            let neu = (puffer + shift) * (-d / 100.0).exp() - shift;
            let steigung = (puffer - neu) / d;
            puffer = neu;
            let mut vmax = self.r.max_tempo;
            if tempo_grenze > 0.0 {
                vmax = vmax.min(tempo_grenze);
            }
            let f_roll = self.r.masse * 9.81 * (self.r.c_r + steigung);
            let v = if self.r.fuss {
                self.r.max_tempo * (-3.5 * (steigung + 0.05).abs()).exp()
            } else if self.r.rad {
                kubisch(self.r.s_c_x, f_roll, self.r.leistung).min(vmax)
            } else {
                vmax
            };
            zeit += d / v.max(0.3);
        }

        // turns at junctions with more than two ways
        let mut schritte: Vec<(usize, String, &'static str, Option<f64>)> = Vec::new();
        for &(idx, k) in &kreuzungen {
            if idx == 0 || idx + 1 >= pkt.len() {
                continue;
            }
            let wege = self.g.knoten[k as usize].kanten.iter().filter(|e| e.tags.is_some()).count();
            if wege < 3 {
                continue;
            }
            // directions over ~15 m, not the last few centimetres
            let vor = punkt_zurueck(&pkt, idx, 15.0);
            let nach = punkt_vor(&pkt, idx, 15.0);
            let (w, _) = winkel(vor.0, vor.1, pkt[idx].0, pkt[idx].1, nach.0, nach.1);
            let w = -w; // BRouter counts left positive; the app right
            let (text, art) = if w.abs() < 25.0 {
                continue;
            } else if w.abs() > 150.0 {
                ("Umkehren", "abbiegen")
            } else if w < -110.0 {
                ("Scharf links abbiegen", "abbiegen")
            } else if w < -55.0 {
                ("Links abbiegen", "abbiegen")
            } else if w < 0.0 {
                ("Leicht links abbiegen", "abbiegen")
            } else if w > 110.0 {
                ("Scharf rechts abbiegen", "abbiegen")
            } else if w > 55.0 {
                ("Rechts abbiegen", "abbiegen")
            } else {
                ("Leicht rechts abbiegen", "abbiegen")
            };
            schritte.push((idx, text.to_string(), art, Some(w)));
        }
        Ergebnis {
            punkte: pkt.iter().map(|p| (p.1 as f64 * 1e-6 - 90.0, p.0 as f64 * 1e-6 - 180.0)).collect(),
            hoehen: hoehen_auffuellen(&pkt),
            laenge,
            dauer: zeit,
            schritte,
            knoten_besucht: besucht,
        }
    }
}

/// Elevations per point; single unknown ones (a node of a cell not read)
/// take their neighbour's. Empty when none is known.
fn hoehen_auffuellen(pkt: &[(i32, i32, i16)]) -> Vec<f64> {
    let bekannt: Vec<Option<f64>> = pkt.iter().map(|p| if p.2 == i16::MIN { None } else { Some(p.2 as f64 / 4.0) }).collect();
    let erste = match bekannt.iter().flatten().next() { Some(&h) => h, None => return Vec::new() };
    let mut letzte = erste;
    bekannt.iter().map(|h| { if let Some(h) = h { letzte = *h; } letzte }).collect()
}

fn punkt_zurueck(p: &[(i32, i32, i16)], i: usize, m: f64) -> (i32, i32) {
    let mut d = 0.0;
    let mut j = i;
    while j > 0 {
        d += abstand(p[j].0, p[j].1, p[j - 1].0, p[j - 1].1);
        j -= 1;
        if d >= m {
            break;
        }
    }
    (p[j].0, p[j].1)
}

fn punkt_vor(p: &[(i32, i32, i16)], i: usize, m: f64) -> (i32, i32) {
    let mut d = 0.0;
    let mut j = i;
    while j + 1 < p.len() {
        d += abstand(p[j].0, p[j].1, p[j + 1].0, p[j + 1].1);
        j += 1;
        if d >= m {
            break;
        }
    }
    (p[j].0, p[j].1)
}

fn abbiegen_verboten(v: &[super::daten::Abbiegeverbot], von: (i32, i32), nach: (i32, i32), rad: bool, auto: bool) -> bool {
    let (mut irgendein_positiv, mut positiv, mut negativ) = (false, false, false);
    for t in v {
        if (t.ausnahmen & 1 != 0 && rad) || (t.ausnahmen & 2 != 0 && auto) {
            continue;
        }
        if t.von == von {
            if t.positiv {
                irgendein_positiv = true;
            }
            if t.nach == nach {
                if t.positiv { positiv = true } else { negativ = true }
            }
        }
    }
    !positiv && (irgendein_positiv || negativ)
}

fn kubisch(a: f64, c: f64, d: f64) -> f64 {
    let mut v = 8.0;
    let mut suche_start = true;
    for _ in 0..10 {
        let y = (a * v * v + c) * v - d;
        if y < 0.1 {
            if suche_start {
                v *= 2.0;
                continue;
            }
            break;
        }
        suche_start = false;
        let ys = 3.0 * a * v * v + c;
        v -= y / ys;
    }
    v
}

pub fn _unbenutzt(_: Rc<()>) {
    let _ = aus_id;
}
