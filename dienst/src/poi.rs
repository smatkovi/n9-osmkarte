//! Places on the map: restaurants and cafés, shops, accommodation, useful
//! things (pharmacy, toilets, drinking water, cash machine, ...) and sights,
//! from OpenStreetMap through the Overpass API.
//!
//!   poi {s, w, n, o, wochentag, minute, server}
//!     -> {punkte: [{lat, lon, name, art, gruppe, osm, offen}], fehler?}
//!
//! The public Overpass servers are often busy or down (the toilet app on
//! Sailfish saw the same). So:
//! * the request goes to one server after the other until one answers; a
//!   server that failed is skipped for 10 minutes;
//! * places are fetched per tile of zoom level 15 (about 1 km) and kept
//!   until the cache is emptied in the settings: places already seen cost no
//!   network and still show when every server is busy, and a moved map asks
//!   only for the new tiles;
//! * a tile older than `pruefen_tage` (setting, default 7) is checked first
//!   with a tiny count query: how many of its places changed since the copy
//!   was made (Overpass "newer")? Only then it is loaded again; otherwise the
//!   copy counts as checked. Deleted places are not seen by that check, they
//!   go at the next full reload.
//!
//! The tags of the loaded places stay in memory, so the place panel shows
//! opening hours without another request (see details.rs); a place not in
//! memory is looked up in its stored tile (tags_lesen).
//!
//! Tiles of an offline area (offline.rs) live in `dauer`
//! (~/.local/share/osmkarte/offline/orte) and win over the cache; they are
//! checked and renewed there like the others. Without network the stored
//! copy is used at once and no error is shown.

use crate::details;
use crate::netz::{Netz, Rumpf};
use crate::protokoll;
use crate::suche::art_text;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

pub const SERVER: [&str; 4] = [
    "https://overpass-api.de/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
];
pub const KACHEL_Z: u32 = 15;
const SPERRE: Duration = Duration::from_secs(600);

static GESPERRT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

pub struct Ablage {
    ordner: PathBuf,
    dauer: PathBuf,
    pub tags: Mutex<HashMap<String, Value>>,
}

impl Ablage {
    pub fn neu(ordner: PathBuf, dauer: PathBuf) -> Ablage {
        Ablage {
            ordner,
            dauer,
            tags: Mutex::new(HashMap::new()),
        }
    }

    /// The file of a tile: the offline area's copy if there is one
    fn datei(&self, x: u32, y: u32) -> PathBuf {
        let name = datei_name(x, y);
        let d = self.dauer.join(&name);
        if d.exists() {
            d
        } else {
            self.ordner.join(name)
        }
    }
}

impl Ablage {
    /// The places of all stored tiles within `radius` metres (map cache
    /// and offline areas), for searching without network.
    pub fn gespeicherte(&self, lat: f64, lon: f64, radius: f64) -> Vec<Value> {
        let dlat = radius / 110_540.0;
        let dlon = radius / (111_320.0 * lat.to_radians().cos().max(0.05));
        let (x0, y0) = kachel(lat + dlat, lon - dlon);
        let (x1, y1) = kachel(lat - dlat, lon + dlon);
        let mut aus = Vec::new();
        let mut gesehen = std::collections::HashSet::new();
        for x in x0..=x1 {
            for y in y0..=y1 {
                let text = match std::fs::read_to_string(self.datei(x, y)) {
                    Ok(t) => t,
                    Err(_) => continue,
                };
                let d: Value = match serde_json::from_str(&text) {
                    Ok(d) => d,
                    Err(_) => continue,
                };
                if let Some(Value::Array(l)) = d.get("elements") {
                    for e in l {
                        if let Some(id) = osm_id(e) {
                            if gesehen.insert(id) {
                                aus.push(e.clone());
                            }
                        }
                    }
                }
            }
        }
        aus
    }
}

pub fn datei_name(x: u32, y: u32) -> String {
    format!("{}-{}-{}.json", KACHEL_Z, x, y)
}

/// Position of an Overpass element (node, or the centre of a way/relation)
pub fn lage(e: &Value) -> Option<(f64, f64)> {
    let lat = e.get("lat").or_else(|| e.pointer("/center/lat")).and_then(|x| x.as_f64())?;
    let lon = e.get("lon").or_else(|| e.pointer("/center/lon")).and_then(|x| x.as_f64())?;
    Some((lat, lon))
}

/// "N123" / "W45" / "R6" of an Overpass element
pub fn osm_id(e: &Value) -> Option<String> {
    let typ = match e.get("type").and_then(|x| x.as_str()).unwrap_or("") {
        "node" => "N",
        "way" => "W",
        "relation" => "R",
        _ => return None,
    };
    Some(format!("{}{}", typ, e.get("id").and_then(|x| x.as_u64()).unwrap_or(0)))
}

/// Tags of a place from the stored tile at its position (offline details)
pub fn tags_lesen(ablage: &Ablage, lat: f64, lon: f64, osm: &str) -> Option<Value> {
    let (x, y) = kachel(lat, lon);
    // a way's centre can sit in the neighbouring tile
    for (dx, dy) in [(0i64, 0i64), (-1, 0), (1, 0), (0, -1), (0, 1)] {
        let (xx, yy) = (x as i64 + dx, y as i64 + dy);
        if xx < 0 || yy < 0 {
            continue;
        }
        let text = match std::fs::read_to_string(ablage.datei(xx as u32, yy as u32)) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let d: Value = match serde_json::from_str(&text) {
            Ok(d) => d,
            Err(_) => continue,
        };
        for e in d.get("elements").and_then(|x| x.as_array()).into_iter().flatten() {
            if osm_id(e).as_deref() == Some(osm) {
                return e.get("tags").cloned();
            }
        }
    }
    None
}

pub fn kachel(lat: f64, lon: f64) -> (u32, u32) {
    let n = (1u32 << KACHEL_Z) as f64;
    let x = ((lon + 180.0) / 360.0 * n).floor().clamp(0.0, n - 1.0) as u32;
    let r = lat.to_radians();
    let y = ((1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n)
        .floor()
        .clamp(0.0, n - 1.0) as u32;
    (x, y)
}

/// (s, w, n, o) of a tile
pub fn rahmen(x: u32, y: u32) -> (f64, f64, f64, f64) {
    let n = (1u32 << KACHEL_Z) as f64;
    let lon = |x: f64| x / n * 360.0 - 180.0;
    let lat = |y: f64| {
        (std::f64::consts::PI * (1.0 - 2.0 * y / n))
            .sinh()
            .atan()
            .to_degrees()
    };
    (
        lat(y as f64 + 1.0),
        lon(x as f64),
        lat(y as f64),
        lon(x as f64 + 1.0),
    )
}

/// The query for a tile; with `seit` (ISO time) only a count of the places
/// changed since then.
fn abfrage(r: (f64, f64, f64, f64), seit: Option<&str>) -> String {
    abfrage_mit(r, seit, 25)
}

/// Like abfrage, with a longer server timeout for the big blocks of the
/// offline download.
pub fn abfrage_mit(r: (f64, f64, f64, f64), seit: Option<&str>, zeit: u32) -> String {
    let b = format!("{:.5},{:.5},{:.5},{:.5}", r.0, r.1, r.2, r.3);
    let neu = seit
        .map(|t| format!("(newer:\"{}\")", t))
        .unwrap_or_default();
    let aus = if seit.is_some() {
        "out count;"
    } else {
        "out center tags;"
    };
    format!(
        "[out:json][timeout:{z}];(\
         nwr[\"amenity\"~\"^(restaurant|cafe|bar|pub|fast_food|biergarten|ice_cream|pharmacy|toilets|drinking_water|atm|bank|fuel|post_office|charging_station)$\"]({b}){n};\
         nwr[\"shop\"]({b}){n};\
         nwr[\"tourism\"~\"^(hotel|hostel|guest_house|apartment|chalet|alpine_hut|wilderness_hut|camp_site|museum|viewpoint|attraction)$\"]({b}){n};\
         );{a}",
        b = b, n = neu, a = aus, z = zeit
    )
}

fn iso(t: SystemTime) -> String {
    let s = t
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format!(
        "{}T{:02}:{:02}:00Z",
        crate::zeit::datum_text(s.div_euclid(86400)),
        s.rem_euclid(86400) / 3600,
        s.rem_euclid(3600) / 60
    )
}

fn gesperrt(server: &str) -> bool {
    let g = GESPERRT.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()
        .and_then(|m| m.get(server))
        .map(|t| t.elapsed() < SPERRE)
        .unwrap_or(false)
}

fn sperren(server: &str) {
    let mut g = GESPERRT.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(HashMap::new)
        .insert(server.to_string(), Instant::now());
}

/// Asks the servers in turn; Ok(raw JSON text) from the first that answers.
pub fn holen(netz: &Netz, q: &str, wahl: &str) -> Result<String, String> {
    let liste: Vec<&str> = if wahl.starts_with("https://") {
        vec![wahl]
    } else {
        SERVER.to_vec()
    };
    let mut fehler = Vec::new();
    // first the ones not blocked, then (if all are) the blocked ones anyway
    let mut reihe: Vec<&str> = liste.iter().cloned().filter(|s| !gesperrt(s)).collect();
    reihe.extend(liste.iter().cloned().filter(|s| gesperrt(s)));
    for server in reihe {
        let form = format!(
            "data={}",
            url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>()
        );
        match netz.senden("POST", server, &[], Rumpf::Form(form), false) {
            // a busy server may answer 200 with no places and a remark
            // "runtime error: ... timed out": that is no empty area
            Ok(a) if a.status == 200 && a.text.trim_start().starts_with('{') && !laufzeitfehler(&a.text) => {
                return Ok(a.text)
            }
            Ok(a) => {
                fehler.push(format!("{}: {}", kurz(server), a.status));
                sperren(server);
            }
            Err(e) => {
                fehler.push(format!("{}: {}", kurz(server), e));
                sperren(server);
            }
        }
    }
    if netz.eben_offline() && fehler.iter().all(|f| f.contains("Netzwerkfehler") || f.contains("Keine Verbindung")) {
        return Err("Kein Netz".into());
    }
    Err(format!(
        "Alle Overpass-Server sind gerade überlastet ({})",
        fehler.join("; ")
    ))
}

fn laufzeitfehler(text: &str) -> bool {
    // the remark comes after the elements; only look at the end
    let mut i = text.len().saturating_sub(600);
    while !text.is_char_boundary(i) {
        i += 1;
    }
    let ende = &text[i..];
    ende.contains("\"remark\"") && (ende.contains("runtime error") || ende.contains("timed out") || ende.contains("out of memory"))
}

fn kurz(s: &str) -> &str {
    s.trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or(s)
}

pub fn gruppe(tags: &Value) -> Option<&'static str> {
    let t = |k: &str| tags.get(k).and_then(|x| x.as_str()).unwrap_or("");
    match t("amenity") {
        "restaurant" | "cafe" | "bar" | "pub" | "fast_food" | "biergarten" | "ice_cream" => {
            return Some("essen")
        }
        "pharmacy" | "toilets" | "drinking_water" | "atm" | "bank" | "fuel" | "post_office"
        | "charging_station" => return Some("nuetzlich"),
        _ => {}
    }
    if !t("shop").is_empty() {
        return Some("einkauf");
    }
    match t("tourism") {
        "hotel" | "hostel" | "guest_house" | "apartment" | "chalet" | "alpine_hut"
        | "wilderness_hut" | "camp_site" => Some("unterkunft"),
        "museum" | "viewpoint" | "attraction" => Some("sehenswert"),
        _ => None,
    }
}

pub fn art(tags: &Value) -> String {
    let t = |k: &str| tags.get(k).and_then(|x| x.as_str()).unwrap_or("");
    for k in ["amenity", "tourism", "shop"] {
        let v = t(k);
        if !v.is_empty() {
            let e = extra_art(k, v);
            if !e.is_empty() {
                return e.to_string();
            }
            return art_text(k, v);
        }
    }
    String::new()
}

fn extra_art(k: &str, v: &str) -> &'static str {
    match (k, v) {
        ("amenity", "bar") => "Bar",
        ("amenity", "pub") => "Pub",
        ("amenity", "fast_food") => "Imbiss",
        ("amenity", "biergarten") => "Biergarten",
        ("amenity", "ice_cream") => "Eis",
        ("amenity", "drinking_water") => "Trinkwasser",
        ("amenity", "atm") => "Bankomat",
        ("amenity", "bank") => "Bank",
        ("amenity", "post_office") => "Post",
        ("amenity", "charging_station") => "Ladestation",
        ("tourism", "apartment") | ("tourism", "chalet") => "Unterkunft",
        ("tourism", "camp_site") => "Zeltplatz",
        ("tourism", "attraction") => "Sehenswürdigkeit",
        ("shop", "bakery") => "Bäckerei",
        ("shop", "convenience") => "Laden",
        _ => "",
    }
}

fn alter(p: &Path) -> Option<(SystemTime, Duration)> {
    let t = std::fs::metadata(p).and_then(|m| m.modified()).ok()?;
    Some((
        t,
        SystemTime::now()
            .duration_since(t)
            .unwrap_or(Duration::ZERO),
    ))
}

pub fn speichern(datei: &Path, text: &str) {
    if let Some(o) = datei.parent() {
        let _ = std::fs::create_dir_all(o);
    }
    let neben = datei.with_extension("neu");
    if std::fs::write(&neben, text).is_ok() {
        let _ = std::fs::rename(&neben, datei);
    }
}

/// Count from an Overpass "out count" answer
fn anzahl(text: &str) -> Option<u64> {
    let d: Value = serde_json::from_str(text).ok()?;
    d.pointer("/elements/0/tags/total")?.as_str()?.parse().ok()
}

/// One tile: (raw Overpass JSON, error text, time of the copy)
fn kachel_holen(
    netz: &Netz,
    ablage: &Ablage,
    x: u32,
    y: u32,
    wahl: &str,
    pruefen: Duration,
) -> (Option<String>, String, Option<SystemTime>) {
    let mut fehler = String::new();
    let datei = ablage.datei(x, y);
    let r = rahmen(x, y);
    let text = match alter(&datei) {
        Some((_, a)) if a < pruefen => std::fs::read_to_string(&datei).ok(),
        // no network just now: the stored copy, without an error
        Some(_) if netz.eben_offline() => std::fs::read_to_string(&datei).ok(),
        Some((t, _)) => {
            // old copy: anything new since then?
            match holen(netz, &abfrage(r, Some(&iso(t))), wahl).map(|a| anzahl(&a)) {
                Ok(Some(0)) => {
                    protokoll(&format!("poi: {}/{} unverändert seit {}", x, y, iso(t)));
                    let alt = std::fs::read_to_string(&datei).ok();
                    if let Some(a) = &alt {
                        speichern(&datei, a); // checked now
                    }
                    alt
                }
                Ok(_) => match holen(netz, &abfrage(r, None), wahl) {
                    Ok(t) => {
                        speichern(&datei, &t);
                        Some(t)
                    }
                    Err(e) => {
                        fehler = e.clone();
                        std::fs::read_to_string(&datei).ok()
                    }
                },
                Err(e) => {
                    fehler = e.clone();
                    std::fs::read_to_string(&datei).ok()
                }
            }
        }
        None if netz.eben_offline() => {
            fehler = "Kein Netz – hier sind keine Orte gespeichert".into();
            None
        }
        None => match holen(netz, &abfrage(r, None), wahl) {
            Ok(t) => {
                speichern(&datei, &t);
                Some(t)
            }
            Err(e) => {
                protokoll(&format!("poi: {}", e));
                fehler = e.clone();
                None
            }
        },
    };
    let t = alter(&datei).map(|a| a.0);
    (text, fehler, t)
}

pub fn laden(netz: &Netz, ablage: &Ablage, w: &Value) -> Result<Value, String> {
    let f = |k: &str| w.get(k).and_then(|x| x.as_f64());
    let (s, wl, n, o) = match (f("s"), f("w"), f("n"), f("o")) {
        (Some(s), Some(wl), Some(n), Some(o)) => (s, wl, n, o),
        _ => return Err("Ausschnitt fehlt".into()),
    };
    let wahl = w.get("server").and_then(|x| x.as_str()).unwrap_or("auto");
    let pruefen = Duration::from_secs(
        (w.get("pruefen_tage")
            .and_then(|x| x.as_f64())
            .unwrap_or(7.0)
            .max(0.0)
            * 86400.0) as u64,
    );
    let tag_js = w.get("wochentag").and_then(|x| x.as_i64()).unwrap_or(1);
    let minute = w.get("minute").and_then(|x| x.as_i64()).unwrap_or(720) as i32;
    let (x0, y0) = kachel(n, wl);
    let (x1, y1) = kachel(s, o);
    if (x1 - x0 + 1) * (y1 - y0 + 1) > 9 {
        return Ok(json!({ "punkte": [], "zu_gross": true }));
    }
    let mut punkte = Vec::new();
    let mut fehler = String::new();
    let mut gesehen = std::collections::HashSet::new();
    let mut stand: Option<SystemTime> = None; // oldest copy shown
                                              // fetch (two tiles at a time: Overpass allows two slots per address)
    let mut kacheln = Vec::new();
    for x in x0..=x1 {
        for y in y0..=y1 {
            kacheln.push((x, y));
        }
    }
    let mut texte: Vec<(Option<String>, String, Option<SystemTime>)> = Vec::new();
    for paar in kacheln.chunks(2) {
        let teil: Vec<(Option<String>, String, Option<SystemTime>)> =
            std::thread::scope(|bereich| {
                let griffe: Vec<_> = paar
                    .iter()
                    .map(|&(x, y)| {
                        bereich.spawn(move || kachel_holen(netz, ablage, x, y, wahl, pruefen))
                    })
                    .collect();
                griffe
                    .into_iter()
                    .map(|g| g.join().unwrap_or((None, String::new(), None)))
                    .collect()
            });
        texte.extend(teil);
    }
    for (text, f, t) in texte {
        if !f.is_empty() {
            fehler = f;
        }
        if let Some(t) = t {
            if stand.map(|s| t < s).unwrap_or(true) {
                stand = Some(t);
            }
        }
        let d: Value = match text.and_then(|t| serde_json::from_str(&t).ok()) {
            Some(d) => d,
            None => continue,
        };
        let mut tags_merken = ablage.tags.lock().unwrap_or_else(|e| e.into_inner());
        for e in d
            .get("elements")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
        {
            let tags = e.get("tags").cloned().unwrap_or(json!({}));
            let gr = match gruppe(&tags) {
                Some(g) => g,
                None => continue,
            };
            let (lat, lon) = match lage(&e) {
                Some(l) => l,
                None => continue,
            };
            let osm = match osm_id(&e) {
                Some(o) => o,
                None => continue,
            };
            if !gesehen.insert(osm.clone()) {
                continue;
            }
            let roh = tags
                .get("opening_hours")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let (offen, _) = details::oeffnung(roh, ((tag_js + 6) % 7) as usize, minute);
            let name = tags
                .get("name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            punkte.push(json!({
                "lat": (lat * 1e6).round() / 1e6, "lon": (lon * 1e6).round() / 1e6,
                "name": name, "art": art(&tags), "gruppe": gr, "osm": osm, "offen": offen,
            }));
            tags_merken.insert(osm, tags);
        }
    }
    let mut aus = json!({ "punkte": punkte });
    if let Some(t) = stand {
        let s = t
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        aus["stand"] = json!(s);
    }
    if !fehler.is_empty() {
        aus["fehler"] = json!(fehler);
    }
    Ok(aus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kacheln() {
        let (x, y) = kachel(48.2082, 16.3738);
        let r = rahmen(x, y);
        assert!(r.0 <= 48.2082 && 48.2082 <= r.2 && r.1 <= 16.3738 && 16.3738 <= r.3);
    }

    #[test]
    fn zaehlen() {
        assert_eq!(
            anzahl(
                r#"{"elements":[{"type":"count","id":0,"tags":{"nodes":"2","ways":"1","relations":"0","total":"3"}}]}"#
            ),
            Some(3)
        );
        assert!(abfrage((1.0, 2.0, 3.0, 4.0), Some("2026-12-01T00:00:00Z"))
            .contains("(newer:\"2026-12-01T00:00:00Z\");"));
    }

    #[test]
    fn fehler_erkennen() {
        assert!(laufzeitfehler(r#"{"version":0.6,"elements":[],"remark":"runtime error: Query timed out in \"query\" at line 1 after 26 seconds."}"#));
        assert!(!laufzeitfehler(r#"{"version":0.6,"elements":[{"type":"node","id":1}]}"#));
    }

    #[test]
    fn gruppen() {
        assert_eq!(gruppe(&json!({"amenity":"cafe"})), Some("essen"));
        assert_eq!(gruppe(&json!({"shop":"bakery"})), Some("einkauf"));
        assert_eq!(gruppe(&json!({"tourism":"alpine_hut"})), Some("unterkunft"));
        assert_eq!(gruppe(&json!({"amenity":"bench"})), None);
        assert_eq!(art(&json!({"shop":"bakery"})), "Bäckerei");
    }
}
