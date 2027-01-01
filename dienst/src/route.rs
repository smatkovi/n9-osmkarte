//! Routes on foot, by bike and by car, from public servers only (no
//! account, no own server). Setting "server":
//! * auto      (default) BRouter on foot and by bike; if brouter.de does
//!             not answer, Valhalla. By car Valhalla (brouter.de has no car
//!             profile).
//! * brouter   brouter.de: profiles hiking-mountain (on foot) and trekking
//!             (bike); elevation for every point, filtered ascent, turn hints
//!             (voicehints); the German texts are made here.
//! * valhalla  valhalla1.openstreetmap.de (FOSSGIS): knows gradients
//!             (use_hills), elevation profile, German instructions.
//! * osrm      routing.openstreetmap.de (FOSSGIS, routed-foot/-bike/-car):
//!             fast, no elevation; German texts made here.
//!
//! All answer in the same form:
//!
//!   {server, laenge (m), dauer (s), auf, ab (m or null), profil [m...],
//!    linie [[lat,lon]...]   for navigation (dense, steps keep their point),
//!    karte [[lat,lon]...]   for drawing (at most ~400 points),
//!    schritte [{text, vorher, art, pfeil, laenge, dauer, idx, lat, lon}]}
//!
//! `pfeil` is the turn angle in degrees (0 straight on, 90 right, -90 left,
//! 180 turn round), null at the destination; `idx` points into `linie`.

use crate::netz::{Netz, Rumpf};
use crate::polylinie::{abstand, duennen, lesen_mit};
use serde_json::{json, Value};

const VALHALLA_FOSSGIS: &str = "https://valhalla1.openstreetmap.de";
const OSRM_FOSSGIS: &str = "https://routing.openstreetmap.de";
const BROUTER: &str = "https://brouter.de/brouter";

struct Schritt {
    text: String,
    vorher: String,
    art: &'static str,
    pfeil: Option<f64>,
    laenge: f64,
    dauer: f64,
    idx: usize,
    /// name of the street after this step, empty when the server has none
    strasse: String,
    /// roundabout: which exit, 0 = unknown
    ausfahrt: i64,
}

struct Roh {
    punkte: Vec<(f64, f64)>,
    schritte: Vec<Schritt>,
    laenge: f64,
    dauer: f64,
    /// equally spaced along the way (Valhalla) or one per point (BRouter)
    hoehen: Vec<f64>,
    hoehen_je_punkt: bool,
    /// ascent as the server counts it (BRouter's filtered ascend)
    auf: Option<f64>,
}

fn kodieren(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn punkte_lesen(w: &Value) -> Result<Vec<(f64, f64)>, String> {
    let mut aus = Vec::new();
    for p in w.get("punkte").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        let a = p.get(0).and_then(|x| x.as_f64());
        let o = p.get(1).and_then(|x| x.as_f64());
        if let (Some(a), Some(o)) = (a, o) {
            aus.push((a, o));
        }
    }
    if aus.len() < 2 {
        return Err("Start und Ziel fehlen".into());
    }
    Ok(aus)
}

pub(crate) fn luftlinie(a: (f64, f64), b: (f64, f64)) -> f64 {
    let k = ((a.0 + b.0) / 2.0).to_radians().cos();
    let dx = (b.1 - a.1) * k * 111_320.0;
    let dy = (b.0 - a.0) * 110_540.0;
    (dx * dx + dy * dy).sqrt()
}

pub fn planen(netz: &Netz, w: &Value, wege: &std::path::Path) -> Result<Value, String> {
    let punkte = punkte_lesen(w)?;
    let art = w.get("art").and_then(|x| x.as_str()).unwrap_or("fuss");
    let wahl = w.get("server").and_then(|x| x.as_str()).unwrap_or("auto");
    let berge = w.get("berge").and_then(|x| x.as_f64()).unwrap_or(0.5);
    // street data of an offline area under start and destination?
    let gedeckt = art != "auto" && punkte.iter().all(|p| crate::brouter::abdeckt(wege, p.0, p.1));
    if wahl == "offline" || (gedeckt && netz.eben_offline()) {
        return Ok(ausgeben(offline(wege, &punkte, art)?, "offline", art));
    }
    let online = online_planen(netz, &punkte, art, wahl, berge);
    match online {
        // no network or the servers fail: on the phone, where data is stored
        Err(e) if gedeckt && !e.starts_with("Keine Route") => {
            crate::protokoll(&format!("route: online nicht ({}), rechne offline", e));
            Ok(ausgeben(offline(wege, &punkte, art)?, "offline", art))
        }
        x => x,
    }
}

/// A route searched on the phone (brouter/), in the form of the others.
fn offline(wege: &std::path::Path, punkte: &[(f64, f64)], art: &str) -> Result<Roh, String> {
    let e = crate::brouter::route(wege, art, punkte)?;
    let mut kum = vec![0.0];
    for w in e.punkte.windows(2) {
        let l = *kum.last().unwrap() + luftlinie(w[0], w[1]);
        kum.push(l);
    }
    let gesamt = kum.last().cloned().unwrap_or(1.0).max(1.0);
    let n = e.punkte.len();
    let anfang = luftlinie_richtung(e.punkte[0], e.punkte[1.min(n - 1)]);
    let gehen = if art == "rad" { "losfahren" } else { "losgehen" };
    let mut marken: Vec<(usize, String, &'static str, Option<f64>, i64)> =
        vec![(0, format!("Richtung {} {}", himmelsrichtung(anfang), gehen), "start", Some(0.0), 0)];
    marken.extend(e.schritte.into_iter().filter(|s| s.0 > 0 && s.0 < n - 1).map(|s| (s.0, s.1, s.2, s.3, 0)));
    marken.push((n - 1, "Ziel erreicht".into(), "ziel", None, 0));
    let mut schritte = Vec::new();
    for (i, m) in marken.iter().enumerate() {
        let bis = marken.get(i + 1).map(|x| kum[x.0]).unwrap_or(kum[m.0]);
        let laenge = (bis - kum[m.0]).max(0.0);
        schritte.push(Schritt { text: m.1.clone(), vorher: String::new(), art: m.2, pfeil: m.3, laenge,
                                dauer: e.dauer * laenge / gesamt, idx: m.0,
                                strasse: String::new(), ausfahrt: m.4 });
    }
    Ok(Roh { punkte: e.punkte, schritte, laenge: e.laenge.max(gesamt.min(e.laenge + 1.0)), dauer: e.dauer,
             hoehen_je_punkt: true, hoehen: e.hoehen, auf: None })
}

fn online_planen(netz: &Netz, punkte: &[(f64, f64)], art: &str, wahl: &str, berge: f64) -> Result<Value, String> {
    let punkte = punkte.to_vec();
    let (roh, server) = match wahl {
        "osrm" => (osrm(netz, &punkte, art)?, "osrm"),
        "valhalla" => (valhalla(netz, VALHALLA_FOSSGIS, &punkte, art, berge)?, "valhalla"),
        "brouter" if art != "auto" => (brouter(netz, &punkte, art)?, "brouter"),
        _ if art != "auto" => match brouter(netz, &punkte, art) {
            Ok(r) => (r, "brouter"),
            // a route that does not exist will not exist elsewhere either
            Err(e) if e.starts_with("Keine Route") => return Err(e),
            Err(e) => {
                crate::protokoll(&format!("route: BRouter geht nicht ({}), nehme Valhalla", e));
                (valhalla(netz, VALHALLA_FOSSGIS, &punkte, art, berge)?, "valhalla")
            }
        },
        _ => (valhalla(netz, VALHALLA_FOSSGIS, &punkte, art, berge)?, "valhalla"),
    };
    Ok(ausgeben(roh, server, art))
}

// ----------------------------------------------------------------- BRouter

fn brouter(netz: &Netz, punkte: &[(f64, f64)], art: &str) -> Result<Roh, String> {
    let profil = if art == "rad" { "trekking" } else { "hiking-mountain" };
    let koord: Vec<String> = punkte.iter().map(|p| format!("{:.6},{:.6}", p.1, p.0)).collect();
    let url = format!(
        "{}?lonlats={}&profile={}&alternativeidx=0&format=geojson&timode=3",
        BROUTER, koord.join("%7C"), profil
    );
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    if a.status != 200 {
        let t = a.text.trim();
        return Err(if t.contains("not mapped") || t.contains("no track found") || t.contains("not found") {
            format!("Keine Route gefunden ({:.80})", t)
        } else {
            format!("BRouter antwortet mit {}: {:.120}", a.status, t)
        });
    }
    let d = a.json()?;
    let f = d.pointer("/features/0").cloned().unwrap_or(Value::Null);
    let p = f.get("properties").cloned().unwrap_or(Value::Null);
    let zahl = |k: &str| p.get(k).and_then(|x| x.as_str()).and_then(|x| x.parse::<f64>().ok());
    let mut roh = Roh {
        punkte: Vec::new(),
        schritte: Vec::new(),
        laenge: zahl("track-length").unwrap_or(0.0),
        dauer: zahl("total-time").unwrap_or(0.0),
        hoehen: Vec::new(),
        hoehen_je_punkt: true,
        auf: zahl("filtered ascend"),
    };
    for c in f.pointer("/geometry/coordinates").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        let lon = c.get(0).and_then(|x| x.as_f64());
        let lat = c.get(1).and_then(|x| x.as_f64());
        if let (Some(lat), Some(lon)) = (lat, lon) {
            roh.punkte.push((lat, lon));
            roh.hoehen.push(c.get(2).and_then(|x| x.as_f64()).unwrap_or(f64::NAN));
        }
    }
    if roh.punkte.len() < 2 {
        return Err("Keine Route gefunden".into());
    }
    if roh.hoehen.iter().any(|h| h.is_nan()) {
        roh.hoehen.clear();
    }
    // steps: start, every voicehint, destination; lengths from the line
    let mut kum = vec![0.0];
    for w in roh.punkte.windows(2) {
        let l = *kum.last().unwrap() + luftlinie(w[0], w[1]);
        kum.push(l);
    }
    let gesamt = kum.last().cloned().unwrap_or(1.0).max(1.0);
    if roh.laenge <= 0.0 {
        roh.laenge = gesamt;
    }
    let anfang = luftlinie_richtung(roh.punkte[0], roh.punkte[1.min(roh.punkte.len() - 1)]);
    let gehen = if art == "rad" { "losfahren" } else { "losgehen" };
    let mut marken: Vec<(usize, String, &'static str, Option<f64>, i64)> =
        vec![(0, format!("Richtung {} {}", himmelsrichtung(anfang), gehen), "start", Some(0.0), 0)];
    for h in p.get("voicehints").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        let idx = h.get(0).and_then(|x| x.as_u64()).unwrap_or(0) as usize;
        let befehl = h.get(1).and_then(|x| x.as_i64()).unwrap_or(1);
        let ausfahrt = h.get(2).and_then(|x| x.as_i64()).unwrap_or(0);
        if idx == 0 || idx >= roh.punkte.len() - 1 {
            continue;
        }
        let (text, art, pfeil) = brouter_text(befehl, ausfahrt);
        marken.push((idx, text, art, pfeil, ausfahrt.abs()));
    }
    marken.push((roh.punkte.len() - 1, "Ziel erreicht".into(), "ziel", None, 0));
    for (i, m) in marken.iter().enumerate() {
        let bis = marken.get(i + 1).map(|n| kum[n.0]).unwrap_or(kum[m.0]);
        let laenge = (bis - kum[m.0]).max(0.0);
        roh.schritte.push(Schritt {
            text: m.1.clone(),
            vorher: String::new(),
            art: m.2,
            pfeil: m.3,
            laenge,
            dauer: roh.dauer * laenge / gesamt,
            idx: m.0,
            strasse: String::new(),
            ausfahrt: m.4,
        });
    }
    Ok(roh)
}

fn luftlinie_richtung(a: (f64, f64), b: (f64, f64)) -> f64 {
    let k = ((a.0 + b.0) / 2.0).to_radians().cos();
    ((b.1 - a.1) * k).atan2(b.0 - a.0).to_degrees().rem_euclid(360.0)
}

/// BRouter voice hint command -> (text, kind, arrow)
fn brouter_text(befehl: i64, ausfahrt: i64) -> (String, &'static str, Option<f64>) {
    let (t, art, w): (&str, &'static str, f64) = match befehl {
        2 => ("Links abbiegen", "abbiegen", -90.0),
        3 => ("Leicht links abbiegen", "abbiegen", -45.0),
        4 => ("Scharf links abbiegen", "abbiegen", -135.0),
        5 => ("Rechts abbiegen", "abbiegen", 90.0),
        6 => ("Leicht rechts abbiegen", "abbiegen", 45.0),
        7 => ("Scharf rechts abbiegen", "abbiegen", 135.0),
        8 => ("Links halten", "abbiegen", -30.0),
        9 => ("Rechts halten", "abbiegen", 30.0),
        10 => ("Links wenden", "wenden", -180.0),
        11 => ("Wenden", "wenden", 180.0),
        12 => ("Rechts wenden", "wenden", 180.0),
        14 | 15 => {
            let t = if ausfahrt > 0 {
                format!("Im Kreisverkehr die {}. Ausfahrt nehmen", ausfahrt)
            } else {
                "In den Kreisverkehr".to_string()
            };
            return (t, "kreisel", Some(0.0));
        }
        16 => ("Luftlinie weiter", "weiter", 0.0),
        17 => ("Links abfahren", "abbiegen", -45.0),
        18 => ("Rechts abfahren", "abbiegen", 45.0),
        _ => ("Geradeaus weiter", "weiter", 0.0),
    };
    (t.to_string(), art, Some(w))
}

// ---------------------------------------------------------------- Valhalla

fn valhalla(netz: &Netz, basis: &str, punkte: &[(f64, f64)], art: &str, berge: f64) -> Result<Roh, String> {
    let kosten = match art {
        "rad" => "bicycle",
        "auto" => "auto",
        _ => "pedestrian",
    };
    let orte: Vec<Value> = punkte.iter().map(|p| json!({ "lat": p.0, "lon": p.1 })).collect();
    let mut anfrage = json!({
        "locations": orte,
        "costing": kosten,
        "language": "de-DE",
        "units": "kilometers",
    });
    let berge = berge.clamp(0.0, 1.0);
    match kosten {
        "pedestrian" => anfrage["costing_options"] = json!({ "pedestrian": { "use_hills": berge } }),
        "bicycle" => anfrage["costing_options"] =
            json!({ "bicycle": { "use_hills": berge, "bicycle_type": "Hybrid" } }),
        _ => {}
    }
    if kosten != "auto" {
        // about 150 samples along the way, at least every 30 m
        let mut weg = 0.0;
        for p in punkte.windows(2) {
            weg += luftlinie(p[0], p[1]);
        }
        let schritt = ((weg * 1.3 / 150.0).max(30.0) / 10.0).round() * 10.0;
        anfrage["elevation_interval"] = json!(schritt);
    }
    let url = format!("{}/route?json={}", basis, kodieren(&anfrage.to_string()));
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    let d = a.json().unwrap_or(Value::Null);
    if a.status != 200 {
        let grund = d.get("error").and_then(|x| x.as_str()).unwrap_or("");
        return Err(if grund.contains("No path") || grund.contains("No suitable") || grund.contains("distance") {
            format!("Keine Route gefunden ({})", grund)
        } else {
            format!("Routenserver antwortet mit {}: {}", a.status, grund)
        });
    }
    let mut roh = Roh { punkte: Vec::new(), schritte: Vec::new(), laenge: 0.0, dauer: 0.0,
                        hoehen: Vec::new(), hoehen_je_punkt: false, auf: None };
    for bein in d.pointer("/trip/legs").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        let mut form = lesen_mit(bein.get("shape").and_then(|x| x.as_str()).unwrap_or(""), 1e6);
        // the legs share their joint: drop it the second time
        let versatz = if roh.punkte.is_empty() { 0 } else { roh.punkte.len() - 1 };
        if !roh.punkte.is_empty() && !form.is_empty() {
            form.remove(0);
        }
        roh.punkte.extend(form);
        for h in bein.get("elevation").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
            if let Some(h) = h.as_f64() {
                roh.hoehen.push(h);
            }
        }
        for m in bein.get("maneuvers").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
            let typ = m.get("type").and_then(|x| x.as_i64()).unwrap_or(0);
            let (art, pfeil) = valhalla_art(typ);
            let laenge = m.get("length").and_then(|x| x.as_f64()).unwrap_or(0.0) * 1000.0;
            let dauer = m.get("time").and_then(|x| x.as_f64()).unwrap_or(0.0);
            roh.laenge += laenge;
            roh.dauer += dauer;
            let idx = versatz + m.get("begin_shape_index").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let text = m.get("instruction").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let vorher = m.get("verbal_pre_transition_instruction").and_then(|x| x.as_str())
                .unwrap_or("").to_string();
            let strasse = m.pointer("/street_names/0").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let ausfahrt = m.get("roundabout_exit_count").and_then(|x| x.as_i64()).unwrap_or(0);
            roh.schritte.push(Schritt { text, vorher, art, pfeil, laenge, dauer, idx, strasse, ausfahrt });
        }
    }
    // only the last leg's arrival is the destination
    let n = roh.schritte.len();
    for (i, s) in roh.schritte.iter_mut().enumerate() {
        if s.art == "ziel" && i + 1 < n {
            s.art = "zwischenziel";
        }
    }
    if roh.punkte.len() < 2 {
        return Err("Keine Route gefunden".into());
    }
    Ok(roh)
}

/// Valhalla maneuver type -> (kind, arrow angle)
fn valhalla_art(typ: i64) -> (&'static str, Option<f64>) {
    match typ {
        1 | 2 | 3 => ("start", Some(0.0)),
        4 | 5 | 6 => ("ziel", None),
        9 | 18 | 20 | 23 | 37 => ("abbiegen", Some(45.0)),
        10 => ("abbiegen", Some(90.0)),
        11 => ("abbiegen", Some(135.0)),
        12 => ("wenden", Some(180.0)),
        13 => ("wenden", Some(-180.0)),
        14 => ("abbiegen", Some(-135.0)),
        15 => ("abbiegen", Some(-90.0)),
        16 | 19 | 21 | 24 | 38 => ("abbiegen", Some(-45.0)),
        26 => ("kreisel", Some(0.0)),
        27 => ("kreisel", Some(45.0)),
        28 | 29 => ("faehre", Some(0.0)),
        39 | 40 | 41 => ("treppe", Some(0.0)),
        _ => ("weiter", Some(0.0)),
    }
}

// -------------------------------------------------------------------- OSRM

fn osrm(netz: &Netz, punkte: &[(f64, f64)], art: &str) -> Result<Roh, String> {
    let profil = match art {
        "rad" => "routed-bike",
        "auto" => "routed-car",
        _ => "routed-foot",
    };
    let koord: Vec<String> = punkte.iter().map(|p| format!("{:.6},{:.6}", p.1, p.0)).collect();
    let url = format!(
        "{}/{}/route/v1/driving/{}?overview=false&steps=true&geometries=polyline6",
        OSRM_FOSSGIS, profil, koord.join(";")
    );
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    let d = a.json().unwrap_or(Value::Null);
    let code = d.get("code").and_then(|x| x.as_str()).unwrap_or("");
    if code != "Ok" {
        let msg = d.get("message").and_then(|x| x.as_str()).unwrap_or(code);
        return Err(if code == "NoRoute" || code == "NoSegment" {
            "Keine Route gefunden".to_string()
        } else {
            format!("Routenserver antwortet mit {}: {}", a.status, msg)
        });
    }
    let route = d.pointer("/routes/0").cloned().unwrap_or(Value::Null);
    let mut roh = Roh {
        punkte: Vec::new(),
        schritte: Vec::new(),
        laenge: route.get("distance").and_then(|x| x.as_f64()).unwrap_or(0.0),
        dauer: route.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0),
        hoehen: Vec::new(),
        hoehen_je_punkt: false,
        auf: None,
    };
    let beine = route.get("legs").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let letztes = beine.len().saturating_sub(1);
    for (b, bein) in beine.iter().enumerate() {
        for s in bein.get("steps").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
            let mut form = lesen_mit(s.get("geometry").and_then(|x| x.as_str()).unwrap_or(""), 1e6);
            if !roh.punkte.is_empty() && !form.is_empty() {
                form.remove(0);
            }
            let idx = roh.punkte.len().saturating_sub(if roh.punkte.is_empty() { 0 } else { 1 });
            roh.punkte.extend(form);
            let (text, art, pfeil) = osrm_text(&s, b == letztes);
            roh.schritte.push(Schritt {
                text,
                vorher: String::new(),
                art,
                pfeil,
                laenge: s.get("distance").and_then(|x| x.as_f64()).unwrap_or(0.0),
                dauer: s.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0),
                idx,
                strasse: s.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                ausfahrt: s.pointer("/maneuver/exit").and_then(|x| x.as_i64()).unwrap_or(0),
            });
        }
    }
    if roh.punkte.len() < 2 {
        return Err("Keine Route gefunden".into());
    }
    Ok(roh)
}

fn richtung_text(m: &str) -> (&'static str, f64) {
    match m {
        "uturn" => ("Wenden", 180.0),
        "sharp right" => ("Scharf rechts abbiegen", 135.0),
        "right" => ("Rechts abbiegen", 90.0),
        "slight right" => ("Leicht rechts abbiegen", 45.0),
        "sharp left" => ("Scharf links abbiegen", -135.0),
        "left" => ("Links abbiegen", -90.0),
        "slight left" => ("Leicht links abbiegen", -45.0),
        _ => ("Geradeaus weiter", 0.0),
    }
}

fn himmelsrichtung(grad: f64) -> &'static str {
    const R: [&str; 8] = ["Norden", "Nordosten", "Osten", "Südosten", "Süden", "Südwesten", "Westen", "Nordwesten"];
    R[(((grad + 22.5).rem_euclid(360.0)) / 45.0) as usize % 8]
}

/// German text for an OSRM step: (text, kind, arrow)
fn osrm_text(s: &Value, letztes_bein: bool) -> (String, &'static str, Option<f64>) {
    let m = s.get("maneuver").cloned().unwrap_or(Value::Null);
    let typ = m.get("type").and_then(|x| x.as_str()).unwrap_or("");
    let modi = m.get("modifier").and_then(|x| x.as_str()).unwrap_or("straight");
    let name = s.get("name").and_then(|x| x.as_str()).unwrap_or("");
    let auf = if name.is_empty() { String::new() } else { format!(" auf {}", name) };
    match typ {
        "depart" => {
            let b = m.get("bearing_after").and_then(|x| x.as_f64()).unwrap_or(0.0);
            (format!("Richtung {} starten{}", himmelsrichtung(b), auf), "start", Some(0.0))
        }
        "arrive" => {
            if letztes_bein {
                ("Ziel erreicht".to_string(), "ziel", None)
            } else {
                ("Zwischenziel erreicht".to_string(), "zwischenziel", None)
            }
        }
        "roundabout" | "rotary" => {
            let ausfahrt = m.get("exit").and_then(|x| x.as_u64()).unwrap_or(0);
            let t = if ausfahrt > 0 {
                format!("Im Kreisverkehr die {}. Ausfahrt nehmen{}", ausfahrt, auf)
            } else {
                format!("In den Kreisverkehr fahren{}", auf)
            };
            (t, "kreisel", Some(0.0))
        }
        "exit roundabout" | "exit rotary" => (format!("Kreisverkehr verlassen{}", auf), "kreisel", Some(45.0)),
        "fork" => {
            let (t, w) = if modi.contains("left") { ("Links halten", -45.0) }
                         else if modi.contains("right") { ("Rechts halten", 45.0) }
                         else { ("Geradeaus halten", 0.0) };
            (format!("{}{}", t, auf), "abbiegen", Some(w))
        }
        "new name" | "continue" if modi == "straight" => (format!("Geradeaus weiter{}", auf), "weiter", Some(0.0)),
        _ => {
            let (t, w) = richtung_text(modi);
            let art = if modi == "uturn" { "wenden" } else if w == 0.0 { "weiter" } else { "abbiegen" };
            (format!("{}{}", t, auf), art, Some(w))
        }
    }
}

// ------------------------------------------------------------ common output

/// Thins the line but keeps every step's point; returns the new line and
/// the new index of each step.
pub(crate) fn duennen_mit_schritten(p: &[(f64, f64)], pflicht: &[usize], toleranz: f64) -> (Vec<(f64, f64)>, Vec<usize>) {
    let mut marken: Vec<usize> = pflicht.iter().map(|&i| i.min(p.len() - 1)).collect();
    marken.push(0);
    marken.push(p.len() - 1);
    marken.sort();
    marken.dedup();
    let mut aus: Vec<(f64, f64)> = Vec::new();
    let mut neu_idx = std::collections::HashMap::new();
    for w in marken.windows(2) {
        let stueck = duennen(&p[w[0]..=w[1]], toleranz);
        if aus.is_empty() {
            neu_idx.insert(w[0], 0);
            aus.extend(stueck.iter().cloned());
        } else {
            aus.extend(stueck.iter().skip(1).cloned());
        }
        neu_idx.insert(w[1], aus.len() - 1);
    }
    if marken.len() == 1 {
        aus.push(p[0]);
        neu_idx.insert(0, 0);
    }
    let idx = pflicht.iter().map(|&i| *neu_idx.get(&i.min(p.len() - 1)).unwrap_or(&0)).collect();
    (aus, idx)
}

/// Total ascent and descent, ignoring wiggles under 3 m (DEM noise).
fn hoehenmeter(h: &[f64]) -> (f64, f64) {
    if h.is_empty() {
        return (0.0, 0.0);
    }
    let (mut auf, mut ab) = (0.0, 0.0);
    let mut bezug = h[0];
    for &x in h {
        let d = x - bezug;
        if d >= 3.0 {
            auf += d;
            bezug = x;
        } else if d <= -3.0 {
            ab -= d;
            bezug = x;
        }
    }
    (auf, ab)
}

/// Heights given per point -> n heights equally spaced along the way.
fn nach_strecke(p: &[(f64, f64)], h: &[f64], n: usize) -> Vec<f64> {
    if p.len() != h.len() || p.len() < 2 {
        return Vec::new();
    }
    let mut kum = vec![0.0];
    for w in p.windows(2) {
        let l = *kum.last().unwrap() + luftlinie(w[0], w[1]);
        kum.push(l);
    }
    let gesamt = *kum.last().unwrap();
    let mut aus = Vec::with_capacity(n);
    let mut j = 0;
    for i in 0..n {
        let s = gesamt * i as f64 / (n - 1) as f64;
        while j + 1 < kum.len() - 1 && kum[j + 1] < s {
            j += 1;
        }
        let seg = (kum[j + 1] - kum[j]).max(1e-9);
        let t = ((s - kum[j]) / seg).clamp(0.0, 1.0);
        aus.push(h[j] + t * (h[j + 1] - h[j]));
    }
    aus
}

fn runden(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

fn ausgeben(roh: Roh, server: &str, art: &str) -> Value {
    let pflicht: Vec<usize> = roh.schritte.iter().map(|s| s.idx).collect();
    let toleranz = if art == "auto" { 6.0 } else { 2.5 };
    let (linie, idx) = duennen_mit_schritten(&roh.punkte, &pflicht, toleranz);
    // the drawing: thinner until it fits
    let mut tol = 5.0;
    let mut karte = duennen(&roh.punkte, tol);
    while karte.len() > 400 && tol < 50_000.0 {
        tol *= 1.6;
        karte = duennen(&roh.punkte, tol);
    }
    let schritte: Vec<Value> = roh.schritte.iter().zip(idx.iter()).map(|(s, &i)| {
        let p = linie[i.min(linie.len() - 1)];
        json!({
            "text": s.text, "vorher": s.vorher, "art": s.art, "pfeil": s.pfeil,
            "laenge": s.laenge.round(), "dauer": s.dauer.round(), "idx": i,
            "strasse": s.strasse, "ausfahrt": s.ausfahrt,
            "lat": runden(p.0), "lon": runden(p.1),
        })
    }).collect();
    let (auf, ab) = hoehenmeter(&roh.hoehen);
    let auf = roh.auf.unwrap_or(auf);
    let gleichmaessig = if roh.hoehen_je_punkt { nach_strecke(&roh.punkte, &roh.hoehen, 100) } else { roh.hoehen.clone() };
    let profil: Vec<Value> = if gleichmaessig.len() > 1 {
        let n = gleichmaessig.len();
        let k = n.min(100);
        (0..k).map(|i| json!(gleichmaessig[i * (n - 1) / (k - 1).max(1)].round())).collect()
    } else {
        Vec::new()
    };
    let hat_hoehen = !roh.hoehen.is_empty();
    json!({
        "server": server,
        "art": art,
        "laenge": roh.laenge.round(),
        "dauer": roh.dauer.round(),
        "auf": if hat_hoehen { json!(auf.round()) } else { Value::Null },
        "ab": if hat_hoehen { json!(ab.round()) } else { Value::Null },
        "profil": profil,
        "linie": linie.iter().map(|p| json!([runden(p.0), runden(p.1)])).collect::<Vec<_>>(),
        "karte": karte.iter().map(|p| json!([runden(p.0), runden(p.1)])).collect::<Vec<_>>(),
        "schritte": schritte,
    })
}

#[allow(dead_code)]
fn abstand_zur_linie(p: (f64, f64), linie: &[(f64, f64)]) -> f64 {
    linie.windows(2).map(|w| abstand(p, w[0], w[1])).fold(f64::MAX, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schritte_bleiben() {
        let p: Vec<(f64, f64)> = (0..100).map(|i| (48.0 + i as f64 * 0.0001, 16.0)).collect();
        let (l, idx) = duennen_mit_schritten(&p, &[0, 40, 99], 1.0);
        assert_eq!(l.len(), 3);
        assert_eq!(idx, vec![0, 1, 2]);
        assert_eq!(l[1], p[40]);
    }

    #[test]
    fn gleichmaessig() {
        let p = vec![(48.0, 16.0), (48.001, 16.0), (48.003, 16.0)];
        let h = nach_strecke(&p, &[100.0, 110.0, 130.0], 4);
        assert_eq!(h.len(), 4);
        assert!((h[0] - 100.0).abs() < 1e-6 && (h[3] - 130.0).abs() < 1e-6);
        assert!((h[1] - 110.0).abs() < 0.5);
    }

    #[test]
    fn brouter_texte() {
        assert_eq!(brouter_text(2, 0).0, "Links abbiegen");
        assert_eq!(brouter_text(14, 3).0, "Im Kreisverkehr die 3. Ausfahrt nehmen");
    }

    #[test]
    fn hoehen() {
        let (auf, ab) = hoehenmeter(&[500.0, 501.0, 499.0, 510.0, 530.0, 520.0, 525.0]);
        assert_eq!((auf, ab), (35.0, 10.0));
    }

    #[test]
    fn osrm_texte() {
        let s = json!({"maneuver":{"type":"turn","modifier":"left"},"name":"Hauptstraße"});
        assert_eq!(osrm_text(&s, true).0, "Links abbiegen auf Hauptstraße");
        let s = json!({"maneuver":{"type":"roundabout","modifier":"right","exit":2},"name":""});
        assert_eq!(osrm_text(&s, true).0, "Im Kreisverkehr die 2. Ausfahrt nehmen");
        let s = json!({"maneuver":{"type":"depart","bearing_after":91.0},"name":"Ring"});
        assert_eq!(osrm_text(&s, true).0, "Richtung Osten starten auf Ring");
    }
}
