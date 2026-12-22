//! Kartenkacheln fuer die Oberflaeche, ueber 127.0.0.1.
//!
//! Das Qt 4.7 des N9 kann die Kachelserver (nur TLS 1.2) nicht selbst
//! erreichen. Deshalb laeuft hier ein winziger HTTP-Server nur fuer die
//! eigene App: `GET /<ebene>/<z>/<x>/<y>.png` liefert die Kachel aus
//! ~/.cache/osmkarte/kacheln/<ebene> oder holt sie einmal vom Kachelserver
//! der Ebene (osm: OpenStreetMap Standard, topo: OpenTopoMap). QML
//! laedt sie dann wie jedes andere Bild, asynchron und mit eigenem
//! Zwischenspeicher.
//!
//! Fuers 2G-Netz:
//! * jede Kachel geht nur einmal uebers Netz (30 Tage behalten, danach
//!   neu, und wenn das scheitert, gilt die alte weiter);
//! * hoechstens zwei Downloads gleichzeitig -- mehr verstopft die Leitung
//!   nur, und die Route soll vor den Kacheln ankommen;
//! * der Sparmodus der Oberflaeche fragt eine Zoomstufe tiefer und zeigt
//!   doppelt so gross: ein Viertel der Kacheln.
//!
//! Offline-Gebiete (offline.rs) liegen dauerhaft unter
//! ~/.local/share/osmkarte/offline/kacheln, nicht im Cache: eine Kachel von
//! dort hat Vorrang, und wird sie online erneuert, bleibt sie dort.
//! Kam eben gar keine Antwort aus dem Netz (Netz::eben_offline), gibt es
//! sofort die gespeicherte Kachel oder 502 -- die Karte zeigt dann die
//! naechstgroebere Kachel vergroessert (Karte.qml).

use crate::netz::Netz;
use crate::protokoll;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

/// Ebene -> (Server, hoechste Zoomstufe)
pub fn quelle(ebene: &str) -> Option<(&'static str, u32)> {
    match ebene {
        "osm" => Some(("https://tile.openstreetmap.org", 19)),
        "topo" => Some(("https://tile.opentopomap.org", 17)),
        _ => None,
    }
}
const GUELTIG: Duration = Duration::from_secs(30 * 86400);
const GLEICHZEITIG: usize = 2;

static PORT: OnceLock<u16> = OnceLock::new();
/// shared by the map and the offline download: never more than two
/// downloads from the tile servers at once (their usage policy)
static SCHRANKE: Schranke = Schranke { frei: Mutex::new(GLEICHZEITIG), signal: Condvar::new() };

struct Schranke {
    frei: Mutex<usize>,
    signal: Condvar,
}

impl Schranke {
    fn betreten(&self) {
        let mut f = self.frei.lock().unwrap_or_else(|e| e.into_inner());
        while *f == 0 {
            f = self.signal.wait(f).unwrap_or_else(|e| e.into_inner());
        }
        *f -= 1;
    }
    fn verlassen(&self) {
        let mut f = self.frei.lock().unwrap_or_else(|e| e.into_inner());
        *f += 1;
        self.signal.notify_one();
    }
}

/// Startet den Server beim ersten Aufruf und gibt seinen Port zurueck.
pub fn port(ordner: PathBuf, offline: PathBuf, netz: Arc<Netz>) -> Result<u16, String> {
    if let Some(p) = PORT.get() {
        return Ok(*p);
    }
    let lauscher = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Kachelserver: {}", e))?;
    let port = lauscher.local_addr().map_err(|e| e.to_string())?.port();
    if PORT.set(port).is_err() {
        // ein anderer Faden war schneller
        return Ok(*PORT.get().unwrap());
    }
    std::thread::spawn(move || {
        for strom in lauscher.incoming() {
            let strom = match strom {
                Ok(s) => s,
                Err(_) => continue,
            };
            let (ordner, offline, netz) = (ordner.clone(), offline.clone(), netz.clone());
            std::thread::spawn(move || bedienen(strom, &ordner, &offline, &netz, &SCHRANKE));
        }
    });
    protokoll(&format!("kacheln: lausche auf 127.0.0.1:{}", port));
    Ok(port)
}

fn antworten(mut strom: TcpStream, status: &str, art: &str, inhalt: &[u8]) {
    let kopf = format!(
        "HTTP/1.0 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: max-age=86400\r\nConnection: close\r\n\r\n",
        status, art, inhalt.len()
    );
    let _ = strom.write_all(kopf.as_bytes());
    let _ = strom.write_all(inhalt);
    let _ = strom.flush();
}

/// "/osm/14/8936/5681.png" -> ("osm", 14, 8936, 5681), nur gueltige Kacheln.
fn pfad_lesen(pfad: &str) -> Option<(&'static str, u32, u32, u32)> {
    let p = pfad.trim_start_matches('/').trim_end_matches(".png");
    let mut t = p.split('/');
    let ebene = match t.next()? {
        "osm" => "osm",
        "topo" => "topo",
        _ => return None,
    };
    let z: u32 = t.next()?.parse().ok()?;
    let x: u32 = t.next()?.parse().ok()?;
    let y: u32 = t.next()?.parse().ok()?;
    if t.next().is_some() || z > quelle(ebene)?.1 {
        return None;
    }
    let n = 1u32 << z;
    if x >= n || y >= n {
        return None;
    }
    Some((ebene, z, x, y))
}

/// Path of a tile below a root (cache or offline)
pub fn datei_pfad(wurzel: &Path, ebene: &str, z: u32, x: u32, y: u32) -> PathBuf {
    wurzel.join(ebene).join(z.to_string()).join(x.to_string()).join(format!("{}.png", y))
}

fn alter(datei: &Path) -> Option<Duration> {
    std::fs::metadata(datei)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
}

fn ablegen(datei: &Path, daten: &[u8]) -> bool {
    if let Some(eltern) = datei.parent() {
        let _ = std::fs::create_dir_all(eltern);
    }
    let neben = datei.with_extension(format!("{}.neu", std::process::id()));
    std::fs::write(&neben, daten).is_ok() && std::fs::rename(&neben, datei).is_ok()
}

/// Offline download of one tile into `offline`: nothing to do when the
/// stored one is younger than `max_alter`; a fresh copy from the cache is
/// moved over; otherwise it is downloaded. Ok(size in bytes).
pub fn sichern(cache: &Path, offline: &Path, netz: &Netz, ebene: &str, z: u32, x: u32, y: u32,
               max_alter: Duration) -> Result<u64, String> {
    let ziel = datei_pfad(offline, ebene, z, x, y);
    if let (Some(a), Ok(m)) = (alter(&ziel), std::fs::metadata(&ziel)) {
        if a < max_alter {
            return Ok(m.len());
        }
    }
    let im_cache = datei_pfad(cache, ebene, z, x, y);
    if alter(&im_cache).map(|a| a < max_alter).unwrap_or(false) {
        if let Some(eltern) = ziel.parent() {
            let _ = std::fs::create_dir_all(eltern);
        }
        if std::fs::rename(&im_cache, &ziel).is_ok() {
            return Ok(std::fs::metadata(&ziel).map(|m| m.len()).unwrap_or(0));
        }
    }
    let server = quelle(ebene).map(|q| q.0).ok_or("unbekannte Ebene")?;
    SCHRANKE.betreten();
    let geholt = netz.holen_roh(&format!("{}/{}/{}/{}.png", server, z, x, y));
    SCHRANKE.verlassen();
    match geholt {
        Ok((200, daten)) if daten.starts_with(b"\x89PNG") => {
            if !ablegen(&ziel, &daten) {
                return Err("Kachel ließ sich nicht speichern (Speicher voll?)".into());
            }
            let _ = std::fs::remove_file(&im_cache);
            Ok(daten.len() as u64)
        }
        Ok((s, _)) => Err(format!("Kachelserver: HTTP {}", s)),
        Err(e) => Err(e),
    }
}

fn bedienen(strom: TcpStream, ordner: &PathBuf, offline: &PathBuf, netz: &Netz, schranke: &Schranke) {
    let _ = strom.set_read_timeout(Some(Duration::from_secs(10)));
    let mut leser = BufReader::new(match strom.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut zeile = String::new();
    if leser.read_line(&mut zeile).is_err() {
        return;
    }
    // Kopfzeilen ueberlesen
    let mut rest = String::new();
    while leser.read_line(&mut rest).map(|n| n > 2).unwrap_or(false) {
        rest.clear();
    }
    let mut teile = zeile.split_whitespace();
    let (methode, pfad) = (teile.next().unwrap_or(""), teile.next().unwrap_or(""));
    let kachel = if methode == "GET" { pfad_lesen(pfad) } else { None };
    let (ebene, z, x, y) = match kachel {
        Some(k) => k,
        None => return antworten(strom, "404 Not Found", "text/plain", b"nein"),
    };
    let server = quelle(ebene).map(|q| q.0).unwrap_or("");
    // an offline area's tile first; renewed it stays there
    let dort = datei_pfad(offline, ebene, z, x, y);
    let datei = if dort.exists() { dort } else { datei_pfad(ordner, ebene, z, x, y) };
    let alt = std::fs::read(&datei).ok();
    let frisch = alter(&datei).map(|a| a < GUELTIG).unwrap_or(false);
    if let (Some(daten), true) = (&alt, frisch) {
        return antworten(strom, "200 OK", "image/png", daten);
    }
    if netz.eben_offline() {
        return match alt {
            Some(daten) => antworten(strom, "200 OK", "image/png", &daten),
            None => antworten(strom, "502 Bad Gateway", "text/plain", b"offline"),
        };
    }
    schranke.betreten();
    let geholt = netz.holen_roh(&format!("{}/{}/{}/{}.png", server, z, x, y));
    schranke.verlassen();
    match geholt {
        Ok((200, daten)) if daten.starts_with(b"\x89PNG") => {
            ablegen(&datei, &daten);
            antworten(strom, "200 OK", "image/png", &daten)
        }
        other => {
            if let Some(daten) = alt {
                return antworten(strom, "200 OK", "image/png", &daten);
            }
            let grund = match other {
                Ok((s, _)) => format!("HTTP {}", s),
                Err(e) => e,
            };
            protokoll(&format!("kacheln: {}/{}/{}/{} -> {}", ebene, z, x, y, grund));
            antworten(strom, "502 Bad Gateway", "text/plain", grund.as_bytes())
        }
    }
}

/// Belegter Platz der Kacheln in Bytes (fuer die Einstellungen).
pub fn groesse(ordner: &PathBuf) -> u64 {
    fn summe(p: &std::path::Path) -> u64 {
        let mut s = 0;
        if let Ok(it) = std::fs::read_dir(p) {
            for e in it.flatten() {
                let m = match e.metadata() {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                s += if m.is_dir() { summe(&e.path()) } else { m.len() };
            }
        }
        s
    }
    summe(ordner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pfade() {
        assert_eq!(pfad_lesen("/osm/14/8936/5681.png"), Some(("osm", 14, 8936, 5681)));
        assert_eq!(pfad_lesen("/osm/1/2/0.png"), None);
        assert_eq!(pfad_lesen("/../../etc/passwd"), None);
        assert_eq!(pfad_lesen("/osm/14/1/2/3.png"), None);
        assert_eq!(pfad_lesen("/topo/18/1/2.png"), None);
        assert_eq!(pfad_lesen("/x/1/0/0.png"), None);
    }
}
