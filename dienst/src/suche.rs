//! Place search and reverse lookup.
//!
//! Two services to choose from (setting "suchdienst"):
//! * photon    photon.komoot.io: search as you type, biased to the map
//!             centre, German names where OSM has them.
//! * nominatim nominatim.openstreetmap.org: the reference geocoder; its
//!             policy allows at most one request per second, so the UI
//!             only asks after typing has stopped.

use crate::netz::{Netz, Rumpf};
use serde_json::{json, Value};

fn kodieren(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn verbinden(teile: &[String]) -> String {
    let mut aus: Vec<&str> = Vec::new();
    for t in teile {
        let t = t.trim();
        if !t.is_empty() && !aus.contains(&t) {
            aus.push(t);
        }
    }
    aus.join(", ")
}

/// Photon properties -> (name, zusatz, art)
pub(crate) fn photon_ort(p: &Value) -> (String, String, String) {
    let strasse = {
        let s = text(p, "street");
        let n = text(p, "housenumber");
        if n.is_empty() { s } else { format!("{} {}", s, n) }
    };
    let mut name = text(p, "name");
    if name.is_empty() {
        name = strasse.clone();
    }
    let ort = {
        let plz = text(p, "postcode");
        let stadt = text(p, "city");
        let stadt = if stadt.is_empty() { text(p, "town") } else { stadt };
        let stadt = if stadt.is_empty() { text(p, "village") } else { stadt };
        format!("{} {}", plz, stadt).trim().to_string()
    };
    let zusatz = verbinden(&[
        if strasse != name { strasse } else { String::new() },
        ort,
        text(p, "county"),
        text(p, "country"),
    ]);
    (name, zusatz, art_text(&text(p, "osm_key"), &text(p, "osm_value")))
}

/// "N123" / "W45" / "R6" from Photon's osm_type + osm_id
pub(crate) fn photon_osm(p: &Value) -> String {
    let typ = text(p, "osm_type");
    let id = p.get("osm_id").and_then(|x| x.as_u64()).unwrap_or(0);
    if typ.is_empty() || id == 0 { String::new() } else { format!("{}{}", typ, id) }
}

/// OSM key/value -> short German label
pub fn art_text(key: &str, value: &str) -> String {
    let t = match (key, value) {
        ("place", "city") => "Stadt",
        ("place", "town") => "Stadt",
        ("place", "village") | ("place", "hamlet") => "Ort",
        ("place", "suburb") | ("place", "quarter") | ("place", "neighbourhood") => "Stadtteil",
        ("railway", "station") | ("railway", "halt") => "Bahnhof",
        ("public_transport", _) | ("highway", "bus_stop") => "Haltestelle",
        ("amenity", "restaurant") => "Restaurant",
        ("amenity", "cafe") => "Café",
        ("amenity", "pharmacy") => "Apotheke",
        ("amenity", "hospital") => "Krankenhaus",
        ("amenity", "fuel") => "Tankstelle",
        ("amenity", "toilets") => "WC",
        ("amenity", "parking") => "Parkplatz",
        ("tourism", "hotel") | ("tourism", "hostel") | ("tourism", "guest_house") => "Unterkunft",
        ("tourism", "alpine_hut") | ("tourism", "wilderness_hut") => "Hütte",
        ("tourism", "viewpoint") => "Aussichtspunkt",
        ("tourism", "museum") => "Museum",
        ("natural", "peak") => "Gipfel",
        ("natural", "water") | ("water", _) => "Gewässer",
        ("shop", "supermarket") => "Supermarkt",
        ("shop", _) => "Geschäft",
        ("highway", _) => "Straße",
        ("building", _) => "Gebäude",
        ("boundary", _) => "Gebiet",
        _ => "",
    };
    t.to_string()
}

pub fn suchen(netz: &Netz, w: &Value) -> Result<Value, String> {
    let q = text(w, "text");
    if q.trim().is_empty() {
        return Ok(json!([]));
    }
    let lat = w.get("lat").and_then(|x| x.as_f64());
    let lon = w.get("lon").and_then(|x| x.as_f64());
    if text(w, "dienst") == "nominatim" {
        return nominatim_suchen(netz, &q, lat, lon);
    }
    let mut url = format!("https://photon.komoot.io/api/?q={}&limit=15&lang=de", kodieren(&q));
    if let (Some(a), Some(o)) = (lat, lon) {
        url += &format!("&lat={:.4}&lon={:.4}", a, o);
    }
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    if a.status != 200 {
        return Err(format!("Suche: Server antwortet mit {}", a.status));
    }
    let d = a.json()?;
    let mut aus = Vec::new();
    for f in d.get("features").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        let c = f.pointer("/geometry/coordinates").and_then(|x| x.as_array());
        let (lon, lat) = match c {
            Some(c) if c.len() >= 2 => (c[0].as_f64().unwrap_or(0.0), c[1].as_f64().unwrap_or(0.0)),
            _ => continue,
        };
        let p = f.get("properties").cloned().unwrap_or(json!({}));
        let (name, zusatz, art) = photon_ort(&p);
        if name.is_empty() {
            continue;
        }
        let mut o = json!({ "name": name, "zusatz": zusatz, "art": art, "lat": lat, "lon": lon,
                            "osm": photon_osm(&p) });
        // extent [minLon, maxLat, maxLon, minLat] -> rahmen [s, w, n, o]
        // (cities, districts): lets the place panel offer "Offline laden"
        if let Some(e) = p.get("extent").and_then(|x| x.as_array()) {
            let v: Vec<f64> = e.iter().filter_map(|x| x.as_f64()).collect();
            if v.len() == 4 && v[3] < v[1] && v[0] < v[2] {
                o["rahmen"] = json!([v[3], v[0], v[1], v[2]]);
            }
        }
        aus.push(o);
    }
    Ok(Value::Array(aus))
}

fn nominatim_suchen(netz: &Netz, q: &str, lat: Option<f64>, lon: Option<f64>) -> Result<Value, String> {
    let mut url = format!(
        "https://nominatim.openstreetmap.org/search?q={}&format=jsonv2&limit=15&addressdetails=1&accept-language=de",
        kodieren(q)
    );
    if let (Some(a), Some(o)) = (lat, lon) {
        // a soft preference for the surroundings, not a limit
        url += &format!("&viewbox={:.3},{:.3},{:.3},{:.3}", o - 1.0, a + 0.6, o + 1.0, a - 0.6);
    }
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    if a.status != 200 {
        return Err(format!("Suche: Server antwortet mit {}", a.status));
    }
    let d = a.json()?;
    let mut aus = Vec::new();
    for e in d.as_array().cloned().unwrap_or_default() {
        let lat: f64 = text(&e, "lat").parse().unwrap_or(0.0);
        let lon: f64 = text(&e, "lon").parse().unwrap_or(0.0);
        let anzeige = text(&e, "display_name");
        let mut name = text(&e, "name");
        let mut teile: Vec<String> = anzeige.split(", ").map(|s| s.to_string()).collect();
        if name.is_empty() && !teile.is_empty() {
            name = teile.remove(0);
        } else if !teile.is_empty() && teile[0] == name {
            teile.remove(0);
        }
        let art = art_text(&text(&e, "category"), &text(&e, "type"));
        let osm = {
            let id = e.get("osm_id").and_then(|x| x.as_u64()).unwrap_or(0);
            match text(&e, "osm_type").as_str() {
                "node" => format!("N{}", id), "way" => format!("W{}", id), "relation" => format!("R{}", id),
                _ => String::new(),
            }
        };
        let mut o = json!({ "name": name, "zusatz": teile.join(", "), "art": art, "lat": lat, "lon": lon, "osm": osm });
        // boundingbox ["s", "n", "w", "o"] as strings
        if let Some(b) = e.get("boundingbox").and_then(|x| x.as_array()) {
            let v: Vec<f64> = b.iter().filter_map(|x| x.as_str().and_then(|t| t.parse().ok())).collect();
            if v.len() == 4 && v[0] < v[1] && v[2] < v[3] && (v[1] - v[0]) * (v[3] - v[2]) > 1e-6 {
                o["rahmen"] = json!([v[0], v[2], v[1], v[3]]);
            }
        }
        aus.push(o);
    }
    Ok(Value::Array(aus))
}

pub fn umkehren(netz: &Netz, w: &Value) -> Result<Value, String> {
    let lat = w.get("lat").and_then(|x| x.as_f64()).ok_or("lat fehlt")?;
    let lon = w.get("lon").and_then(|x| x.as_f64()).ok_or("lon fehlt")?;
    let url = format!("https://photon.komoot.io/reverse?lat={:.6}&lon={:.6}&lang=de&limit=1", lat, lon);
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    let d = a.json().unwrap_or(Value::Null);
    let p = d.pointer("/features/0/properties").cloned();
    match p {
        Some(p) => {
            let (name, zusatz, art) = photon_ort(&p);
            let mut stadt = text(&p, "city");
            for k in ["town", "village", "county"] {
                if stadt.is_empty() {
                    stadt = text(&p, k);
                }
            }
            Ok(json!({ "name": name, "zusatz": zusatz, "art": art, "osm": photon_osm(&p), "stadt": stadt }))
        }
        None => Ok(json!({ "name": "", "zusatz": "" })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photon_namen() {
        let p = json!({"name":"Abisko Östra","street":"Kalle Jons väg","city":"Abisko",
                       "postcode":"981 07","country":"Schweden","osm_key":"railway","osm_value":"station"});
        let (n, z, a) = photon_ort(&p);
        assert_eq!(n, "Abisko Östra");
        assert_eq!(z, "Kalle Jons väg, 981 07 Abisko, Schweden");
        assert_eq!(a, "Bahnhof");
        let p = json!({"street":"Mariahilfer Straße","housenumber":"1","city":"Wien","postcode":"1060"});
        let (n, z, _) = photon_ort(&p);
        assert_eq!(n, "Mariahilfer Straße 1");
        assert_eq!(z, "1060 Wien");
    }
}
