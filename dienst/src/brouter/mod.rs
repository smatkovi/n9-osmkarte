//! Routes without network, on the phone: BRouter's segment data (rd5) for
//! the offline areas and BRouter's own profiles, searched in Rust.
//!
//! * daten.rs   the street graph: cells of 1/32°, cut out of the rd5 files
//!              on brouter.de by HTTP range requests, decoded on demand
//! * profil.rs  the profile language (.brf) and the tag table
//! * suche.rs   costing (BRouter's StdPath) and the A* search
//!
//! Only on foot (hiking-mountain) and by bike (trekking): BRouter's car
//! profile needs its kinematic model, which is not ported.
//!
//! Ported from BRouter (https://github.com/abrensch/brouter), MIT licence,
//! Copyright (c) 2019 BRouter contributors.

pub mod bits;
pub mod daten;
pub mod profil;
pub mod suche;

use crate::netz::Netz;
use daten::{Graph, Rd5Kopf};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

const LOOKUPS: &str = include_str!("../../brouter-profile/lookups.dat");
const TREKKING: &str = include_str!("../../brouter-profile/trekking.brf");
const WANDERN: &str = include_str!("../../brouter-profile/hiking-mountain.brf");
const PROFILE_URL: &str = "https://brouter.de/brouter/profiles2";
const FRISCH: Duration = Duration::from_secs(30 * 86400);

fn profil_datei(art: &str) -> Option<(&'static str, &'static str)> {
    match art {
        "fuss" => Some(("hiking-mountain.brf", WANDERN)),
        "rad" => Some(("trekking.brf", TREKKING)),
        _ => None,
    }
}

fn lesen_oder(ordner: &Path, name: &str, vorgabe: &str) -> String {
    std::fs::read_to_string(ordner.join(name)).ok().filter(|t| t.len() > 100).unwrap_or_else(|| vorgabe.to_string())
}

/// The cells covering s/w/n/o plus a margin in metres.
pub fn zellen_fuer(s: f64, w: f64, n: f64, o: f64, rand: f64) -> Vec<(i32, i32)> {
    let dlat = rand / 111_000.0;
    let dlon = rand / (111_000.0 * ((s + n) / 2.0).to_radians().cos().max(0.2));
    let (x0, y0) = daten::zelle_von(daten::ilon(w - dlon), daten::ilat(s - dlat));
    let (x1, y1) = daten::zelle_von(daten::ilon(o + dlon), daten::ilat(n + dlat));
    let mut aus = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            aus.push((x, y));
        }
    }
    aus
}

fn juenger_als(p: &Path, d: Duration) -> bool {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|a| a < d).unwrap_or(false)
}

/// Fetches the cells into `ordner` (fresh ones are kept). Ok((bytes, missing)).
pub fn laden(netz: &Netz, ordner: &Path, zellen: &[(i32, i32)], abbrechen: &AtomicBool,
             mut fortschritt: impl FnMut(u64, u64)) -> Result<(u64, u64), String> {
    std::fs::create_dir_all(ordner).map_err(|e| e.to_string())?;
    // the tag table and profiles the server's data is built with
    for name in ["lookups.dat", "trekking.brf", "hiking-mountain.brf"] {
        let p = ordner.join(name);
        if juenger_als(&p, Duration::from_secs(7 * 86400)) {
            continue;
        }
        if let Ok((200, d)) = netz.holen_roh(&format!("{}/{}", PROFILE_URL, name)) {
            if d.len() > 1000 {
                crate::poi::speichern(&p, &String::from_utf8_lossy(&d));
            }
        }
    }
    let version = profil::lookups_lesen(&lesen_oder(ordner, "lookups.dat", LOOKUPS))?.version;
    // by rd5 file and row: cells in a row lie one after the other in the file
    let mut gruppen: BTreeMap<(String, i32), Vec<i32>> = BTreeMap::new();
    let mut gesamt = 0u64;
    for &(x, y) in zellen {
        if juenger_als(&Graph::datei(ordner, (x, y)), FRISCH) {
            continue;
        }
        gesamt += 1;
        let name = daten::rd5_name(x / 32 - 180, y / 32 - 90);
        gruppen.entry((name, y)).or_default().push(x);
    }
    let (mut fertig, mut bytes, mut fehlend) = (0u64, 0u64, 0u64);
    fortschritt(0, gesamt);
    let mut koepfe: BTreeMap<String, Result<Rd5Kopf, String>> = BTreeMap::new();
    for ((name, y), mut xs) in gruppen {
        if abbrechen.load(Ordering::SeqCst) {
            return Err("Abgebrochen".into());
        }
        xs.sort();
        let kopf = koepfe.entry(name.clone()).or_insert_with(|| Rd5Kopf::lesen(netz, &name));
        let kopf = match kopf {
            Ok(k) => k,
            Err(e) => {
                crate::protokoll(&format!("brouter: {}: {}", name, e));
                fehlend += xs.len() as u64;
                fertig += xs.len() as u64;
                fortschritt(fertig, gesamt);
                continue;
            }
        };
        if kopf.version != version {
            return Err(format!("Wegedaten (Version {}) passen nicht zur Tabelle (Version {})", kopf.version, version));
        }
        // ranges of the cells, joined where they touch, at most 2 MB a request
        let mut stuecke: Vec<(u64, u64, Vec<(i32, u64, u64)>)> = Vec::new();
        for &x in &xs {
            match kopf.bereich(netz, x, y) {
                Ok(Some((von, laenge))) => {
                    match stuecke.last_mut() {
                        Some(s) if s.0 + s.1 == von && s.1 + laenge <= 2 << 20 => {
                            s.2.push((x, von, laenge));
                            s.1 += laenge;
                        }
                        _ => stuecke.push((von, laenge, vec![(x, von, laenge)])),
                    }
                }
                Ok(None) => {
                    // no streets there (lake, forest): stored as empty
                    crate::poi::speichern(&Graph::datei(ordner, (x, y)), "");
                    fertig += 1;
                }
                Err(e) => {
                    crate::protokoll(&format!("brouter: Zelle {}_{}: {}", x, y, e));
                    fehlend += 1;
                    fertig += 1;
                }
            }
        }
        for (von, laenge, teile) in stuecke {
            if abbrechen.load(Ordering::SeqCst) {
                return Err("Abgebrochen".into());
            }
            let mut d = None;
            for warten in [0u64, 5, 20] {
                std::thread::sleep(Duration::from_secs(warten));
                match daten::holen_bereich(netz, &format!("{}/{}.rd5", daten::SERVER, name), von, laenge) {
                    Ok(x) if x.len() as u64 == laenge => { d = Some(x); break; }
                    Ok(x) => crate::protokoll(&format!("brouter: {} statt {} Bytes", x.len(), laenge)),
                    Err(e) => crate::protokoll(&format!("brouter: {}", e)),
                }
            }
            match d {
                Some(d) => {
                    for (x, ab, l) in teile {
                        let s = (ab - von) as usize;
                        let blob = &d[s..s + l as usize];
                        let p = Graph::datei(ordner, (x, y));
                        let tmp = p.with_extension("tmp");
                        if std::fs::write(&tmp, blob).and_then(|_| std::fs::rename(&tmp, &p)).is_ok() {
                            bytes += l;
                        }
                        fertig += 1;
                    }
                }
                None => {
                    fehlend += teile.len() as u64;
                    fertig += teile.len() as u64;
                }
            }
            fortschritt(fertig, gesamt);
        }
        fortschritt(fertig, gesamt);
    }
    Ok((bytes, fehlend))
}

/// Is there street data for this position?
pub fn abdeckt(ordner: &Path, lat: f64, lon: f64) -> bool {
    Graph::datei(ordner, daten::zelle_von(daten::ilon(lon), daten::ilat(lat))).exists()
}

/// A router over the stored cells, to ask several times.
pub fn router(ordner: &Path, art: &str) -> Result<suche::Router, String> {
    let (datei, vorgabe) = profil_datei(art).ok_or("Mit dem Auto geht es offline noch nicht")?;
    let lookups = lesen_oder(ordner, "lookups.dat", LOOKUPS);
    let brf = lesen_oder(ordner, datei, vorgabe);
    let profil = profil::Profil::neu(&lookups, &brf)?;
    Ok(suche::Router::neu(Graph::neu(vec![ordner.to_path_buf()]), profil))
}

pub fn route(ordner: &Path, art: &str, punkte: &[(f64, f64)]) -> Result<suche::Ergebnis, String> {
    let mut router = router(ordner, art)?;
    let mut gesamt: Option<suche::Ergebnis> = None;
    for paar in punkte.windows(2) {
        let e = router.suchen(paar[0], paar[1], 1_500_000)?;
        gesamt = Some(match gesamt {
            None => e,
            Some(mut g) => {
                let basis = g.punkte.len() - 1;
                g.punkte.extend(e.punkte.into_iter().skip(1));
                if !g.hoehen.is_empty() && !e.hoehen.is_empty() {
                    g.hoehen.extend(e.hoehen.into_iter().skip(1));
                } else {
                    g.hoehen.clear();
                }
                g.laenge += e.laenge;
                g.dauer += e.dauer;
                g.schritte.extend(e.schritte.into_iter().map(|(i, t, a, w)| (i + basis, t, a, w)));
                g.knoten_besucht += e.knoten_besucht;
                g
            }
        });
    }
    crate::protokoll(&format!("brouter offline: {} Zellen gelesen, {} Knoten besucht",
                              router.g.gelesen, gesamt.as_ref().map(|g| g.knoten_besucht).unwrap_or(0)));
    gesamt.ok_or_else(|| "Start und Ziel fehlen".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OK_WEGE=<dir with .zelle files> cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn zellen_ansehen() {
        let ordner = std::path::PathBuf::from(std::env::var("OK_WEGE").unwrap());
        let mut g = Graph::neu(vec![ordner.clone()]);
        let mut p = profil::Profil::neu(&lesen_oder(&ordner, "lookups.dat", LOOKUPS), WANDERN).unwrap();
        for e in std::fs::read_dir(&ordner).unwrap() {
            let n = e.unwrap().file_name().into_string().unwrap();
            if let Some(s) = n.strip_suffix(".zelle") {
                let mut t = s.split('_');
                let z = (t.next().unwrap().parse().unwrap(), t.next().unwrap().parse().unwrap());
                g.zelle(z);
            }
        }
        let kanten: usize = g.knoten.iter().map(|k| k.kanten.len()).sum();
        let ohne: usize = g.knoten.iter().map(|k| k.kanten.iter().filter(|e| e.tags.is_none()).count()).sum();
        let mut ziel_fehlt = 0;
        let ids: Vec<u64> = g.knoten.iter().flat_map(|k| k.kanten.iter().map(|e| e.ziel)).collect();
        for i in &ids { if !g.index.contains_key(i) { ziel_fehlt += 1; } }
        println!("{} Knoten, {} Kanten, {} ohne Tags, {} Ziele nicht gefunden", g.knoten.len(), kanten, ohne, ziel_fehlt);
        let mut erlaubt = 0;
        for i in 0..30 {
            let k = &g.knoten[i * 97 % g.knoten.len()];
            println!("knoten {} {} ele {} kanten {}", k.ilon as f64 / 1e6 - 180.0, k.ilat as f64 / 1e6 - 90.0, k.selev as f64 / 4.0, k.kanten.len());
            for e in &k.kanten {
                if let Some(t) = &e.tags {
                    let w = p.weg(t, e.rueck);
                    if w[profil::COSTFACTOR] < 9999.0 { erlaubt += 1; }
                    println!("   rueck {} cf {} {}", e.rueck, w[profil::COSTFACTOR], p.weg_text(t));
                }
            }
        }
        println!("erlaubt {}", erlaubt);
    }
}
