//! Offline areas: a city (or the visible map) downloaded once, map tiles
//! and places with their opening hours, kept until deleted in the app.
//!
//!   offline_schaetzen {s, w, n, o, ebene}  -> {kacheln, zmax, mb}
//!   offline_laden {id?, name, s, w, n, o, ebene, server}
//!                                         starts the download in the background
//!   offline_stand                         -> {laeuft, name, schritt, fertig, gesamt, fehler, gebiete}
//!   offline_abbrechen
//!   offline_loeschen {id}
//!
//! Everything lives in ~/.local/share/osmkarte/offline, not in the cache,
//! so "Cache leeren" does not touch it:
//!
//!   gebiete.json                 the list of areas
//!   kacheln/<ebene>/<z>/<x>/<y>.png
//!   orte/15-<x>-<y>.json         the places of a zoom-15 tile (Overpass JSON)
//!   index/<id>.json              names of the area's places, for searching
//!                                without network
//!   wege/<x>_<y>.zelle           street data for routes on the phone
//!                                (BRouter cells, see brouter/), the area
//!                                plus WEGE_RAND around it
//!
//! The tile server and the places look there first (kacheln.rs, poi.rs) and
//! renew what they find there in place when online.
//!
//! Map tiles go up to zoom 16 only: the OpenStreetMap tile policy forbids
//! downloading larger areas at zoom 17 and above for offline use. Closer
//! in, the map shows the zoom-16 tile enlarged. At most GRENZE tiles per
//! area (the zoom is lowered for big cities), one download at a time
//! next to the map's own (two in all, kacheln::SCHRANKE).
//!
//! Places come in blocks of BLOCK x BLOCK zoom-15 tiles (one Overpass
//! request each, about 4 km), split into the tile files the map uses.
//! Starting an area again continues an interrupted download: tiles younger
//! than 30 days and place blocks younger than 7 days are kept.

use crate::netz::Netz;
use crate::{kacheln, poi, protokoll};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

const ZMIN: u32 = 8;
const ZMAX: u32 = 16;
const GRENZE: u64 = 6000;
const BLOCK: u32 = 5;
const KACHEL_FRISCH: Duration = Duration::from_secs(30 * 86400);
const ORTE_FRISCH: Duration = Duration::from_secs(7 * 86400);
/// routes may leave the city a little: street data reaches this far beyond
const WEGE_RAND: f64 = 3000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rahmen {
    pub s: f64,
    pub w: f64,
    pub n: f64,
    pub o: f64,
}

impl Rahmen {
    fn aus(w: &Value) -> Result<Rahmen, String> {
        let f = |k: &str| w.get(k).and_then(|x| x.as_f64());
        let r = match (f("s"), f("w"), f("n"), f("o")) {
            (Some(s), Some(wl), Some(n), Some(o)) => Rahmen { s, w: wl, n, o },
            _ => return Err("Gebiet fehlt".into()),
        };
        if !(r.s < r.n && r.w < r.o) || r.s < -85.0 || r.n > 85.0 || r.w < -180.0 || r.o > 180.0 {
            return Err("Ungültiges Gebiet".into());
        }
        if r.n - r.s > 1.0 || r.o - r.w > 1.5 {
            return Err("Das Gebiet ist zu groß (höchstens etwa eine Stadt mit Umland)".into());
        }
        Ok(r)
    }
}

fn x_von(lon: f64, z: u32) -> u32 {
    let n = (1u64 << z) as f64;
    ((lon + 180.0) / 360.0 * n).floor().clamp(0.0, n - 1.0) as u32
}

fn y_von(lat: f64, z: u32) -> u32 {
    let n = (1u64 << z) as f64;
    let r = lat.clamp(-85.05, 85.05).to_radians();
    ((1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n)
        .floor()
        .clamp(0.0, n - 1.0) as u32
}

/// (x0, x1, y0, y1) of the tiles covering r at zoom z
fn bereich(r: &Rahmen, z: u32) -> (u32, u32, u32, u32) {
    (x_von(r.w, z), x_von(r.o, z), y_von(r.n, z), y_von(r.s, z))
}

fn anzahl_bis(r: &Rahmen, zmax: u32) -> u64 {
    (ZMIN..=zmax)
        .map(|z| {
            let (x0, x1, y0, y1) = bereich(r, z);
            (x1 - x0 + 1) as u64 * (y1 - y0 + 1) as u64
        })
        .sum()
}

/// The deepest zoom (up to 16) that stays within GRENZE tiles
fn zmax_fuer(r: &Rahmen, ebene: &str) -> Option<u32> {
    let oben = kacheln::quelle(ebene).map(|q| q.1).unwrap_or(ZMAX).min(ZMAX);
    (12..=oben).rev().find(|&z| anzahl_bis(r, z) <= GRENZE)
}

#[derive(Clone, Default)]
struct Stand {
    laeuft: bool,
    id: String,
    name: String,
    schritt: String,
    fertig: u64,
    gesamt: u64,
    fehler: String,
}

pub struct Offline {
    pub wurzel: PathBuf,
    cache_kacheln: PathBuf,
    cache_orte: PathBuf,
    stand: Mutex<Stand>,
    abbrechen: AtomicBool,
    liste: Mutex<()>,
}

impl Offline {
    pub fn neu(wurzel: PathBuf, cache_kacheln: PathBuf, cache_orte: PathBuf) -> Offline {
        let _ = std::fs::create_dir_all(&wurzel);
        Offline {
            wurzel,
            cache_kacheln,
            cache_orte,
            stand: Mutex::new(Stand::default()),
            abbrechen: AtomicBool::new(false),
            liste: Mutex::new(()),
        }
    }

    pub fn kacheln(&self) -> PathBuf {
        self.wurzel.join("kacheln")
    }
    pub fn orte(&self) -> PathBuf {
        self.wurzel.join("orte")
    }
    pub fn wege(&self) -> PathBuf {
        self.wurzel.join("wege")
    }
    pub fn fahrplan(&self, id: &str) -> PathBuf {
        self.wurzel.join("fahrplan").join(format!("{}.bin", id))
    }
    /// the timetable of an area holding both points, if one is stored
    pub fn fahrplan_fuer(&self, a: (f64, f64), b: (f64, f64)) -> Option<PathBuf> {
        self.gebiete().into_iter().filter_map(|g| {
            let r = rahmen_von(&g)?;
            let id = g["id"].as_str()?.to_string();
            let p = self.fahrplan(&id);
            let rand = 0.02;
            let drin = |q: (f64, f64)| q.0 >= r.s - rand && q.0 <= r.n + rand && q.1 >= r.w - rand && q.1 <= r.o + rand;
            if drin(a) && drin(b) && p.exists() { Some(p) } else { None }
        }).next()
    }
    fn index(&self, id: &str) -> PathBuf {
        self.wurzel.join("index").join(format!("{}.json", id))
    }

    fn gebiete(&self) -> Vec<Value> {
        std::fs::read(self.wurzel.join("gebiete.json"))
            .ok()
            .and_then(|t| serde_json::from_slice::<Value>(&t).ok())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    }

    fn gebiete_schreiben(&self, l: &[Value]) {
        poi::speichern(&self.wurzel.join("gebiete.json"), &Value::Array(l.to_vec()).to_string());
    }

    /// Replaces (or adds) the area with this id
    fn gebiet_setzen(&self, g: Value) {
        let _sperre = self.liste.lock().unwrap_or_else(|e| e.into_inner());
        let id = g.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let mut l: Vec<Value> = self.gebiete().into_iter().filter(|x| x["id"] != json!(id)).collect();
        l.push(g);
        self.gebiete_schreiben(&l);
    }

    fn stand_setzen(&self, f: impl FnOnce(&mut Stand)) {
        let mut s = self.stand.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
    }
}

fn rahmen_von(g: &Value) -> Option<Rahmen> {
    Some(Rahmen {
        s: g.get("s")?.as_f64()?,
        w: g.get("w")?.as_f64()?,
        n: g.get("n")?.as_f64()?,
        o: g.get("o")?.as_f64()?,
    })
}

fn jetzt() -> i64 {
    SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn schaetzen(w: &Value) -> Result<Value, String> {
    let r = Rahmen::aus(w)?;
    let ebene = w.get("ebene").and_then(|x| x.as_str()).unwrap_or("osm");
    let z = zmax_fuer(&r, ebene).ok_or("Das Gebiet ist zu groß für eine Offline-Karte")?;
    let n = anzahl_bis(&r, z);
    // a city tile is about 15 kB (OpenTopoMap more), the places some MB
    let kb = if ebene == "topo" { 25 } else { 15 };
    Ok(json!({ "kacheln": n, "zmax": z, "mb": (n * kb / 1024).max(1) }))
}

pub fn stand(off: &Offline) -> Value {
    let s = off.stand.lock().unwrap_or_else(|e| e.into_inner()).clone();
    json!({
        "laeuft": s.laeuft, "id": s.id, "name": s.name, "schritt": s.schritt,
        "fertig": s.fertig, "gesamt": s.gesamt, "fehler": s.fehler,
        "gebiete": off.gebiete(),
    })
}

pub fn abbrechen(off: &Offline) -> Value {
    off.abbrechen.store(true, Ordering::SeqCst);
    json!({})
}

pub fn laden(off: &Arc<Offline>, netz: &Arc<Netz>, w: &Value) -> Result<Value, String> {
    let r = Rahmen::aus(w)?;
    let ebene = match w.get("ebene").and_then(|x| x.as_str()).unwrap_or("osm") {
        "topo" => "topo",
        _ => "osm",
    };
    let zmax = zmax_fuer(&r, ebene).ok_or("Das Gebiet ist zu groß für eine Offline-Karte")?;
    let name = w.get("name").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let name = if name.is_empty() { "Gebiet".to_string() } else { name };
    let id = match w.get("id").and_then(|x| x.as_str()) {
        Some(i) if !i.is_empty() && i.chars().all(|c| c.is_ascii_alphanumeric()) => i.to_string(),
        _ => format!("g{}", jetzt()),
    };
    let server = w.get("server").and_then(|x| x.as_str()).unwrap_or("auto").to_string();
    {
        let mut s = off.stand.lock().unwrap_or_else(|e| e.into_inner());
        if s.laeuft {
            return Err(format!("Es wird schon „{}“ geladen", s.name));
        }
        *s = Stand { laeuft: true, id: id.clone(), name: name.clone(), schritt: "Karte".into(), ..Stand::default() };
    }
    off.abbrechen.store(false, Ordering::SeqCst);
    let mut gebiet = json!({
        "id": id, "name": name, "s": r.s, "w": r.w, "n": r.n, "o": r.o,
        "ebene": ebene, "zmax": zmax, "stand": jetzt(), "kacheln": 0, "orte": 0,
        "bytes": 0, "vollstaendig": false,
    });
    // in the list from the start: an interrupted area can be continued
    // or deleted
    if let Some(alt) = off.gebiete().into_iter().find(|g| g["id"] == json!(id)) {
        for k in ["kacheln", "orte", "bytes"] {
            gebiet[k] = alt[k].clone();
        }
    }
    off.gebiet_setzen(gebiet.clone());
    let antwort = json!({ "id": id });
    let (off, netz) = (off.clone(), netz.clone());
    std::thread::spawn(move || {
        let ergebnis = herunterladen(&off, &netz, &r, ebene, zmax, &id, &server);
        match ergebnis {
            Ok((kacheln, orte, bytes, fehlend)) => {
                gebiet["kacheln"] = json!(kacheln);
                gebiet["orte"] = json!(orte);
                gebiet["bytes"] = json!(bytes);
                gebiet["stand"] = json!(jetzt());
                gebiet["vollstaendig"] = json!(fehlend == 0);
                gebiet["fehlend"] = json!(fehlend);
                off.gebiet_setzen(gebiet);
                off.stand_setzen(|s| {
                    s.laeuft = false;
                    s.schritt = "fertig".into();
                    if fehlend > 0 && s.fehler.is_empty() {
                        s.fehler = format!("{} Teile fehlen – später nochmal „Aktualisieren“", fehlend);
                    }
                });
            }
            Err(e) => {
                protokoll(&format!("offline: {}", e));
                off.stand_setzen(|s| {
                    s.laeuft = false;
                    s.schritt = "abgebrochen".into();
                    s.fehler = e;
                });
            }
        }
    });
    // answers at once; the UI polls offline_stand
    Ok(antwort)
}

/// Ok((tiles, places, bytes, missing parts)); Err when cancelled or offline.
fn herunterladen(off: &Offline, netz: &Netz, r: &Rahmen, ebene: &str, zmax: u32, id: &str, server: &str)
                 -> Result<(u64, u64, u64, u64), String> {
    let gesamt = anzahl_bis(r, zmax);
    off.stand_setzen(|s| { s.schritt = "Karte".into(); s.gesamt = gesamt; s.fertig = 0; });
    protokoll(&format!("offline: {} – {} Kacheln bis z{}", id, gesamt, zmax));
    let (mut bytes, mut fehlend, mut fertig, mut am_stueck) = (0u64, 0u64, 0u64, 0u32);
    let mut kacheln_fehlend = 0u64;
    for z in ZMIN..=zmax {
        let (x0, x1, y0, y1) = bereich(r, z);
        for x in x0..=x1 {
            for y in y0..=y1 {
                if off.abbrechen.load(Ordering::SeqCst) {
                    return Err("Abgebrochen".into());
                }
                match kacheln::sichern(&off.cache_kacheln, &off.kacheln(), netz, ebene, z, x, y, KACHEL_FRISCH) {
                    Ok(b) => {
                        bytes += b;
                        am_stueck = 0;
                    }
                    Err(e) => {
                        fehlend += 1;
                        kacheln_fehlend += 1;
                        am_stueck += 1;
                        if am_stueck >= 15 {
                            return Err(format!("Download unterbrochen: {}", e));
                        }
                    }
                }
                fertig += 1;
                off.stand_setzen(|s| s.fertig = fertig);
            }
        }
    }

    // places, block by block
    let z = poi::KACHEL_Z;
    let (x0, x1, y0, y1) = bereich(r, z);
    let bloecke: Vec<(u32, u32)> = (x0..=x1)
        .step_by(BLOCK as usize)
        .flat_map(|bx| (y0..=y1).step_by(BLOCK as usize).map(move |by| (bx, by)))
        .collect();
    off.stand_setzen(|s| { s.schritt = "Orte".into(); s.gesamt = bloecke.len() as u64; s.fertig = 0; });
    let mut index: Vec<Value> = Vec::new();
    let mut orte = 0u64;
    for (i, &(bx, by)) in bloecke.iter().enumerate() {
        if off.abbrechen.load(Ordering::SeqCst) {
            return Err("Abgebrochen".into());
        }
        let (ex, ey) = ((bx + BLOCK - 1).min(x1), (by + BLOCK - 1).min(y1));
        let dateien: Vec<(u32, u32, PathBuf)> = (bx..=ex)
            .flat_map(|x| (by..=ey).map(move |y| (x, y)))
            .map(|(x, y)| (x, y, off.orte().join(poi::datei_name(x, y))))
            .collect();
        let frisch = dateien.iter().all(|(_, _, p)| {
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| SystemTime::now().duration_since(t).ok())
                .map(|a| a < ORTE_FRISCH)
                .unwrap_or(false)
        });
        let mut je_kachel: HashMap<(u32, u32), Vec<Value>> = HashMap::new();
        if frisch {
            for (x, y, p) in &dateien {
                let d: Value = std::fs::read(p).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or(Value::Null);
                je_kachel.insert((*x, *y), d["elements"].as_array().cloned().unwrap_or_default());
            }
        } else {
            let (s, _, _, _) = poi::rahmen(bx, ey);
            let (_, wl, n, _) = poi::rahmen(bx, by);
            let (_, _, _, o) = poi::rahmen(ex, by);
            let q = poi::abfrage_mit((s, wl, n, o), None, 120);
            // The public Overpass servers are often full ("retry with
            // exponential backoff", overpass-api.de): wait and try again,
            // then go on; "Fortsetzen" later fetches only what is missing.
            let mut text = None;
            for warten in [15u64, 30, 60, 120, 0] {
                match poi::holen(netz, &q, server) {
                    Ok(t) => {
                        text = Some(t);
                        break;
                    }
                    Err(e) => {
                        protokoll(&format!("offline: Orte-Block {}/{}: {}", bx, by, e));
                        if warten == 0 {
                            off.stand_setzen(|st| st.fehler = e);
                            break;
                        }
                        for rest in (1..=warten).rev() {
                            if off.abbrechen.load(Ordering::SeqCst) {
                                return Err("Abgebrochen".into());
                            }
                            off.stand_setzen(|st| st.fehler = format!(
                                "Overpass ist überlastet – nächster Versuch in {} s", rest));
                            std::thread::sleep(Duration::from_secs(1));
                        }
                    }
                }
            }
            off.stand_setzen(|st| st.fehler.clear());
            let text = match text {
                Some(t) => t,
                None => {
                    fehlend += 1;
                    off.stand_setzen(|st| {
                        st.fertig = i as u64 + 1;
                        st.fehler = "Overpass antwortet nicht – Orte fehlen teilweise".into();
                    });
                    continue;
                }
            };
            let d: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let liste: Vec<(u32, u32)> = dateien.iter().map(|(x, y, _)| (*x, *y)).collect();
            je_kachel = verteilen(&d, &liste);
            for (x, y, p) in &dateien {
                let l = je_kachel.get(&(*x, *y)).cloned().unwrap_or_default();
                poi::speichern(p, &json!({ "elements": l }).to_string());
                let _ = std::fs::remove_file(off.cache_orte.join(poi::datei_name(*x, *y)));
            }
        }
        for (x, y, p) in &dateien {
            bytes += std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            let l = je_kachel.get(&(*x, *y)).cloned().unwrap_or_default();
            orte += indexieren(&l, &mut index);
        }
        off.stand_setzen(|st| st.fertig = i as u64 + 1);
    }
    poi::speichern(&off.index(id), &Value::Array(index).to_string());
    bytes += std::fs::metadata(off.index(id)).map(|m| m.len()).unwrap_or(0);

    // street data for routes without network
    off.stand_setzen(|st| { st.schritt = "Wege".into(); st.fertig = 0; st.gesamt = 0; });
    let zellen = crate::brouter::zellen_fuer(r.s, r.w, r.n, r.o, WEGE_RAND);
    match crate::brouter::laden(netz, &off.wege(), &zellen, &off.abbrechen,
                                |f, g| off.stand_setzen(|st| { st.fertig = f; st.gesamt = g; })) {
        Ok((_, f)) => fehlend += f,
        Err(e) if e == "Abgebrochen" => return Err(e),
        Err(e) => {
            protokoll(&format!("offline: Wege: {}", e));
            off.stand_setzen(|st| st.fehler = format!("Wegedaten: {}", e));
            fehlend += 1;
        }
    }
    for z in &zellen {
        bytes += std::fs::metadata(crate::brouter::daten::Graph::datei(&off.wege(), *z)).map(|m| m.len()).unwrap_or(0);
    }
    Ok((gesamt - kacheln_fehlend, orte, bytes, fehlend))
}

/// The elements of an Overpass answer per zoom-15 tile (by position); every
/// tile of `kacheln` gets a list, empty ones too ("nothing there" is stored).
fn verteilen(d: &Value, kacheln: &[(u32, u32)]) -> HashMap<(u32, u32), Vec<Value>> {
    let mut je: HashMap<(u32, u32), Vec<Value>> = kacheln.iter().map(|&k| (k, Vec::new())).collect();
    for e in d["elements"].as_array().into_iter().flatten() {
        if let Some((lat, lon)) = poi::lage(e) {
            if let Some(l) = je.get_mut(&poi::kachel(lat, lon)) {
                l.push(e.clone());
            }
        }
    }
    je
}

/// Adds the named places of a tile to the search index; returns how many
/// places (named or not) the map will show.
fn indexieren(elemente: &[Value], index: &mut Vec<Value>) -> u64 {
    let mut n = 0;
    for e in elemente {
        let tags = &e["tags"];
        if poi::gruppe(tags).is_none() {
            continue;
        }
        n += 1;
        let name = tags.get("name").and_then(|x| x.as_str()).unwrap_or("");
        if let (false, Some((lat, lon)), Some(osm)) = (name.is_empty(), poi::lage(e), poi::osm_id(e)) {
            index.push(json!({ "name": name, "art": poi::art(tags), "lat": lat, "lon": lon, "osm": osm }));
        }
    }
    n
}

/// Deletes an area; tiles and places that another area also covers stay.
pub fn loeschen(off: &Offline, w: &Value) -> Result<Value, String> {
    let id = w.get("id").and_then(|x| x.as_str()).ok_or("id fehlt")?.to_string();
    {
        let s = off.stand.lock().unwrap_or_else(|e| e.into_inner());
        if s.laeuft && s.id == id {
            return Err("Das Gebiet wird gerade geladen – erst abbrechen".into());
        }
    }
    let _sperre = off.liste.lock().unwrap_or_else(|e| e.into_inner());
    let alle = off.gebiete();
    let g = alle.iter().find(|g| g["id"] == json!(id)).cloned().ok_or("Gebiet nicht gefunden")?;
    let andere: Vec<Value> = alle.into_iter().filter(|x| x["id"] != json!(id)).collect();
    let r = rahmen_von(&g).ok_or("Gebiet ohne Rahmen")?;
    let ebene = g["ebene"].as_str().unwrap_or("osm").to_string();
    let zmax = g["zmax"].as_u64().unwrap_or(ZMAX as u64) as u32;
    let gedeckt = |z: u32, x: u32, y: u32, gleiche_ebene: bool| {
        andere.iter().any(|a| {
            if gleiche_ebene && a["ebene"].as_str().unwrap_or("osm") != ebene {
                return false;
            }
            if gleiche_ebene && z as u64 > a["zmax"].as_u64().unwrap_or(ZMAX as u64) {
                return false;
            }
            match rahmen_von(a) {
                Some(ra) => {
                    let (x0, x1, y0, y1) = bereich(&ra, z);
                    x >= x0 && x <= x1 && y >= y0 && y <= y1
                }
                None => false,
            }
        })
    };
    let wurzel = off.kacheln();
    for z in ZMIN..=zmax {
        let (x0, x1, y0, y1) = bereich(&r, z);
        for x in x0..=x1 {
            for y in y0..=y1 {
                if !gedeckt(z, x, y, true) {
                    let _ = std::fs::remove_file(kacheln::datei_pfad(&wurzel, &ebene, z, x, y));
                }
            }
            let _ = std::fs::remove_dir(wurzel.join(&ebene).join(z.to_string()).join(x.to_string()));
        }
    }
    let (x0, x1, y0, y1) = bereich(&r, poi::KACHEL_Z);
    for x in x0..=x1 {
        for y in y0..=y1 {
            if !gedeckt(poi::KACHEL_Z, x, y, false) {
                let _ = std::fs::remove_file(off.orte().join(poi::datei_name(x, y)));
            }
        }
    }
    // street cells no other area needs
    let behalten: std::collections::HashSet<(i32, i32)> = andere.iter().filter_map(rahmen_von)
        .flat_map(|ra| crate::brouter::zellen_fuer(ra.s, ra.w, ra.n, ra.o, WEGE_RAND)).collect();
    for z in crate::brouter::zellen_fuer(r.s, r.w, r.n, r.o, WEGE_RAND) {
        if !behalten.contains(&z) {
            let _ = std::fs::remove_file(crate::brouter::daten::Graph::datei(&off.wege(), z));
        }
    }
    let _ = std::fs::remove_file(off.index(&id));
    let _ = std::fs::remove_file(off.fahrplan(&id));
    off.gebiete_schreiben(&andere);
    protokoll(&format!("offline: {} gelöscht", id));
    Ok(json!({}))
}

/// Places of the offline areas whose name contains the text, nearest first.
pub fn suchen(off: &Offline, text: &str, lat: Option<f64>, lon: Option<f64>) -> Vec<Value> {
    let t = text.trim().to_lowercase();
    if t.chars().count() < 2 {
        return Vec::new();
    }
    let mut treffer: Vec<(f64, Value)> = Vec::new();
    for g in off.gebiete() {
        let id = g["id"].as_str().unwrap_or("");
        let gebiet = g["name"].as_str().unwrap_or("").to_string();
        let l: Value = match std::fs::read(off.index(id)).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            Some(l) => l,
            None => continue,
        };
        for e in l.as_array().into_iter().flatten() {
            let name = e["name"].as_str().unwrap_or("");
            if !name.to_lowercase().contains(&t) {
                continue;
            }
            let (a, b) = (e["lat"].as_f64().unwrap_or(0.0), e["lon"].as_f64().unwrap_or(0.0));
            let d = match (lat, lon) {
                (Some(la), Some(lo)) => {
                    let dx = (b - lo) * la.to_radians().cos();
                    let dy = a - la;
                    dx * dx + dy * dy
                }
                _ => 0.0,
            };
            let mut v = e.clone();
            v["zusatz"] = json!(format!("offline · {}", gebiet));
            treffer.push((d, v));
        }
    }
    treffer.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut gesehen = std::collections::HashSet::new();
    treffer
        .into_iter()
        .filter(|(_, v)| gesehen.insert(v["osm"].as_str().unwrap_or("").to_string()))
        .take(30)
        .map(|(_, v)| v)
        .collect()
}

/// Bytes of all offline areas (for the settings)
pub fn groesse(off: &Offline) -> u64 {
    kacheln::groesse(&off.wurzel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zaehlen() {
        // Vienna's extent from Photon
        let r = Rahmen { s: 48.1179, w: 16.1818, n: 48.3226, o: 16.5775 };
        let z = zmax_fuer(&r, "osm").unwrap();
        assert!(anzahl_bis(&r, z) <= GRENZE);
        assert!(z >= 15);
        // a small town gets zoom 16
        let k = Rahmen { s: 67.83, w: 20.15, n: 67.88, o: 20.32 };
        assert_eq!(zmax_fuer(&k, "osm"), Some(16));
        let (x0, x1, y0, y1) = bereich(&k, 16);
        assert!(x0 <= x1 && y0 <= y1);
    }

    #[test]
    fn zu_gross() {
        assert!(Rahmen::aus(&json!({"s": 47.0, "w": 9.0, "n": 49.0, "o": 17.0})).is_err());
        assert!(Rahmen::aus(&json!({"s": 48.1, "w": 16.2, "n": 48.3, "o": 16.5})).is_ok());
    }

    #[test]
    fn verteilen_und_index() {
        let a = poi::kachel(48.2085, 16.3725);
        let b = (a.0 + 1, a.1);
        let d = json!({"elements": [
            {"type": "node", "id": 1, "lat": 48.2085, "lon": 16.3725,
             "tags": {"amenity": "cafe", "name": "Café A", "opening_hours": "Mo-Fr 08:00-18:00"}},
            {"type": "way", "id": 2, "center": {"lat": 48.2085, "lon": 16.3725},
             "tags": {"shop": "bakery"}},
            {"type": "node", "id": 3, "lat": 10.0, "lon": 10.0, "tags": {"amenity": "cafe", "name": "weit weg"}},
            {"type": "node", "id": 4, "lat": 48.2085, "lon": 16.3725, "tags": {"amenity": "bench", "name": "Bank"}},
        ]});
        let je = verteilen(&d, &[a, b]);
        assert_eq!(je[&a].len(), 3);
        assert!(je[&b].is_empty());
        let mut index = Vec::new();
        assert_eq!(indexieren(&je[&a], &mut index), 2);     // cafe + bakery, not the bench
        assert_eq!(index.len(), 1);                          // only the named one
        assert_eq!(index[0]["osm"], "N1");
        assert_eq!(index[0]["art"], "Café");
    }

    #[test]
    fn suche_offline() {
        let d = std::env::temp_dir().join(format!("ok-offline-test-{}", std::process::id()));
        let off = Offline::neu(d.clone(), d.join("c"), d.join("co"));
        off.gebiete_schreiben(&[json!({"id": "g1", "name": "Wien", "s": 48.1, "w": 16.2, "n": 48.3, "o": 16.5})]);
        poi::speichern(&off.index("g1"), &json!([
            {"name": "Café Sperl", "art": "Café", "lat": 48.198, "lon": 16.362, "osm": "N1"},
            {"name": "Café Central", "art": "Café", "lat": 48.210, "lon": 16.365, "osm": "N2"},
            {"name": "Billa", "art": "Supermarkt", "lat": 48.2, "lon": 16.37, "osm": "N3"},
        ]).to_string());
        let t = suchen(&off, "café", Some(48.211), Some(16.366));
        assert_eq!(t.len(), 2);
        assert_eq!(t[0]["name"], "Café Central");
        assert_eq!(t[0]["zusatz"], "offline · Wien");
        let _ = std::fs::remove_dir_all(&d);
    }
}

// ------------------------------------------------------------ timetables

fn gebiet(off: &Offline, w: &Value) -> Result<(String, Value, crate::fahrplan::Rahmen), String> {
    let id = w.get("id").and_then(|x| x.as_str()).ok_or("id fehlt")?.to_string();
    let g = off.gebiete().into_iter().find(|g| g["id"] == json!(id)).ok_or("Gebiet nicht gefunden")?;
    let r = rahmen_von(&g).ok_or("Gebiet ohne Rahmen")?;
    Ok((id, g, crate::fahrplan::Rahmen { s: r.s, w: r.w, n: r.n, o: r.o }))
}

pub fn fahrplan_quellen(off: &Offline, netz: &Netz, w: &Value) -> Result<Value, String> {
    let (_, _, r) = gebiet(off, w)?;
    crate::fahrplan::quellen(netz, &r)
}

/// Downloads the chosen feeds in the background (offline_stand shows it).
pub fn fahrplan_laden(off: &Arc<Offline>, netz: &Arc<Netz>, w: &Value) -> Result<Value, String> {
    let (id, g, r) = gebiet(off, w)?;
    let quellen = w.get("quellen").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    if quellen.is_empty() {
        return Err("Keine Fahrplanquelle gewählt".into());
    }
    let schluessel = w.get("schluessel").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let name = g["name"].as_str().unwrap_or("Gebiet").to_string();
    {
        let mut s = off.stand.lock().unwrap_or_else(|e| e.into_inner());
        if s.laeuft {
            return Err(format!("Es wird schon „{}“ geladen", s.name));
        }
        *s = Stand { laeuft: true, id: id.clone(), name: name.clone(), schritt: "Fahrplan".into(), ..Stand::default() };
    }
    off.abbrechen.store(false, Ordering::SeqCst);
    let (off, netz) = (off.clone(), netz.clone());
    std::thread::spawn(move || {
        let cache = off.wurzel.join("fahrplan").join("tmp");
        let ergebnis = crate::fahrplan::laden(&netz, &cache, &off.fahrplan(&id), &r, &quellen, &schluessel, &off.abbrechen,
            |text, f, g| off.stand_setzen(|s| { s.fehler.clear(); s.schritt = "Fahrplan".into(); s.name = format!("{} – {}", name, text); s.fertig = f; s.gesamt = g; }));
        let _ = std::fs::remove_dir_all(&cache);
        match ergebnis {
            Ok(info) => {
                let mut g = off.gebiete().into_iter().find(|x| x["id"] == json!(id)).unwrap_or(g);
                let fehler = info["fehler"].as_str().unwrap_or("").to_string();
                g["fahrplan"] = info;
                off.gebiet_setzen(g);
                off.stand_setzen(|s| { s.laeuft = false; s.name = name.clone(); s.schritt = "fertig".into(); s.fehler = fehler; });
            }
            Err(e) => {
                protokoll(&format!("fahrplan: {}", e));
                off.stand_setzen(|s| { s.laeuft = false; s.name = name.clone(); s.schritt = "abgebrochen".into(); s.fehler = e; });
            }
        }
    });
    Ok(json!({ "id": w["id"] }))
}
