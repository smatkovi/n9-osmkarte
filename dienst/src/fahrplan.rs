//! Public transport without network: the timetable of an offline area,
//! cut out of the operators' GTFS feeds, and a connection search on the
//! phone (Connection Scan Algorithm, Dibbelt et al. 2013: all departures of
//! the day sorted by time, scanned once – fast and with little memory).
//!
//!   fahrplan_quellen {id}               feeds serving the area (Transitous
//!                                       knows which: the ids of its stops)
//!   fahrplan_laden {id, quellen, schluessel?}   download + import, background
//!
//! Feeds come from Transitous' copies (api.transitous.org/gtfs, the feeds
//! it routes with, cleaned); Sweden's (Trafiklab) needs a free key of the
//! user's own. A feed is read once, as a stream: only stops in the area
//! (plus FAHRPLAN_RAND) and the trips through them are kept, for the next
//! TAGE days:
//!
//!   offline/fahrplan/<id>.bin
//!
//! Times in a GTFS feed are local times of the operator; converted with
//! its time zone (European rules, zeit::zone_versatz) or the phone's.

use crate::netz::{Netz, Rumpf};
use crate::oev::{self, Bein, Halt, Verbindung};
use crate::zeit;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const TAGE: i64 = 60;
pub const FAHRPLAN_RAND: f64 = 2000.0;
/// walking to/from stops and between them
const GEHEN: f64 = 1.2; // m/s, straight line × UMWEG
const UMWEG: f64 = 1.25;
const ZUGANG: f64 = 1200.0; // m to the first / from the last stop
const UMSTIEG_WEG: f64 = 350.0; // m between stops for a change
const UMSTIEG: i32 = 120; // s to change (also keeps changes few)
const MIRROR: &str = "https://api.transitous.org/gtfs";

// --------------------------------------------------------------- the data

#[derive(Default)]
pub struct Fahrplan {
    pub basis_tag: i64, // days since 1970 (local) of day index 0
    pub zone: String,
    pub halte: Vec<(String, f32, f32, String)>, // name, lat, lon, platform
    pub linien: Vec<(String, u16, String, String, String)>, // name, gtfs type, colour, text colour, agency
    pub texte: Vec<String>,                     // headsigns
    /// import only: GTFS services, bit d = runs on day basis+d
    pub dienste: Vec<u64>,
    /// linie, days (bit d = runs on day basis+d), richtung, first stop-time, count;
    /// sorted by first stop-time. Equal trips on other days are one.
    pub fahrten: Vec<(u32, u64, u32, u32, u32)>,
    /// stop, arrival, departure in 10 s after local midnight (compact: a
    /// big city has millions)
    pub zeiten: Vec<(u16, u16, u16)>,
    /// connections sorted by departure: the stop-time they leave from
    pub verb: Vec<u32>,
    pub wege: Vec<Vec<(u32, u16)>>, // per stop: neighbours with walking seconds
    pub quellen: Vec<String>,
}

fn schreiben_str(w: &mut Vec<u8>, s: &str) {
    w.extend((s.len() as u32).to_le_bytes());
    w.extend(s.as_bytes());
}
struct Leser<'a> {
    d: &'a [u8],
    p: usize,
}
impl<'a> Leser<'a> {
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.d.get(self.p..self.p + 4).ok_or("Fahrplan kaputt")?;
        self.p += 4;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(self.u32()? as i32)
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(self.u32()? as u64 | ((self.u32()? as u64) << 32))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn s(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        let b = self.d.get(self.p..self.p + n).ok_or("Fahrplan kaputt")?;
        self.p += n;
        Ok(String::from_utf8_lossy(b).into_owned())
    }
}

impl Fahrplan {
    pub fn speichern(&self, pfad: &Path) -> Result<(), String> {
        let mut w: Vec<u8> = b"OKFP1".to_vec();
        w.extend((self.basis_tag as u64 as u32).to_le_bytes());
        w.extend(((self.basis_tag as u64) >> 32).to_le_bytes()[..4].iter());
        schreiben_str(&mut w, &self.zone);
        w.extend((self.quellen.len() as u32).to_le_bytes());
        for q in &self.quellen {
            schreiben_str(&mut w, q);
        }
        w.extend((self.halte.len() as u32).to_le_bytes());
        for h in &self.halte {
            schreiben_str(&mut w, &h.0);
            w.extend(h.1.to_bits().to_le_bytes());
            w.extend(h.2.to_bits().to_le_bytes());
            schreiben_str(&mut w, &h.3);
        }
        w.extend((self.linien.len() as u32).to_le_bytes());
        for l in &self.linien {
            schreiben_str(&mut w, &l.0);
            w.extend((l.1 as u32).to_le_bytes());
            schreiben_str(&mut w, &l.2);
            schreiben_str(&mut w, &l.3);
            schreiben_str(&mut w, &l.4);
        }
        w.extend((self.texte.len() as u32).to_le_bytes());
        for t in &self.texte {
            schreiben_str(&mut w, t);
        }
        w.extend((self.fahrten.len() as u32).to_le_bytes());
        for f in &self.fahrten {
            for x in [f.0, f.1 as u32, (f.1 >> 32) as u32, f.2, f.3, f.4] {
                w.extend(x.to_le_bytes());
            }
        }
        w.extend((self.zeiten.len() as u32).to_le_bytes());
        for z in &self.zeiten {
            w.extend(z.0.to_le_bytes());
            w.extend(z.1.to_le_bytes());
            w.extend(z.2.to_le_bytes());
        }
        w.extend((self.verb.len() as u32).to_le_bytes());
        for v in &self.verb {
            w.extend(v.to_le_bytes());
        }
        for n in &self.wege {
            w.extend((n.len() as u32).to_le_bytes());
            for (h, s) in n {
                w.extend(h.to_le_bytes());
                w.extend((*s as u32).to_le_bytes());
            }
        }
        let tmp = pfad.with_extension("tmp");
        if let Some(o) = pfad.parent() {
            let _ = std::fs::create_dir_all(o);
        }
        std::fs::write(&tmp, &w).and_then(|_| std::fs::rename(&tmp, pfad)).map_err(|e| e.to_string())
    }

    /// The timetable, kept in memory after the first request (reading
    /// 20 MB takes the N9 seconds); read again when the file changed.
    pub fn geladen(pfad: &Path) -> Result<std::sync::Arc<Fahrplan>, String> {
        static CACHE: std::sync::Mutex<Option<(PathBuf, Option<std::time::SystemTime>, std::sync::Arc<Fahrplan>)>> = std::sync::Mutex::new(None);
        let stand = std::fs::metadata(pfad).and_then(|m| m.modified()).ok();
        let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((p, t, f)) = c.as_ref() {
            if p == pfad && *t == stand {
                return Ok(f.clone());
            }
        }
        let f = std::sync::Arc::new(Fahrplan::lesen(pfad)?);
        *c = Some((pfad.to_path_buf(), stand, f.clone()));
        Ok(f)
    }

    pub fn lesen(pfad: &Path) -> Result<Fahrplan, String> {
        let d = std::fs::read(pfad).map_err(|_| "Kein Fahrplan gespeichert".to_string())?;
        if !d.starts_with(b"OKFP1") {
            return Err("Fahrplan in altem Format – bitte neu laden".into());
        }
        let mut r = Leser { d: &d, p: 5 };
        let mut f = Fahrplan { basis_tag: r.u64()? as i64, zone: r.s()?, ..Default::default() };
        for _ in 0..r.u32()? {
            f.quellen.push(r.s()?);
        }
        for _ in 0..r.u32()? {
            let n = r.s()?;
            let (a, o) = (r.f32()?, r.f32()?);
            f.halte.push((n, a, o, r.s()?));
        }
        for _ in 0..r.u32()? {
            let n = r.s()?;
            let t = r.u32()? as u16;
            f.linien.push((n, t, r.s()?, r.s()?, r.s()?));
        }
        for _ in 0..r.u32()? {
            f.texte.push(r.s()?);
        }
        for _ in 0..r.u32()? {
            f.fahrten.push((r.u32()?, r.u64()?, r.u32()?, r.u32()?, r.u32()?));
        }
        let n = r.u32()? as usize;
        let roh = r.d.get(r.p..r.p + n * 6).ok_or("Fahrplan kaputt")?;
        f.zeiten = roh.chunks_exact(6).map(|c| (u16::from_le_bytes([c[0], c[1]]), u16::from_le_bytes([c[2], c[3]]), u16::from_le_bytes([c[4], c[5]]))).collect();
        r.p += n * 6;
        let n = r.u32()? as usize;
        let roh = r.d.get(r.p..r.p + n * 4).ok_or("Fahrplan kaputt")?;
        f.verb = roh.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        r.p += n * 4;
        for _ in 0..f.halte.len() {
            let n = r.u32()?;
            let mut l = Vec::with_capacity(n as usize);
            for _ in 0..n {
                l.push((r.u32()?, r.u32()? as u16));
            }
            f.wege.push(l);
        }
        Ok(f)
    }

    fn z_halt(&self, z: u32) -> u32 {
        self.zeiten[z as usize].0 as u32
    }
    fn z_an(&self, z: u32) -> i32 {
        self.zeiten[z as usize].1 as i32 * 10
    }
    fn z_ab(&self, z: u32) -> i32 {
        self.zeiten[z as usize].2 as i32 * 10
    }
    fn ab(&self, v: u32) -> i32 {
        self.z_ab(v)
    }
    /// the trip a stop-time belongs to
    fn fahrt_von(&self, z: u32) -> u32 {
        (self.fahrten.partition_point(|f| f.3 <= z) - 1) as u32
    }

    /// last day with any service (index), for "valid until"
    pub fn bis_tag(&self) -> i64 {
        let alle = self.fahrten.iter().fold(0u64, |a, b| a | b.1);
        if alle == 0 { self.basis_tag } else { self.basis_tag + 63 - alle.leading_zeros() as i64 }
    }

    fn versatz(&self, utc: i64) -> i64 {
        zeit::zone_versatz(&self.zone, utc).unwrap_or_else(|| zeit::ort_versatz(utc))
    }
}

// ------------------------------------------------------------- CSV, zip

/// one CSV line (GTFS: commas, quotes with "" inside)
fn felder(z: &str) -> Vec<String> {
    let mut aus = Vec::new();
    let mut f = String::new();
    let mut zitat = false;
    let mut zeichen = z.trim_end_matches(['\r', '\n']).chars().peekable();
    while let Some(c) = zeichen.next() {
        if zitat {
            if c == '"' {
                if zeichen.peek() == Some(&'"') {
                    f.push('"');
                    zeichen.next();
                } else {
                    zitat = false;
                }
            } else {
                f.push(c);
            }
        } else if c == '"' {
            zitat = true;
        } else if c == ',' {
            aus.push(std::mem::take(&mut f));
        } else {
            f.push(c);
        }
    }
    aus.push(f);
    aus
}

struct Tabelle<R: BufRead> {
    r: R,
    spalten: HashMap<String, usize>,
    zeile: Vec<u8>,
}

impl<R: BufRead> Tabelle<R> {
    fn neu(mut r: R) -> Option<Tabelle<R>> {
        let mut kopf = Vec::new();
        r.read_until(b'\n', &mut kopf).ok()?;
        let kopf = String::from_utf8_lossy(&kopf).trim_start_matches('\u{feff}').to_string();
        let spalten = felder(&kopf).into_iter().enumerate().map(|(i, n)| (n.trim().to_string(), i)).collect();
        Some(Tabelle { r, spalten, zeile: Vec::new() })
    }
    fn spalte(&self, n: &str) -> Option<usize> {
        self.spalten.get(n).copied()
    }
    fn naechste(&mut self) -> Option<Vec<String>> {
        loop {
            self.zeile.clear();
            if self.r.read_until(b'\n', &mut self.zeile).ok()? == 0 {
                return None;
            }
            let t = String::from_utf8_lossy(&self.zeile);
            if t.trim().is_empty() {
                continue;
            }
            return Some(felder(&t));
        }
    }
}

fn feld<'a>(z: &'a [String], i: Option<usize>) -> &'a str {
    i.and_then(|i| z.get(i)).map(|s| s.as_str()).unwrap_or("")
}

fn uhr(s: &str) -> Option<i32> {
    let mut t = s.trim().split(':');
    let h: i32 = t.next()?.trim().parse().ok()?;
    let m: i32 = t.next()?.parse().ok()?;
    let sek: i32 = t.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    Some(h * 3600 + m * 60 + sek)
}

fn datum(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() != 8 {
        return None;
    }
    Some(zeit::tage(s[0..4].parse().ok()?, s[4..6].parse().ok()?, s[6..8].parse().ok()?))
}

fn abstand(a: (f32, f32), b: (f32, f32)) -> f64 {
    crate::route::luftlinie((a.0 as f64, a.1 as f64), (b.0 as f64, b.1 as f64))
}

// ------------------------------------------------------------------ import

pub struct Rahmen {
    pub s: f64,
    pub w: f64,
    pub n: f64,
    pub o: f64,
}

impl Rahmen {
    fn drin(&self, lat: f64, lon: f64) -> bool {
        let dlat = FAHRPLAN_RAND / 111_000.0;
        let dlon = FAHRPLAN_RAND / (111_000.0 * ((self.s + self.n) / 2.0).to_radians().cos().max(0.2));
        lat >= self.s - dlat && lat <= self.n + dlat && lon >= self.w - dlon && lon <= self.o + dlon
    }
}

/// Reads one GTFS zip into `f` (stops of the area, their trips).
pub fn einlesen(zip_pfad: &Path, name: &str, r: &Rahmen, f: &mut Fahrplan, abbrechen: &AtomicBool,
                mut fortschritt: impl FnMut(&str)) -> Result<(), String> {
    let datei = std::fs::File::open(zip_pfad).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(datei).map_err(|e| format!("{}: keine ZIP-Datei ({})", name, e))?;
    let mut oeffnen = |n: &str, z: &mut zip::ZipArchive<std::fs::File>| -> Option<Vec<u8>> {
        let mut e = z.by_name(n).ok()?;
        let mut v = Vec::new();
        e.read_to_end(&mut v).ok()?;
        Some(v)
    };
    let stop = |a: &AtomicBool| a.load(std::sync::atomic::Ordering::SeqCst);

    // agencies: name and time zone
    let mut betreiber: HashMap<String, String> = HashMap::new();
    if let Some(d) = oeffnen("agency.txt", &mut z) {
        if let Some(mut t) = Tabelle::neu(&d[..]) {
            let (i, n, tz) = (t.spalte("agency_id"), t.spalte("agency_name"), t.spalte("agency_timezone"));
            while let Some(zl) = t.naechste() {
                if f.zone.is_empty() {
                    f.zone = feld(&zl, tz).to_string();
                }
                betreiber.insert(feld(&zl, i).to_string(), feld(&zl, n).to_string());
            }
        }
    }
    fortschritt("Haltestellen");
    let mut halt_idx: HashMap<String, u32> = HashMap::new();
    let alt_halte = f.halte.len();
    {
        let d = oeffnen("stops.txt", &mut z).ok_or("stops.txt fehlt")?;
        let mut t = Tabelle::neu(&d[..]).ok_or("stops.txt leer")?;
        let (i, n, la, lo, pc, lt) = (t.spalte("stop_id"), t.spalte("stop_name"), t.spalte("stop_lat"), t.spalte("stop_lon"),
                                      t.spalte("platform_code"), t.spalte("location_type"));
        while let Some(zl) = t.naechste() {
            let typ = feld(&zl, lt);
            if !(typ.is_empty() || typ == "0") {
                continue;
            }
            let (lat, lon) = match (feld(&zl, la).parse::<f64>(), feld(&zl, lo).parse::<f64>()) {
                (Ok(a), Ok(b)) => (a, b),
                _ => continue,
            };
            if !r.drin(lat, lon) {
                continue;
            }
            halt_idx.insert(feld(&zl, i).to_string(), f.halte.len() as u32);
            f.halte.push((feld(&zl, n).to_string(), lat as f32, lon as f32, feld(&zl, pc).to_string()));
        }
    }
    if f.halte.len() > 65_000 {
        return Err("Zu viele Haltestellen – das Gebiet ist zu groß".into());
    }
    if f.halte.len() == alt_halte {
        return Err(format!("{}: keine Haltestelle im Gebiet", name));
    }
    let mut linie_idx: HashMap<String, u32> = HashMap::new();
    {
        let d = oeffnen("routes.txt", &mut z).ok_or("routes.txt fehlt")?;
        let mut t = Tabelle::neu(&d[..]).ok_or("routes.txt leer")?;
        let (i, sn, ln, ty, fa, tf, ag) = (t.spalte("route_id"), t.spalte("route_short_name"), t.spalte("route_long_name"),
                                           t.spalte("route_type"), t.spalte("route_color"), t.spalte("route_text_color"), t.spalte("agency_id"));
        while let Some(zl) = t.naechste() {
            let name = if feld(&zl, sn).is_empty() { feld(&zl, ln) } else { feld(&zl, sn) };
            let farbe = |s: &str| if s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit()) { format!("#{}", s.to_lowercase()) } else { String::new() };
            let b = betreiber.get(feld(&zl, ag)).cloned().or_else(|| betreiber.values().next().cloned()).unwrap_or_default();
            linie_idx.insert(feld(&zl, i).to_string(), f.linien.len() as u32);
            f.linien.push((name.to_string(), feld(&zl, ty).parse().unwrap_or(3), farbe(feld(&zl, fa)), farbe(feld(&zl, tf)), b));
        }
    }
    // services: which of the next TAGE days
    fortschritt("Betriebstage");
    let mut dienst_idx: HashMap<String, u32> = HashMap::new();
    let basis = f.basis_tag;
    let mut dienst = |id: &str, f: &mut Fahrplan| -> u32 {
        *dienst_idx.entry(id.to_string()).or_insert_with(|| { f.dienste.push(0); f.dienste.len() as u32 - 1 })
    };
    if let Some(d) = oeffnen("calendar.txt", &mut z) {
        if let Some(mut t) = Tabelle::neu(&d[..]) {
            let i = t.spalte("service_id");
            let tage: Vec<Option<usize>> = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].iter().map(|n| t.spalte(n)).collect();
            let (sd, ed) = (t.spalte("start_date"), t.spalte("end_date"));
            while let Some(zl) = t.naechste() {
                let k = dienst(feld(&zl, i), f);
                let (von, bis) = (datum(feld(&zl, sd)).unwrap_or(0), datum(feld(&zl, ed)).unwrap_or(0));
                for d in 0..TAGE {
                    let tag = basis + d;
                    if tag < von || tag > bis {
                        continue;
                    }
                    if feld(&zl, tage[zeit::wochentag_von(tag) as usize]) == "1" {
                        f.dienste[k as usize] |= 1 << d;
                    }
                }
            }
        }
    }
    if let Some(d) = oeffnen("calendar_dates.txt", &mut z) {
        if let Some(mut t) = Tabelle::neu(&d[..]) {
            let (i, dt, ex) = (t.spalte("service_id"), t.spalte("date"), t.spalte("exception_type"));
            while let Some(zl) = t.naechste() {
                let tag = match datum(feld(&zl, dt)) { Some(x) => x, None => continue };
                let d = tag - basis;
                if !(0..TAGE).contains(&d) {
                    // still register the id: a trip may use it
                    dienst(feld(&zl, i), f);
                    continue;
                }
                let k = dienst(feld(&zl, i), f) as usize;
                if feld(&zl, ex) == "1" { f.dienste[k] |= 1 << d } else { f.dienste[k] &= !(1u64 << d) }
            }
        }
    }
    if stop(abbrechen) {
        return Err("Abgebrochen".into());
    }
    // trips: only those running in the window
    fortschritt("Fahrten");
    let mut fahrt_info: HashMap<String, (u32, u32, u32)> = HashMap::new();
    let mut text_idx: HashMap<String, u32> = f.texte.iter().enumerate().map(|(i, t)| (t.clone(), i as u32)).collect();
    {
        let e = z.by_name("trips.txt").map_err(|_| "trips.txt fehlt")?;
        let mut t = Tabelle::neu(BufReader::with_capacity(1 << 16, e)).ok_or("trips.txt leer")?;
        let (ti, ri, si, hs) = (t.spalte("trip_id"), t.spalte("route_id"), t.spalte("service_id"), t.spalte("trip_headsign"));
        while let Some(zl) = t.naechste() {
            let d = match dienst_idx.get(feld(&zl, si)) { Some(&d) => d, None => continue };
            if f.dienste[d as usize] == 0 {
                continue;
            }
            let l = match linie_idx.get(feld(&zl, ri)) { Some(&l) => l, None => continue };
            let h = feld(&zl, hs).to_string();
            let hi = *text_idx.entry(h.clone()).or_insert_with(|| { f.texte.push(h); f.texte.len() as u32 - 1 });
            fahrt_info.insert(feld(&zl, ti).to_string(), (l, d, hi));
        }
    }
    // stop times: one pass, a trip's rows come together
    fortschritt("Fahrzeiten");
    let e = z.by_name("stop_times.txt").map_err(|_| "stop_times.txt fehlt")?;
    let mut t = Tabelle::neu(BufReader::with_capacity(1 << 18, e)).ok_or("stop_times.txt leer")?;
    let (ti, ar, dp, si, sq) = (t.spalte("trip_id"), t.spalte("arrival_time"), t.spalte("departure_time"), t.spalte("stop_id"), t.spalte("stop_sequence"));
    let mut aktuell = String::new();
    let mut zeilen: Vec<(u32, u32, i32, i32)> = Vec::new(); // seq, stop, an, ab
    let mut gelesen = 0u64;
    // the same trip on other days (another service id) becomes one
    let mut gleiche: HashMap<u64, Vec<u32>> = HashMap::new();
    let mut fertig = |trip: &str, zeilen: &mut Vec<(u32, u32, i32, i32)>, f: &mut Fahrplan| {
        if let Some(&(l, d, h)) = fahrt_info.get(trip) {
            zeilen.sort_by_key(|z| z.0);
            let ok = zeilen.len() >= 2 && zeilen.iter().all(|z| z.1 < 65_536 && z.2 >= 0 && z.3 >= 0 && z.2 < 655_000 && z.3 < 655_000);
            if ok {
                let kompakt: Vec<(u16, u16, u16)> = zeilen.iter().map(|z| (z.1 as u16, (z.2 / 10) as u16, (z.3 / 10) as u16)).collect();
                let mut hs = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&(l, h, &kompakt), &mut hs);
                let key = std::hash::Hasher::finish(&hs);
                let tage = f.dienste[d as usize];
                let schon = gleiche.get(&key).and_then(|l2| l2.iter().copied().find(|&fi| {
                    let fa = &f.fahrten[fi as usize];
                    fa.0 == l && fa.2 == h && f.zeiten[fa.3 as usize..(fa.3 + fa.4) as usize] == kompakt[..]
                }));
                match schon {
                    Some(fi) => f.fahrten[fi as usize].1 |= tage,
                    None => {
                        let erste = f.zeiten.len() as u32;
                        f.zeiten.extend(kompakt);
                        gleiche.entry(key).or_default().push(f.fahrten.len() as u32);
                        f.fahrten.push((l, tage, h, erste, zeilen.len() as u32));
                    }
                }
            }
        }
        zeilen.clear();
    };
    while let Some(zl) = t.naechste() {
        gelesen += 1;
        if gelesen % 500_000 == 0 {
            if stop(abbrechen) {
                return Err("Abgebrochen".into());
            }
            fortschritt(&format!("Fahrzeiten: {} Mio. Zeilen", gelesen / 1_000_000));
        }
        let trip = feld(&zl, ti);
        if trip != aktuell {
            fertig(&aktuell, &mut zeilen, f);
            aktuell = trip.to_string();
        }
        let h = match halt_idx.get(feld(&zl, si)) { Some(&h) => h, None => continue };
        let an = uhr(feld(&zl, ar));
        let ab = uhr(feld(&zl, dp));
        let (an, ab) = match (an, ab) {
            (Some(a), Some(b)) => (a, b),
            (Some(a), None) => (a, a),
            (None, Some(b)) => (b, b),
            _ => continue, // untimed stop: skipped (its neighbours are timed)
        };
        zeilen.push((feld(&zl, sq).parse().unwrap_or(zeilen.len() as u32), h, an, ab));
    }
    fertig(&aktuell, &mut zeilen, f);
    f.quellen.push(name.to_string());
    Ok(())
}

/// After all feeds: the sorted connections and the walks between stops.
pub fn abschliessen(f: &mut Fahrplan) {
    f.verb.clear();
    for (fi, fa) in f.fahrten.iter().enumerate() {
        let _ = fi;
        for k in 0..fa.4.saturating_sub(1) {
            f.verb.push(fa.3 + k);
        }
    }
    let zeiten = &f.zeiten;
    f.verb.sort_by_key(|&v| zeiten[v as usize].2);
    // walks: a grid of ~UMSTIEG_WEG cells
    let zelle = UMSTIEG_WEG / 111_000.0;
    let mut raster: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (i, h) in f.halte.iter().enumerate() {
        raster.entry(((h.1 as f64 / zelle) as i32, (h.2 as f64 / zelle * 0.6) as i32)).or_default().push(i as u32);
    }
    f.wege = vec![Vec::new(); f.halte.len()];
    for (i, h) in f.halte.iter().enumerate() {
        let (cx, cy) = ((h.1 as f64 / zelle) as i32, (h.2 as f64 / zelle * 0.6) as i32);
        for dx in -1..=1 {
            for dy in -2..=2 {
                for &j in raster.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    if j as usize == i {
                        continue;
                    }
                    let d = abstand((h.1, h.2), (f.halte[j as usize].1, f.halte[j as usize].2));
                    if d <= UMSTIEG_WEG {
                        f.wege[i].push((j, (d * UMWEG / GEHEN) as u16 + UMSTIEG as u16));
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------ the search

#[derive(Clone, Copy)]
enum Ueber {
    Nichts,
    Start(i32),           // walked from the origin, seconds
    Fahrt(u32, u32, i64), // entered at connection, left at connection, service day
    Fuss(u32, i32),       // walked from stop, seconds
}

struct Treffer {
    beine: Vec<Bein>,
}

/// unix seconds of local time `abs` (seconds after midnight of day index 0)
fn unix(f: &Fahrplan, abs: i64) -> i64 {
    let lokal = (f.basis_tag * 86400) + abs;
    lokal - f.versatz(lokal)
}

fn halt(f: &Fahrplan, h: u32) -> Halt {
    let x = &f.halte[h as usize];
    Halt { name: x.0.clone(), lat: x.1 as f64, lon: x.2 as f64, gleis: x.3.clone() }
}

/// One earliest-arrival search from `ab` (local seconds after day 0).
fn csa(f: &Fahrplan, von: (f64, f64), nach: (f64, f64), ab: i64) -> Option<(i64, Vec<(Ueber, u32)>, i32)> {
    let n = f.halte.len();
    let mut ank = vec![i64::MAX; n];
    let mut bereit = vec![i64::MAX; n];
    let mut ueber = vec![Ueber::Nichts; n];
    let mut ziel_weg: HashMap<u32, i32> = HashMap::new();
    for (i, h) in f.halte.iter().enumerate() {
        let d = abstand((von.0 as f32, von.1 as f32), (h.1, h.2));
        if d <= ZUGANG {
            let s = (d * UMWEG / GEHEN) as i32;
            ank[i] = ab + s as i64;
            bereit[i] = ank[i];
            ueber[i] = Ueber::Start(s);
        }
        let d2 = abstand((nach.0 as f32, nach.1 as f32), (h.1, h.2));
        if d2 <= ZUGANG {
            ziel_weg.insert(i as u32, (d2 * UMWEG / GEHEN) as i32);
        }
    }
    if ziel_weg.is_empty() {
        return None;
    }
    let mut best = i64::MAX;
    let mut best_halt = u32::MAX;
    // three service days: yesterday's trips after midnight, today's, tomorrow's
    let tag0 = ab.div_euclid(86400);
    let mut zeiger: Vec<(i64, usize)> = Vec::new();
    for dd in [tag0 - 1, tag0, tag0 + 1] {
        if dd < 0 || dd >= TAGE {
            continue;
        }
        let ab_tag = ab - dd * 86400;
        let start = f.verb.partition_point(|&v| (f.ab(v) as i64) < ab_tag);
        zeiger.push((dd, start));
    }
    let mut eingestiegen: HashMap<(u32, i64), u32> = HashMap::new();
    let ende = ab + 6 * 3600;
    loop {
        // the earliest next connection of the three days
        let mut wahl: Option<(usize, i64)> = None;
        for (k, &(dd, p)) in zeiger.iter().enumerate() {
            if p < f.verb.len() {
                let t = dd * 86400 + f.ab(f.verb[p]) as i64;
                if wahl.map(|w| t < w.1).unwrap_or(true) {
                    wahl = Some((k, t));
                }
            }
        }
        let (k, t) = match wahl { Some(w) => w, None => break };
        if t > best || t > ende {
            break;
        }
        let (dd, p) = zeiger[k];
        zeiger[k].1 += 1;
        let zi = f.verb[p];
        let fi = f.fahrt_von(zi);
        let fa = &f.fahrten[fi as usize];
        if fa.1 & (1u64 << dd) == 0 {
            continue;
        }
        let h1 = f.z_halt(zi);
        let (h2, an2) = (f.z_halt(zi + 1), f.z_an(zi + 1));
        let an_abs = dd * 86400 + an2 as i64;
        let schon = eingestiegen.get(&(fi, dd)).copied();
        let einstieg = match schon {
            Some(e) => e,
            None => {
                if bereit[h1 as usize] > t {
                    continue;
                }
                eingestiegen.insert((fi, dd), p as u32);
                p as u32
            }
        };
        if an_abs < ank[h2 as usize] {
            ank[h2 as usize] = an_abs;
            bereit[h2 as usize] = an_abs + UMSTIEG as i64;
            ueber[h2 as usize] = Ueber::Fahrt(einstieg, p as u32, dd);
            if let Some(&w) = ziel_weg.get(&h2) {
                if an_abs + (w as i64) < best {
                    best = an_abs + w as i64;
                    best_halt = h2;
                }
            }
            for &(j, s) in &f.wege[h2 as usize] {
                let tj = an_abs + s as i64;
                if tj < ank[j as usize] {
                    ank[j as usize] = tj;
                    bereit[j as usize] = tj;
                    ueber[j as usize] = Ueber::Fuss(h2, s as i32);
                    if let Some(&w) = ziel_weg.get(&j) {
                        if tj + (w as i64) < best {
                            best = tj + w as i64;
                            best_halt = j;
                        }
                    }
                }
            }
        }
    }
    if best_halt == u32::MAX {
        return None;
    }
    // back from the last stop
    let mut kette = Vec::new();
    let mut h = best_halt;
    for _ in 0..64 {
        let u = ueber[h as usize];
        kette.push((u, h));
        match u {
            Ueber::Fahrt(e, _, _) => h = f.z_halt(f.verb[e as usize]),
            Ueber::Fuss(von, _) => h = von,
            _ => break,
        }
    }
    kette.reverse();
    Some((best, kette, *ziel_weg.get(&best_halt).unwrap_or(&0)))
}

fn verbindung_bauen(f: &Fahrplan, von: (f64, f64), nach: (f64, f64), von_name: &str, nach_name: &str,
                    ab: i64, kette: &[(Ueber, u32)], ziel_s: i32) -> Option<Treffer> {
    let mut beine: Vec<Bein> = Vec::new();
    let start = Halt { name: von_name.to_string(), lat: von.0, lon: von.1, gleis: String::new() };
    let mut t_lokal: i64 = ab;
    let mut erster = true;
    for &(u, h) in kette {
        match u {
            Ueber::Start(s) => {
                // leave as late as needed for the first ride (filled below)
                beine.push(Bein::fuss(start.clone(), halt(f, h), 0, s as i64, Vec::new()));
            }
            Ueber::Fuss(von_h, s) => {
                let a = beine.last().map(|b| b.ankunft).unwrap_or(t_lokal);
                beine.push(Bein::fuss(halt(f, von_h), halt(f, h), a, a + s as i64, Vec::new()));
            }
            Ueber::Fahrt(e, x, dd) => {
                let z1 = f.verb[e as usize];
                let fi = f.fahrt_von(z1);
                let z2 = f.verb[x as usize];
                let fa = &f.fahrten[fi as usize];
                let linie = &f.linien[fa.0 as usize];
                let (h1, ab1) = (f.z_halt(z1), f.z_ab(z1));
                let (h2, an2) = (f.z_halt(z2 + 1), f.z_an(z2 + 1));
                let abfahrt = dd * 86400 + ab1 as i64;
                let ankunft = dd * 86400 + an2 as i64;
                let mut b = Bein::fuss(halt(f, h1), halt(f, h2), abfahrt, ankunft,
                    (z1..=z2 + 1).map(|z| { let x = &f.halte[f.z_halt(z) as usize]; (x.1 as f64, x.2 as f64) }).collect());
                b.art = oev::art_aus_gtfs(linie.1 as i64);
                b.linie = linie.0.clone();
                b.farbe = linie.2.clone();
                b.textfarbe = linie.3.clone();
                b.betreiber = linie.4.clone();
                let r = &f.texte[fa.2 as usize];
                let ende = f.z_halt(fa.3 + fa.4 - 1);
                b.richtung = if r.is_empty() { f.halte[ende as usize].0.clone() } else { r.clone() };
                b.halte = (z1 + 1..=z2).map(|z| f.halte[f.z_halt(z) as usize].0.clone()).collect();
                if erster {
                    // the walk to the first stop ends at the departure
                    if let Some(w) = beine.last_mut() {
                        let dauer = w.ankunft - w.abfahrt;
                        w.ankunft = abfahrt;
                        w.abfahrt = abfahrt - dauer;
                    }
                    erster = false;
                }
                beine.push(b);
            }
            Ueber::Nichts => return None,
        }
        t_lokal = beine.last().map(|b| b.ankunft).unwrap_or(t_lokal);
    }
    if erster {
        return None; // walking only
    }
    let letzter = beine.last()?.nach.clone();
    let a = beine.last()?.ankunft;
    beine.push(Bein::fuss(letzter, Halt { name: nach_name.to_string(), lat: nach.0, lon: nach.1, gleis: String::new() },
                          a, a + ziel_s as i64, Vec::new()));
    // a walk between two stops of zero length (same stop) is noise
    beine.retain(|b| !(b.art == "fuss" && b.laenge < 5.0 && b.ankunft - b.abfahrt <= UMSTIEG as i64));
    // local -> unix
    for b in beine.iter_mut() {
        b.abfahrt = unix(f, b.abfahrt);
        b.ankunft = unix(f, b.ankunft);
        b.abfahrt_plan = b.abfahrt;
        b.ankunft_plan = b.ankunft;
    }
    Some(Treffer { beine })
}

fn lokal(f: &Fahrplan, utc: i64) -> i64 {
    utc + f.versatz(utc) - f.basis_tag * 86400
}

/// Connections offline, in the answer form of oev.rs.
pub fn suchen(pfad: &Path, wege: &Path, w: &Value) -> Result<Value, String> {
    let f = Fahrplan::geladen(pfad)?;
    let zahl = |k: &str, i: usize| w.get(k).and_then(|x| x.get(i)).and_then(|x| x.as_f64());
    let von = (zahl("von", 0).ok_or("Start fehlt")?, zahl("von", 1).ok_or("Start fehlt")?);
    let nach = (zahl("nach", 0).ok_or("Ziel fehlt")?, zahl("nach", 1).ok_or("Ziel fehlt")?);
    let von_name = w.get("von_name").and_then(|x| x.as_str()).unwrap_or("Start");
    let nach_name = w.get("nach_name").and_then(|x| x.as_str()).unwrap_or("Ziel");
    let cursor = w.get("cursor").and_then(|x| x.as_str()).and_then(|c| c.strip_prefix("o:")).and_then(|c| c.parse::<i64>().ok());
    let jetzt = zeit::jetzt_utc();
    let mut zeit_utc = cursor.or_else(|| w.get("zeit").and_then(|x| x.as_i64()).filter(|t| *t > 0)).unwrap_or(jetzt);
    let ankunft = cursor.is_none() && w.get("ankunft").and_then(|x| x.as_bool()).unwrap_or(false);
    if ankunft {
        zeit_utc -= 3 * 3600;
    }
    let ziel_utc = w.get("zeit").and_then(|x| x.as_i64()).unwrap_or(jetzt);
    let mut ab = lokal(&f, zeit_utc);
    if ab < 0 || ab >= TAGE * 86400 {
        return Err("Für diesen Tag ist kein Fahrplan gespeichert – Fahrplan neu laden".into());
    }
    let mut treffer: Vec<Treffer> = Vec::new();
    for _ in 0..(if ankunft { 30 } else { 5 }) {
        let (_, kette, ziel_s) = match csa(&f, von, nach, ab) { Some(x) => x, None => break };
        let t = match verbindung_bauen(&f, von, nach, von_name, nach_name, ab, &kette, ziel_s) { Some(t) => t, None => break };
        let erste_fahrt = t.beine.iter().find(|b| b.art != "fuss").map(|b| b.abfahrt).unwrap_or(0);
        let an = t.beine.last().map(|b| b.ankunft).unwrap_or(0);
        if ankunft && an > ziel_utc {
            break;
        }
        let gleich = treffer.iter().any(|x| x.beine.first().map(|b| b.abfahrt) == t.beine.first().map(|b| b.abfahrt)
                                         && x.beine.last().map(|b| b.ankunft) == Some(an));
        if !gleich {
            treffer.push(t);
        }
        // the next one leaves after this one's first ride
        ab = lokal(&f, erste_fahrt) + 60;
    }
    // leaving earlier to arrive at the same time is no choice
    let zeiten: Vec<(i64, i64)> = treffer.iter().map(|t| (t.beine.first().map(|b| b.abfahrt).unwrap_or(0), t.beine.last().map(|b| b.ankunft).unwrap_or(0))).collect();
    let mut k = 0;
    treffer.retain(|_| {
        let (a, z) = zeiten[k];
        k += 1;
        !zeiten.iter().enumerate().any(|(j, &(a2, z2))| j != k - 1 && a2 >= a && z2 <= z && (a2, z2) != (a, z))
    });
    if ankunft {
        let n = treffer.len();
        treffer.drain(..n.saturating_sub(5));
    }
    if treffer.is_empty() {
        return Err("Keine Verbindung im gespeicherten Fahrplan gefunden".into());
    }
    // walks along the streets where street data is stored (one router for
    // all, so the cells are read once)
    let mut verb: Vec<Verbindung> = treffer.into_iter().map(|t| Verbindung { beine: t.beine }).collect();
    let mut router = if crate::brouter::abdeckt(wege, von.0, von.1) { crate::brouter::router(wege, "fuss").ok() } else { None };
    if let Some(r) = router.as_mut() {
        // the same walk comes in several connections: searched once
        let mut schon: HashMap<(i64, i64, i64, i64), Option<(Vec<(f64, f64)>, f64)>> = HashMap::new();
        for v in verb.iter_mut() {
            for b in v.beine.iter_mut().filter(|b| b.art == "fuss" && b.laenge > 60.0) {
                let (a, z) = ((b.von.lat, b.von.lon), (b.nach.lat, b.nach.lon));
                let key = ((a.0 * 1e5) as i64, (a.1 * 1e5) as i64, (z.0 * 1e5) as i64, (z.1 * 1e5) as i64);
                let e = schon.entry(key).or_insert_with(|| r.suchen(a, z, 200_000).ok().map(|e| (e.punkte, e.laenge)));
                if let Some((p, l)) = e {
                    b.punkte = p.clone();
                    b.laenge = *l;
                }
            }
        }
    }
    let erste = verb.first().and_then(|v| v.beine.first()).map(|b| b.abfahrt).unwrap_or(zeit_utc);
    let letzte = verb.last().and_then(|v| v.beine.iter().find(|b| b.art != "fuss")).map(|b| b.abfahrt).unwrap_or(zeit_utc);
    let hinweis = format!("gespeichert, gültig bis {}", {
        let (_, m, d) = zeit::datum_aus_tagen(f.bis_tag());
        format!("{}.{}.", d, m)
    });
    Ok(oev::ausgeben(&verb, "offline", Some(format!("o:{}", erste - 3600)), Some(format!("o:{}", letzte + 60)), &hinweis))
}

/// Departures at the stop nearest to (lat, lon), offline.
pub fn abfahrten(pfad: &Path, w: &Value) -> Result<Value, String> {
    let f = Fahrplan::geladen(pfad)?;
    let lat = w.get("lat").and_then(|x| x.as_f64()).ok_or("Ort fehlt")?;
    let lon = w.get("lon").and_then(|x| x.as_f64()).ok_or("Ort fehlt")?;
    let (bi, bd) = f.halte.iter().enumerate()
        .map(|(i, h)| (i, abstand((lat as f32, lon as f32), (h.1, h.2))))
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).ok_or("Keine Haltestelle")?;
    if bd > 400.0 {
        return Err("Keine Haltestelle in der Nähe".into());
    }
    let name = f.halte[bi].0.clone();
    // the stop and its neighbours with the same name (platforms)
    let gruppe: Vec<u32> = f.halte.iter().enumerate()
        .filter(|(_, h)| h.0 == name && abstand((h.1, h.2), (f.halte[bi].1, f.halte[bi].2)) < 400.0)
        .map(|(i, _)| i as u32).collect();
    let ab = lokal(&f, w.get("zeit").and_then(|x| x.as_i64()).filter(|t| *t > 0).unwrap_or_else(zeit::jetzt_utc));
    let mut liste: Vec<(i64, Value)> = Vec::new();
    let tag0 = ab.div_euclid(86400);
    for dd in [tag0 - 1, tag0, tag0 + 1] {
        if dd < 0 || dd >= TAGE {
            continue;
        }
        let start = f.verb.partition_point(|&v| (f.ab(v) as i64) < ab - dd * 86400);
        let mut n = 0;
        for &zi in &f.verb[start..] {
            let (h, abz) = (f.z_halt(zi), f.z_ab(zi));
            if !gruppe.contains(&h) {
                continue;
            }
            // the last stop of a trip: nothing departs there
            let fi = f.fahrt_von(zi);
            let fa = &f.fahrten[fi as usize];
            if zi + 1 >= fa.3 + fa.4 {
                continue;
            }
            if fa.1 & (1u64 << dd) == 0 {
                continue;
            }
            let t = unix(&f, dd * 86400 + abz as i64);
            let l = &f.linien[fa.0 as usize];
            let mut b = Bein::fuss(Halt::default(), Halt::default(), 0, 0, Vec::new());
            b.art = oev::art_aus_gtfs(l.1 as i64);
            b.linie = l.0.clone();
            let ende = f.z_halt(fa.3 + fa.4 - 1);
            let r = &f.texte[fa.2 as usize];
            liste.push((t, json!({
                "zeit": t, "plan": t, "echtzeit": false, "ausfall": false, "art": b.art, "linie": l.0,
                "name": oev::linien_text(&b), "farbe": l.2, "textfarbe": l.3,
                "richtung": if r.is_empty() { f.halte[ende as usize].0.clone() } else { r.clone() },
                "gleis": f.halte[h as usize].3,
            })));
            n += 1;
            if n >= 25 {
                break;
            }
        }
    }
    liste.sort_by_key(|x| x.0);
    liste.truncate(25);
    Ok(json!({"halt": name, "lat": f.halte[bi].1, "lon": f.halte[bi].2, "quelle": "offline",
              "abfahrten": liste.into_iter().map(|x| x.1).collect::<Vec<_>>()}))
}

pub fn abdeckt(pfad: &Path) -> bool {
    pfad.exists()
}

// --------------------------------------------------------------- sources

/// Feeds serving an area: [{tag, name, url, bytes, halte, schluessel}]
pub fn quellen(netz: &Netz, r: &Rahmen) -> Result<Value, String> {
    let url = format!("https://api.transitous.org/api/v1/map/stops?min={:.5},{:.5}&max={:.5},{:.5}", r.s, r.w, r.n, r.o);
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    if a.status != 200 {
        return Err(format!("Transitous antwortet mit {}", a.status));
    }
    let d = a.json()?;
    let mut zahl: HashMap<String, u64> = HashMap::new();
    for s in d.as_array().cloned().unwrap_or_default() {
        let id = s.get("stopId").and_then(|x| x.as_str()).unwrap_or("");
        if let Some(tag) = id.split('_').next() {
            *zahl.entry(tag.to_string()).or_default() += 1;
        }
    }
    // the copies Transitous offers, with their sizes
    let (status, liste) = netz.holen_roh(&format!("{}/", MIRROR))?;
    let liste = if status == 200 { String::from_utf8_lossy(&liste).into_owned() } else { String::new() };
    let mut groessen: HashMap<String, u64> = HashMap::new();
    for z in liste.lines() {
        if let Some(i) = z.find("href=\"") {
            let rest = &z[i + 6..];
            if let Some(j) = rest.find('"') {
                let datei = &rest[..j];
                let groesse = z.split_whitespace().last().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
                groessen.insert(datei.to_string(), groesse);
            }
        }
    }
    let mut aus: Vec<Value> = Vec::new();
    // "…-2026" and "…-2027": two timetable years of one feed, the newer one
    // is suggested
    let jahr_weg = |t: &str| -> (String, u32) {
        let teile: Vec<&str> = t.rsplitn(2, '-').collect();
        match (teile.first().and_then(|j| j.parse::<u32>().ok()), teile.get(1)) {
            (Some(j), Some(b)) if (2000..2100).contains(&j) => (b.to_string(), j),
            _ => (t.to_string(), 0),
        }
    };
    let mut neuestes: HashMap<String, u32> = HashMap::new();
    for t in zahl.keys() {
        let (b, j) = jahr_weg(t);
        let e = neuestes.entry(b).or_insert(j);
        *e = (*e).max(j);
    }
    let mut tags: Vec<(String, u64)> = zahl.into_iter().collect();
    tags.sort_by(|a, b| b.1.cmp(&a.1));
    let gesamt: u64 = tags.iter().map(|t| t.1).sum::<u64>().max(1);
    for (tag, n) in tags {
        let datei = format!("{}.gtfs.zip", tag.replacen('-', "_", 1));
        let enc: String = datei.chars().map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '-' => c.to_string(),
            _ => url::form_urlencoded::byte_serialize(c.to_string().as_bytes()).collect(),
        }).collect();
        let (url, bytes, schluessel) = if let Some(&b) = groessen.get(&enc).or_else(|| groessen.get(&datei)) {
            (format!("{}/{}", MIRROR, enc), b, false)
        } else if tag == "se-Trafiklab" {
            ("https://opendata.samtrafiken.se/gtfs-sweden/sweden.zip?key=".to_string(), 0, true)
        } else {
            continue;
        };
        aus.push(json!({
            "tag": tag, "name": tag.replacen('-', " ", 1), "url": url, "bytes": bytes,
            "halte": n, "anteil": (n * 100 / gesamt), "schluessel": schluessel,
            // suggested: carries a real share of the area's stops
            // (small feeds with a few stops: often the trains)
            "vorschlag": (n * 100 / gesamt >= 10 || (n * 100 / gesamt >= 1 && bytes > 0 && bytes < 20 << 20))
                         && { let (b, j) = jahr_weg(&tag); neuestes.get(&b) == Some(&j) },
        }));
    }
    Ok(Value::Array(aus))
}

/// Downloads and imports the chosen feeds into one timetable for the area.
pub fn laden(netz: &Netz, cache: &Path, ziel: &Path, r: &Rahmen, quellen: &[Value], schluessel: &str,
             abbrechen: &AtomicBool, mut stand: impl FnMut(String, u64, u64)) -> Result<Value, String> {
    let heute = (zeit::jetzt_utc() + zeit::ort_versatz(zeit::jetzt_utc())).div_euclid(86400);
    let mut f = Fahrplan { basis_tag: heute - 1, ..Default::default() };
    let _ = std::fs::create_dir_all(cache);
    let mut fehler = Vec::new();
    for q in quellen {
        let name = q.get("name").and_then(|x| x.as_str()).unwrap_or("Fahrplan").to_string();
        let mut url = q.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if q.get("schluessel").and_then(|x| x.as_bool()).unwrap_or(false) {
            if schluessel.trim().is_empty() {
                fehler.push(format!("{}: Schlüssel fehlt", name));
                continue;
            }
            url.push_str(&url::form_urlencoded::byte_serialize(schluessel.trim().as_bytes()).collect::<String>());
        }
        let zip_pfad: PathBuf = cache.join("fahrplan.zip");
        let n = name.clone();
        let geladen = netz.datei_holen(&url, &zip_pfad, abbrechen, |b, g| stand(format!("{}: {} MB", n, b >> 20), b >> 20, g >> 20));
        if let Err(e) = geladen {
            if e == "Abgebrochen" {
                return Err(e);
            }
            fehler.push(format!("{}: {}", name, e));
            continue;
        }
        let n = name.clone();
        let ergebnis = einlesen(&zip_pfad, &name, r, &mut f, abbrechen, |s| stand(format!("{}: {}", n, s), 0, 0));
        let _ = std::fs::remove_file(&zip_pfad);
        if let Err(e) = ergebnis {
            if e == "Abgebrochen" {
                return Err(e);
            }
            fehler.push(e);
        }
    }
    if f.fahrten.is_empty() {
        return Err(if fehler.is_empty() { "Keine Fahrten im Gebiet".into() } else { fehler.join("; ") });
    }
    stand("Umstiege".into(), 0, 0);
    abschliessen(&mut f);
    f.speichern(ziel)?;
    let bytes = std::fs::metadata(ziel).map(|m| m.len()).unwrap_or(0);
    Ok(json!({
        "quellen": f.quellen, "halte": f.halte.len(), "fahrten": f.fahrten.len(), "verbindungen": f.verb.len(),
        "bis": f.bis_tag() * 86400, "bytes": bytes, "fehler": fehler.join("; "),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv() {
        assert_eq!(felder("a,\"b,c\",\"d\"\"e\",\r\n"), vec!["a", "b,c", "d\"e", ""]);
        assert_eq!(uhr("25:10:00"), Some(25 * 3600 + 600));
    }

    /// a tiny feed: two lines, a change at B
    #[test]
    fn kleine_suche() {
        let dir = std::env::temp_dir().join(format!("okfp-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let zp = dir.join("t.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
            let o: zip::write::SimpleFileOptions = Default::default();
            let heute = (zeit::jetzt_utc() + zeit::ort_versatz(zeit::jetzt_utc())).div_euclid(86400);
            let (j, m, d) = zeit::datum_aus_tagen(heute - 2);
            let (j2, m2, d2) = zeit::datum_aus_tagen(heute + 30);
            for (n, t) in [
                ("agency.txt", "agency_id,agency_name,agency_timezone\nA,Test,Europe/Vienna\n".to_string()),
                ("stops.txt", "stop_id,stop_name,stop_lat,stop_lon\nA,Alpha,48.200,16.370\nB,Beta,48.210,16.370\nB2,Beta,48.2101,16.3702\nC,Gamma,48.220,16.380\n".into()),
                ("routes.txt", "route_id,route_short_name,route_type,route_color\nR1,1,0,ff0000\nR2,2,3,\n".into()),
                ("calendar.txt", format!("service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nS,1,1,1,1,1,1,1,{:04}{:02}{:02},{:04}{:02}{:02}\n", j, m, d, j2, m2, d2)),
                ("trips.txt", "route_id,service_id,trip_id,trip_headsign\nR1,S,T1,Nord\nR2,S,T2,Ost\n".into()),
                ("stop_times.txt", "trip_id,arrival_time,departure_time,stop_id,stop_sequence\nT1,10:00:00,10:00:00,A,1\nT1,10:05:00,10:05:00,B,2\nT2,10:08:00,10:08:00,B2,1\nT2,10:15:00,10:15:00,C,2\n".into()),
            ] {
                z.start_file(n, o).unwrap();
                z.write_all(t.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        let heute = (zeit::jetzt_utc() + zeit::ort_versatz(zeit::jetzt_utc())).div_euclid(86400);
        let mut f = Fahrplan { basis_tag: heute - 1, ..Default::default() };
        let r = Rahmen { s: 48.19, w: 16.36, n: 48.23, o: 16.39 };
        einlesen(&zp, "Test", &r, &mut f, &AtomicBool::new(false), |_| {}).unwrap();
        abschliessen(&mut f);
        assert_eq!(f.fahrten.len(), 2);
        let fp = dir.join("t.bin");
        f.speichern(&fp).unwrap();
        let f = Fahrplan::lesen(&fp).unwrap();
        // tomorrow 9:50 local, so the test does not depend on the hour
        let ab = 2 * 86400 + 9 * 3600 + 50 * 60;
        let (an, kette, _) = csa(&f, (48.1995, 16.370), (48.2205, 16.3805), ab).unwrap();
        assert_eq!(an.rem_euclid(86400) / 60, 10 * 60 + 15 + 1); // 10:15 + ~70 m walk
        let t = verbindung_bauen(&f, (48.1995, 16.370), (48.2205, 16.3805), "S", "Z", ab, &kette, 50).unwrap();
        let fahrten: Vec<&str> = t.beine.iter().filter(|b| b.art != "fuss").map(|b| b.linie.as_str()).collect();
        assert_eq!(fahrten, vec!["1", "2"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
