//! osm-dienst: the network side of OSM Karte for the N9.
//!
//! Reads requests line by line from stdin, `id TAB command TAB json`, and
//! writes exactly one answer per request, `id TAB 1|0 TAB json`, to stdout.
//! Every request runs in its own thread; the UI matches answers by id.
//! When stdin closes the app is gone, and the service ends.
//!
//! Try it from the command line:
//!
//!     printf '1\tsuche\t{"text":"Abisko"}\n' | osm-dienst

mod ablage;
mod api;
mod details;
mod fahrplan;
mod kacheln;
mod netz;
mod brouter;
mod oev;
mod offline;
mod poi;
mod polylinie;
mod route;
mod rubrik;
mod suche;
mod zeit;

use serde_json::Value;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

static PROTOKOLL: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();

/// One line to stderr and to ~/.cache/osmkarte/dienst.log (for starts from
/// the launcher, where nobody reads stderr). Truncated past 300 KB.
pub fn protokoll(zeile: &str) {
    eprintln!("{}", zeile);
    if let Some(m) = PROTOKOLL.get() {
        if let Ok(mut f) = m.lock() {
            if let Some(f) = f.as_mut() {
                let _ = writeln!(f, "{} {}", zeit::jetzt_text(), zeile);
            }
        }
    }
}

fn protokoll_oeffnen(ablage: &ablage::Ablage) {
    let pfad = ablage.cache.join("dienst.log");
    let zu_gross = std::fs::metadata(&pfad).map(|m| m.len() > 300 * 1024).unwrap_or(false);
    let datei = std::fs::OpenOptions::new()
        .create(true)
        .append(!zu_gross)
        .write(true)
        .truncate(zu_gross)
        .open(&pfad)
        .ok();
    let _ = PROTOKOLL.set(Mutex::new(datei));
}

fn schreiben(aus: &Mutex<std::io::Stdout>, id: &str, ergebnis: Result<Value, String>) {
    let (ok, json) = match ergebnis {
        Ok(v) => ("1", v.to_string()),
        Err(e) => ("0", Value::String(e).to_string()),
    };
    let mut aus = aus.lock().unwrap_or_else(|e| e.into_inner());
    // one write per line, so two threads never interleave inside a line
    let zeile = format!("{}\t{}\t{}\n", id, ok, json);
    let _ = aus.write_all(zeile.as_bytes());
    let _ = aus.flush();
}

fn main() {
    let ablage = ablage::Ablage::neu();
    protokoll_oeffnen(&ablage);
    let kontext = Arc::new(api::Kontext::neu(ablage));
    let aus = Arc::new(Mutex::new(std::io::stdout()));
    let laufend = Arc::new(AtomicUsize::new(0));

    protokoll(&format!("osm-dienst {}: bereit", env!("CARGO_PKG_VERSION")));

    let stdin = std::io::stdin();
    for zeile in stdin.lock().lines() {
        let zeile = match zeile {
            Ok(z) => z,
            Err(_) => break,
        };
        let mut teile = zeile.splitn(3, '\t');
        let (id, befehl, json) = match (teile.next(), teile.next(), teile.next()) {
            (Some(i), Some(b), Some(j)) => (i.to_string(), b.to_string(), j.to_string()),
            _ => {
                protokoll(&format!("osm-dienst: unlesbare Anfrage ({} Zeichen)", zeile.len()));
                continue;
            }
        };
        let kontext = kontext.clone();
        let aus = aus.clone();
        let laufend = laufend.clone();
        laufend.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let werte: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
            let beginn = Instant::now();
            let ergebnis = api::bearbeiten(&kontext, &befehl, &werte);
            match &ergebnis {
                Ok(_) => protokoll(&format!(
                    "osm-dienst: {} ok in {} ms", befehl, beginn.elapsed().as_millis())),
                Err(e) => protokoll(&format!(
                    "osm-dienst: {} FEHLER in {} ms: {}", befehl, beginn.elapsed().as_millis(), e)),
            }
            schreiben(&aus, &id, ergebnis);
            laufend.fetch_sub(1, Ordering::SeqCst);
        });
    }
    let ende = Instant::now() + Duration::from_secs(30);
    while laufend.load(Ordering::SeqCst) > 0 && Instant::now() < ende {
        std::thread::sleep(Duration::from_millis(20));
    }
}
