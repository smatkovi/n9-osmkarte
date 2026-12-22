//! Public transport: connections from A to B with walking to and from the
//! stops. Two sources give the same answer:
//!
//! * online   Transitous (api.transitous.org), the community's MOTIS
//!            router over the open timetables of most of the world, with
//!            live delays where the operators publish them;
//! * offline  the timetable stored with an offline area (fahrplan.rs),
//!            searched on the phone itself.
//!
//! Setting "oev_quelle": auto (online, offline when there is no network
//! or Transitous fails), online, offline.
//!
//! Answer:
//!
//!   {quelle, frueher, spaeter (cursors or null), hinweis,
//!    verbindungen: [{abfahrt, ankunft (unix s), dauer, umstiege, fuss (m),
//!                    beine: [Bein], and the route fields of route.rs:
//!                    art "oev", laenge, linie, karte, schritte, profil []}]}
//!
//!   Bein = {art: fuss|bus|tram|ubahn|sbahn|zug|faehre|seilbahn|flug|sonst,
//!           linie, farbe, textfarbe, richtung, betreiber,
//!           von/nach: {name, lat, lon, gleis}, abfahrt, ankunft,
//!           abfahrt_plan, ankunft_plan, echtzeit, ausfall,
//!           halte [names in between], laenge (m), karte [[lat,lon]...]}

use crate::netz::{Netz, Rumpf};
use crate::polylinie::{duennen, lesen_mit};
use crate::route::{duennen_mit_schritten, luftlinie};
use crate::zeit;
use serde_json::{json, Value};

const TRANSITOUS: &str = "https://api.transitous.org/api/v1";

#[derive(Clone, Debug, Default)]
pub struct Halt {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub gleis: String,
}

#[derive(Clone, Debug)]
pub struct Schritt {
    pub text: String,
    pub art: &'static str,
    pub pfeil: Option<f64>,
    pub laenge: f64,
    /// index into the leg's points
    pub idx: usize,
}

#[derive(Clone, Debug)]
pub struct Bein {
    pub art: &'static str,
    pub linie: String,
    pub farbe: String,
    pub textfarbe: String,
    pub richtung: String,
    pub betreiber: String,
    pub von: Halt,
    pub nach: Halt,
    pub abfahrt: i64,
    pub ankunft: i64,
    pub abfahrt_plan: i64,
    pub ankunft_plan: i64,
    pub echtzeit: bool,
    pub ausfall: bool,
    pub halte: Vec<String>,
    pub punkte: Vec<(f64, f64)>,
    pub laenge: f64,
    /// turn by turn, walking legs only
    pub schritte: Vec<Schritt>,
}

impl Bein {
    pub fn fuss(von: Halt, nach: Halt, abfahrt: i64, ankunft: i64, punkte: Vec<(f64, f64)>) -> Bein {
        let punkte = if punkte.len() < 2 { vec![(von.lat, von.lon), (nach.lat, nach.lon)] } else { punkte };
        let laenge = punkte.windows(2).map(|w| luftlinie(w[0], w[1])).sum();
        Bein {
            art: "fuss", linie: String::new(), farbe: String::new(), textfarbe: String::new(),
            richtung: String::new(), betreiber: String::new(), von, nach,
            abfahrt, ankunft, abfahrt_plan: abfahrt, ankunft_plan: ankunft,
            echtzeit: false, ausfall: false, halte: Vec::new(), punkte, laenge, schritte: Vec::new(),
        }
    }
}

pub struct Verbindung {
    pub beine: Vec<Bein>,
}

/// "BUS" (MOTIS) or a GTFS route_type -> our kind
pub fn art_aus_motis(m: &str) -> &'static str {
    match m {
        "WALK" => "fuss",
        "BUS" | "COACH" | "ODM" | "FLEX" => "bus",
        "TRAM" => "tram",
        "SUBWAY" | "METRO" => "ubahn",
        "SUBURBAN" => "sbahn",
        "RAIL" | "HIGHSPEED_RAIL" | "LONG_DISTANCE" | "NIGHT_RAIL" | "REGIONAL_FAST_RAIL" | "REGIONAL_RAIL" => "zug",
        "FERRY" => "faehre",
        "CABLE_CAR" | "FUNICULAR" | "AREAL_LIFT" | "AERIAL_LIFT" => "seilbahn",
        "AIRPLANE" => "flug",
        _ => "sonst",
    }
}

pub fn art_aus_gtfs(t: i64) -> &'static str {
    match t {
        0 | 900..=999 => "tram",
        1 | 401..=402 | 500..=599 => "ubahn",
        109 | 300..=399 => "sbahn",
        2 | 100..=199 | 400 | 403..=499 => "zug",
        3 | 11 | 200..=299 | 700..=899 => "bus",
        4 | 1000..=1299 => "faehre",
        5..=7 | 1300..=1499 => "seilbahn",
        _ => "sonst",
    }
}

pub fn art_name(art: &str) -> &'static str {
    match art {
        "bus" => "Bus",
        "tram" => "Tram",
        "ubahn" => "U-Bahn",
        "sbahn" => "S-Bahn",
        "zug" => "Zug",
        "faehre" => "Fähre",
        "seilbahn" => "Seilbahn",
        "flug" => "Flug",
        "fuss" => "Zu Fuß",
        _ => "Linie",
    }
}

// ------------------------------------------------------------------ output

fn runden(x: f64) -> f64 {
    (x * 1e5).round() / 1e5
}

fn punkte_json(p: &[(f64, f64)]) -> Value {
    Value::Array(p.iter().map(|q| json!([runden(q.0), runden(q.1)])).collect())
}

fn halt_json(h: &Halt) -> Value {
    json!({"name": h.name, "lat": runden(h.lat), "lon": runden(h.lon), "gleis": h.gleis})
}

/// "Bus Lila" / "U1" / "RJ 563"
pub fn linien_text(b: &Bein) -> String {
    let l = b.linie.trim();
    if l.is_empty() {
        return art_name(b.art).to_string();
    }
    // names that already say what they are ("U1", "S7", "RJ 563", "Tåg 94")
    let starts_upper_digit = l.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false)
        && l.chars().any(|c| c.is_ascii_digit()) && l.len() <= 8;
    match b.art {
        "ubahn" | "sbahn" | "zug" if starts_upper_digit => l.to_string(),
        _ => format!("{} {}", art_name(b.art), l),
    }
}

fn verbindung_json(v: &Verbindung) -> Value {
    let beine = &v.beine;
    let abfahrt = beine.first().map(|b| b.abfahrt).unwrap_or(0);
    let ankunft = beine.last().map(|b| b.ankunft).unwrap_or(abfahrt);
    let fahrten = beine.iter().filter(|b| b.art != "fuss").count();
    let fuss: f64 = beine.iter().filter(|b| b.art == "fuss").map(|b| b.laenge).sum();
    let laenge: f64 = beine.iter().map(|b| b.laenge).sum();

    // the whole way as one line, with a step at every turn, every boarding
    // and every getting off: navigation follows it like a walking route
    let mut punkte: Vec<(f64, f64)> = Vec::new();
    let mut marken: Vec<(usize, String, &'static str, Option<f64>, f64)> = Vec::new();
    let n = beine.len();
    for (i, b) in beine.iter().enumerate() {
        let basis = if punkte.is_empty() { 0 } else { punkte.len() - 1 };
        if punkte.is_empty() {
            punkte.extend(b.punkte.iter().cloned());
        } else {
            punkte.extend(b.punkte.iter().skip(1).cloned());
        }
        if b.art == "fuss" {
            if b.schritte.is_empty() {
                let wohin = if i + 1 < n { format!("Zu Fuß zur Haltestelle {}", b.nach.name) } else { "Zu Fuß zum Ziel".into() };
                marken.push((basis, wohin, "start", Some(0.0), b.laenge));
            }
            for s in &b.schritte {
                marken.push((basis + s.idx.min(b.punkte.len().saturating_sub(1)), s.text.clone(), s.art, s.pfeil, s.laenge));
            }
        } else {
            let gleis = if b.von.gleis.is_empty() { String::new() } else { format!(", Gleis/Steig {}", b.von.gleis) };
            let richtung = if b.richtung.is_empty() { String::new() } else { format!(" Richtung {}", b.richtung) };
            marken.push((basis, format!("{} {}{} einsteigen ({}{})", zeit::uhrzeit_ort(b.abfahrt), linien_text(b), richtung, b.von.name, gleis),
                         "einsteigen", Some(0.0), b.laenge));
            let halte = if b.halte.is_empty() { String::new() } else { format!(" nach {} Halten", b.halte.len() + 1) };
            marken.push((basis + b.punkte.len().saturating_sub(1), format!("{} in {} aussteigen{}", zeit::uhrzeit_ort(b.ankunft), b.nach.name, halte),
                         "aussteigen", Some(0.0), 0.0));
        }
    }
    if punkte.len() < 2 {
        if let Some(b) = beine.first() {
            punkte = vec![(b.von.lat, b.von.lon), (b.nach.lat, b.nach.lon)];
        }
    }
    marken.push((punkte.len().saturating_sub(1), "Ziel erreicht".into(), "ziel", None, 0.0));
    let pflicht: Vec<usize> = marken.iter().map(|m| m.0).collect();
    let (linie, idx) = if punkte.len() >= 2 { duennen_mit_schritten(&punkte, &pflicht, 3.0) } else { (punkte.clone(), vec![0; marken.len()]) };
    let mut tol = 5.0;
    let mut karte = duennen(&punkte, tol);
    while karte.len() > 400 && tol < 50_000.0 {
        tol *= 1.6;
        karte = duennen(&punkte, tol);
    }
    let dauer = (ankunft - abfahrt).max(0) as f64;
    let schritte: Vec<Value> = marken.iter().zip(idx.iter()).map(|(m, &i)| {
        let p = linie.get(i).cloned().unwrap_or((0.0, 0.0));
        json!({"text": m.1, "vorher": "", "art": m.2, "pfeil": m.3, "laenge": m.4.round(),
               "dauer": if laenge > 0.0 { (dauer * m.4 / laenge).round() } else { 0.0 },
               "idx": i, "lat": runden(p.0), "lon": runden(p.1)})
    }).collect();

    let beine_json: Vec<Value> = beine.iter().map(|b| {
        let mut t = 4.0;
        let mut k = duennen(&b.punkte, t);
        while k.len() > 150 && t < 50_000.0 {
            t *= 1.6;
            k = duennen(&b.punkte, t);
        }
        json!({
            "art": b.art, "linie": b.linie, "name": if b.art == "fuss" { "Zu Fuß".to_string() } else { linien_text(b) },
            "farbe": b.farbe, "textfarbe": b.textfarbe,
            "richtung": b.richtung, "betreiber": b.betreiber,
            "von": halt_json(&b.von), "nach": halt_json(&b.nach),
            "abfahrt": b.abfahrt, "ankunft": b.ankunft,
            "abfahrt_plan": b.abfahrt_plan, "ankunft_plan": b.ankunft_plan,
            "echtzeit": b.echtzeit, "ausfall": b.ausfall,
            "halte": b.halte, "laenge": b.laenge.round(), "karte": punkte_json(&k),
        })
    }).collect();

    json!({
        "art": "oev",
        "abfahrt": abfahrt, "ankunft": ankunft, "dauer": dauer,
        "umstiege": fahrten.saturating_sub(1), "fahrten": fahrten, "fuss": fuss.round(),
        "ausfall": beine.iter().any(|b| b.ausfall),
        "beine": beine_json,
        "laenge": laenge.round(), "auf": Value::Null, "ab": Value::Null, "profil": [],
        "linie": punkte_json(&linie), "karte": punkte_json(&karte), "schritte": schritte,
    })
}

pub fn ausgeben(v: &[Verbindung], quelle: &str, frueher: Option<String>, spaeter: Option<String>, hinweis: &str) -> Value {
    json!({
        "quelle": quelle,
        "frueher": frueher, "spaeter": spaeter, "hinweis": hinweis,
        "verbindungen": v.iter().map(verbindung_json).collect::<Vec<_>>(),
    })
}

// --------------------------------------------------------------- Transitous

fn kodieren(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn zeitpunkt(v: &Value, k: &str) -> Option<i64> {
    v.get(k).and_then(|x| x.as_str()).and_then(zeit::iso_lesen)
}

fn halt_motis(p: &Value, ersatz: &str) -> Halt {
    let mut name = s(p, "name");
    if name.is_empty() || name == "START" || name == "END" {
        name = ersatz.to_string();
    }
    Halt {
        name,
        lat: p.get("lat").and_then(|x| x.as_f64()).unwrap_or(0.0),
        lon: p.get("lon").and_then(|x| x.as_f64()).unwrap_or(0.0),
        gleis: s(p, "track"),
    }
}

fn linie_motis(g: &Value) -> Vec<(f64, f64)> {
    let text = g.get("points").and_then(|x| x.as_str()).unwrap_or("");
    let stellen = g.get("precision").and_then(|x| x.as_i64()).unwrap_or(6);
    lesen_mit(text, 10f64.powi(stellen as i32))
}

fn farbe(v: &Value, k: &str) -> String {
    let f = s(v, k);
    let f = f.trim_start_matches('#');
    if f.len() == 6 && f.chars().all(|c| c.is_ascii_hexdigit()) { format!("#{}", f.to_lowercase()) } else { String::new() }
}

fn richtung_motis(r: &str) -> (&'static str, &'static str, Option<f64>) {
    match r {
        "DEPART" => ("Losgehen", "start", Some(0.0)),
        "HARD_LEFT" => ("Scharf links", "abbiegen", Some(-135.0)),
        "LEFT" => ("Links", "abbiegen", Some(-90.0)),
        "SLIGHTLY_LEFT" => ("Leicht links", "abbiegen", Some(-45.0)),
        "SLIGHTLY_RIGHT" => ("Leicht rechts", "abbiegen", Some(45.0)),
        "RIGHT" => ("Rechts", "abbiegen", Some(90.0)),
        "HARD_RIGHT" => ("Scharf rechts", "abbiegen", Some(135.0)),
        "UTURN_LEFT" | "UTURN_RIGHT" => ("Umkehren", "abbiegen", Some(180.0)),
        "CIRCLE_CLOCKWISE" | "CIRCLE_COUNTERCLOCKWISE" => ("In den Kreisverkehr", "kreisel", Some(45.0)),
        "STAIRS" => ("Treppe", "weiter", Some(0.0)),
        "ELEVATOR" => ("Aufzug", "weiter", Some(0.0)),
        _ => ("Weiter", "weiter", Some(0.0)),
    }
}

/// The walking steps of a MOTIS leg, indexed into the leg's line.
fn schritte_motis(l: &Value, punkte: &[(f64, f64)], ziel: &str) -> Vec<Schritt> {
    let mut aus = Vec::new();
    let steps = l.get("steps").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let mut suche_ab = 0usize;
    for (k, st) in steps.iter().enumerate() {
        let lauf = st.get("polyline").map(linie_motis).unwrap_or_default();
        let anfang = match lauf.first() {
            Some(p) => *p,
            None => continue,
        };
        // the step begins where its polyline begins: find it on the leg
        let mut idx = suche_ab;
        let mut best = f64::MAX;
        for (i, q) in punkte.iter().enumerate().skip(suche_ab) {
            let d = luftlinie(*q, anfang);
            if d < best {
                best = d;
                idx = i;
            }
            if d < 0.5 {
                break;
            }
        }
        suche_ab = idx;
        let (wort, art, pfeil) = richtung_motis(&s(st, "relativeDirection"));
        let strasse = s(st, "streetName");
        let text = if k == 0 {
            if strasse.is_empty() { format!("Zu Fuß Richtung {}", ziel) } else { format!("Auf {} losgehen", strasse) }
        } else if art == "weiter" && wort == "Weiter" {
            if strasse.is_empty() { "Geradeaus weiter".into() } else { format!("Weiter auf {}", strasse) }
        } else if art == "kreisel" {
            if strasse.is_empty() { wort.to_string() } else { format!("{}, dann auf {}", wort, strasse) }
        } else if art == "weiter" {
            wort.to_string()
        } else if strasse.is_empty() {
            format!("{} abbiegen", wort)
        } else {
            format!("{} auf {}", wort, strasse)
        };
        let art = if k == 0 { "start" } else { art };
        aus.push(Schritt { text, art, pfeil: if k == 0 { Some(0.0) } else { pfeil },
                           laenge: st.get("distance").and_then(|x| x.as_f64()).unwrap_or(0.0), idx });
    }
    // runs of "straight on" are noise in a list: keep only real turns
    let mut gefiltert: Vec<Schritt> = Vec::new();
    for s in aus {
        if s.art == "weiter" {
            if let Some(v) = gefiltert.last_mut() {
                v.laenge += s.laenge;
                continue;
            }
        }
        gefiltert.push(s);
    }
    gefiltert
}

fn bein_motis(l: &Value, ziel_name: &str, start_name: &str) -> Bein {
    let mode = s(l, "mode");
    let art = art_aus_motis(&mode);
    let von = halt_motis(l.get("from").unwrap_or(&Value::Null), start_name);
    let nach = halt_motis(l.get("to").unwrap_or(&Value::Null), ziel_name);
    let punkte = l.get("legGeometry").map(linie_motis).unwrap_or_default();
    let abfahrt = zeitpunkt(l, "startTime").unwrap_or(0);
    let ankunft = zeitpunkt(l, "endTime").unwrap_or(abfahrt);
    let mut b = Bein::fuss(von, nach, abfahrt, ankunft, punkte);
    b.art = art;
    b.abfahrt_plan = zeitpunkt(l, "scheduledStartTime").unwrap_or(abfahrt);
    b.ankunft_plan = zeitpunkt(l, "scheduledEndTime").unwrap_or(ankunft);
    b.echtzeit = l.get("realTime").and_then(|x| x.as_bool()).unwrap_or(false);
    b.ausfall = l.get("cancelled").and_then(|x| x.as_bool()).unwrap_or(false);
    if let Some(d) = l.get("distance").and_then(|x| x.as_f64()) {
        if d > 0.0 {
            b.laenge = d;
        }
    }
    if art == "fuss" {
        let nach_name = b.nach.name.clone();
        b.schritte = schritte_motis(l, &b.punkte, &nach_name);
    } else {
        b.linie = {
            let d = s(l, "displayName");
            if !d.is_empty() { d } else if !s(l, "routeShortName").is_empty() { s(l, "routeShortName") } else { s(l, "routeLongName") }
        };
        b.farbe = farbe(l, "routeColor");
        b.textfarbe = farbe(l, "routeTextColor");
        b.richtung = s(l, "headsign");
        b.betreiber = s(l, "agencyName");
        b.halte = l.get("intermediateStops").and_then(|x| x.as_array()).map(|a| a.iter().map(|h| s(h, "name")).collect()).unwrap_or_default();
    }
    b
}

pub fn transitous(netz: &Netz, w: &Value) -> Result<Value, String> {
    let von = w.get("von").and_then(|x| x.as_array()).ok_or("Start fehlt")?;
    let nach = w.get("nach").and_then(|x| x.as_array()).ok_or("Ziel fehlt")?;
    let zahl = |a: &Vec<Value>, i: usize| a.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0);
    let start_name = w.get("von_name").and_then(|x| x.as_str()).unwrap_or("Start").to_string();
    let ziel_name = w.get("nach_name").and_then(|x| x.as_str()).unwrap_or("Ziel").to_string();
    let mut url = format!(
        "{}/plan?fromPlace={:.6},{:.6}&toPlace={:.6},{:.6}&numItineraries=5&language=de&maxPreTransitTime=1200&maxPostTransitTime=1200",
        TRANSITOUS, zahl(von, 0), zahl(von, 1), zahl(nach, 0), zahl(nach, 1)
    );
    if let Some(c) = w.get("cursor").and_then(|x| x.as_str()).filter(|c| !c.is_empty()) {
        url.push_str(&format!("&pageCursor={}", kodieren(c)));
    }
    if let Some(t) = w.get("zeit").and_then(|x| x.as_i64()).filter(|t| *t > 0) {
        url.push_str(&format!("&time={}", kodieren(&zeit::iso_utc(t))));
    }
    if w.get("ankunft").and_then(|x| x.as_bool()).unwrap_or(false) {
        url.push_str("&arriveBy=true");
    }
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    if a.status != 200 {
        return Err(format!("Transitous antwortet mit {}: {:.120}", a.status, a.text.trim()));
    }
    let d = a.json()?;
    let mut verbindungen: Vec<Verbindung> = Vec::new();
    for it in d.get("itineraries").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        let beine: Vec<Bein> = it.get("legs").and_then(|x| x.as_array()).cloned().unwrap_or_default()
            .iter().map(|l| bein_motis(l, &ziel_name, &start_name)).collect();
        if !beine.is_empty() {
            verbindungen.push(Verbindung { beine });
        }
    }
    // walking all the way, when that is what MOTIS suggests besides
    for it in d.get("direct").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        let beine: Vec<Bein> = it.get("legs").and_then(|x| x.as_array()).cloned().unwrap_or_default()
            .iter().map(|l| bein_motis(l, &ziel_name, &start_name)).collect();
        if beine.len() == 1 && beine[0].art == "fuss" && beine[0].ankunft - beine[0].abfahrt <= 3600 {
            verbindungen.push(Verbindung { beine });
        }
    }
    verbindungen.sort_by_key(|v| (v.beine.first().map(|b| b.abfahrt).unwrap_or(0), v.beine.last().map(|b| b.ankunft).unwrap_or(0)));
    if verbindungen.is_empty() {
        return Err("Keine Verbindung gefunden – hier gibt es vielleicht keine Fahrplandaten.".into());
    }
    let cursor = |k: &str| d.get(k).and_then(|x| x.as_str()).filter(|c| !c.is_empty()).map(|c| c.to_string());
    Ok(ausgeben(&verbindungen, "transitous", cursor("previousPageCursor"), cursor("nextPageCursor"), ""))
}

/// Departures at the stop nearest to (lat, lon): {halt, abfahrten: [{zeit,
/// plan, echtzeit, ausfall, art, linie, name, farbe, textfarbe, richtung, gleis}]}
pub fn abfahrten(netz: &Netz, w: &Value) -> Result<Value, String> {
    let lat = w.get("lat").and_then(|x| x.as_f64()).ok_or("Ort fehlt")?;
    let lon = w.get("lon").and_then(|x| x.as_f64()).ok_or("Ort fehlt")?;
    let url = format!("{}/reverse-geocode?place={:.6},{:.6}&type=STOP", TRANSITOUS, lat, lon);
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    if a.status != 200 {
        return Err(format!("Transitous antwortet mit {}", a.status));
    }
    let treffer = a.json()?;
    // the stop the place means: same name if there is one, else the most
    // important one near by (a big station, not the coach stop beside it)
    let name = w.get("name").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
    let mut beste: Option<(f64, Value)> = None;
    for h in treffer.as_array().cloned().unwrap_or_default() {
        let (a2, o2) = (h.get("lat").and_then(|x| x.as_f64()).unwrap_or(0.0), h.get("lon").and_then(|x| x.as_f64()).unwrap_or(0.0));
        let d = luftlinie((lat, lon), (a2, o2));
        let modes = h.get("modes").and_then(|x| x.as_array()).map(|m| m.len()).unwrap_or(0);
        if d > 400.0 || modes == 0 {
            continue;
        }
        let n = s(&h, "name").to_lowercase();
        let gleich = !name.is_empty() && (n == name || n.ends_with(&format!(" {}", name)) || name.ends_with(&format!(" {}", n)));
        let wert = h.get("importance").and_then(|x| x.as_f64()).unwrap_or(0.0).max(1e-9).ln()
            - d / 150.0 + if gleich { 5.0 } else { 0.0 };
        if beste.as_ref().map(|b| wert > b.0).unwrap_or(true) {
            beste = Some((wert, h));
        }
    }
    let halt = beste.map(|b| b.1).ok_or("Keine Haltestelle in der Nähe")?;
    let id = s(&halt, "id");
    let mut url = format!("{}/stoptimes?stopId={}&n=20&language=de", TRANSITOUS, kodieren(&id));
    if let Some(t) = w.get("zeit").and_then(|x| x.as_i64()).filter(|t| *t > 0) {
        url.push_str(&format!("&time={}", kodieren(&zeit::iso_utc(t))));
    }
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    if a.status != 200 {
        return Err(format!("Transitous antwortet mit {}", a.status));
    }
    let d = a.json()?;
    let mut liste = Vec::new();
    for st in d.get("stopTimes").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        let p = st.get("place").cloned().unwrap_or(Value::Null);
        let zeit = zeitpunkt(&p, "departure").or_else(|| zeitpunkt(&p, "arrival")).unwrap_or(0);
        let plan = zeitpunkt(&p, "scheduledDeparture").unwrap_or(zeit);
        let art = art_aus_motis(&s(&st, "mode"));
        let linie = { let d = s(&st, "displayName"); if d.is_empty() { s(&st, "routeShortName") } else { d } };
        let mut b = Bein::fuss(Halt::default(), Halt::default(), 0, 0, Vec::new());
        b.art = art;
        b.linie = linie.clone();
        liste.push(json!({
            "zeit": zeit, "plan": plan,
            "echtzeit": st.get("realTime").and_then(|x| x.as_bool()).unwrap_or(false),
            "ausfall": st.get("cancelled").and_then(|x| x.as_bool()).unwrap_or(false),
            "art": art, "linie": linie, "name": linien_text(&b),
            "farbe": farbe(&st, "routeColor"), "textfarbe": farbe(&st, "routeTextColor"),
            "richtung": s(&st, "headsign"), "gleis": s(&p, "track"),
        }));
    }
    Ok(json!({"halt": s(&halt, "name"), "lat": halt.get("lat"), "lon": halt.get("lon"), "quelle": "transitous", "abfahrten": liste}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arten() {
        assert_eq!(art_aus_gtfs(3), "bus");
        assert_eq!(art_aus_gtfs(700), "bus");
        assert_eq!(art_aus_gtfs(1), "ubahn");
        assert_eq!(art_aus_gtfs(109), "sbahn");
        assert_eq!(art_aus_gtfs(2), "zug");
        assert_eq!(art_aus_motis("SUBURBAN"), "sbahn");
    }

    #[test]
    fn verbindung_mit_schritten() {
        let a = Halt { name: "A".into(), lat: 48.2, lon: 16.37, gleis: String::new() };
        let b = Halt { name: "B".into(), lat: 48.201, lon: 16.371, gleis: String::new() };
        let c = Halt { name: "C".into(), lat: 48.21, lon: 16.38, gleis: "2".into() };
        let mut fahrt = Bein::fuss(b.clone(), c.clone(), 1000, 1600, vec![(48.201, 16.371), (48.205, 16.375), (48.21, 16.38)]);
        fahrt.art = "ubahn";
        fahrt.linie = "U1".into();
        let v = Verbindung { beine: vec![Bein::fuss(a, b, 700, 1000, Vec::new()), fahrt] };
        let j = verbindung_json(&v);
        assert_eq!(j["umstiege"], 0);
        assert_eq!(j["dauer"], 900.0);
        let s = j["schritte"].as_array().unwrap();
        assert!(s.iter().any(|x| x["art"] == "einsteigen" && x["text"].as_str().unwrap().contains("U1")));
        assert_eq!(s.last().unwrap()["art"], "ziel");
        let n = j["linie"].as_array().unwrap().len();
        assert!(s.iter().all(|x| (x["idx"].as_u64().unwrap() as usize) < n));
    }
}
