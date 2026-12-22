//! HTTP ueber einen einzigen ureq-Agenten.
//!
//! Ein Agent fuer die ganze Laufzeit heisst: die TLS-Verbindungen zum
//! Server und zu den Kacheln bleiben offen und werden wiederverwendet. Im
//! 2G-Netz kostet ein TLS-Handschlag mehrere Rundreisen, also Sekunden.
//! gzip handelt ureq selbst aus (Accept-Encoding) und entpackt.

use crate::protokoll;
use serde_json::Value;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Eine eigene Kennung, keine geliehene: der Server soll sehen, wer fragt.
pub const UA: &str = concat!(
    "osmkarte-n9/",
    env!("CARGO_PKG_VERSION"),
    " (OpenStreetMap app for the Nokia N9; https://github.com/smatkovi/n9-osmkarte)"
);

pub struct Netz {
    agent: ureq::Agent,
    /// last time no answer came at all (no network): the tile server and
    /// the places then use their stored copies at once instead of waiting
    /// for every single request to fail
    ausfall: Mutex<Option<Instant>>,
}

#[derive(Debug)]
pub struct Antwort {
    pub status: u16,
    pub text: String,
    /// Location-Kopf bei Weiterleitungen
    pub ort: Option<String>,
}

pub enum Rumpf<'a> {
    Keiner,
    Json(&'a Value),
    Form(String),
}

impl Antwort {
    pub fn json(&self) -> Result<Value, String> {
        if self.text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&self.text).map_err(|e| {
            format!("Unerwartete Antwort vom Server ({}): {:.120}", e, self.text)
        })
    }
}

impl Netz {
    pub fn neu() -> Netz {
        let agent = ureq::AgentBuilder::new()
            .tls_connector(Arc::new(tls_einrichten()))
            .user_agent(UA)
            // 2G: der Verbindungsaufbau allein kann zehn Sekunden dauern.
            .timeout_connect(Duration::from_secs(30))
            .timeout(Duration::from_secs(60))
            .max_idle_connections_per_host(4)
            .redirects(3)
            .build();
        Netz { agent, ausfall: Mutex::new(None) }
    }

    /// No answer at all in the last 20 seconds (offline)?
    pub fn eben_offline(&self) -> bool {
        self.ausfall
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map(|t| t.elapsed() < Duration::from_secs(20))
            .unwrap_or(false)
    }

    fn ausgefallen(&self, ja: bool) {
        let mut a = self.ausfall.lock().unwrap_or_else(|e| e.into_inner());
        *a = if ja { Some(Instant::now()) } else { None };
    }

    /// Fuehrt eine Anfrage aus. HTTP-Fehlerstatus sind hier kein Fehler: der
    /// Aufrufer bekommt Status und Rumpf und entscheidet. Fehler ist nur,
    /// wenn gar keine Antwort kam.
    ///
    /// `geheim`: Anmeldeaufrufe. Deren Rumpf (Client-Geheimnis, Tokens)
    /// kommt nie ins Protokoll, auch nicht die Antwort.
    pub fn senden(
        &self,
        methode: &str,
        url: &str,
        kopf: &[(String, String)],
        rumpf: Rumpf,
        geheim: bool,
    ) -> Result<Antwort, String> {
        let mut anfrage = self.agent.request(methode, url).set("Accept", "application/json");
        for (k, v) in kopf {
            anfrage = anfrage.set(k, v);
        }
        let ergebnis = match rumpf {
            Rumpf::Keiner => {
                if methode == "POST" {
                    anfrage.set("Content-Length", "0").call()
                } else {
                    anfrage.call()
                }
            }
            Rumpf::Json(r) => anfrage
                .set("Content-Type", "application/json; charset=UTF-8")
                .send_string(&r.to_string()),
            Rumpf::Form(f) => anfrage
                .set("Content-Type", "application/x-www-form-urlencoded")
                .send_string(&f),
        };
        let pfad = kurz(url);
        let antwort = match ergebnis {
            Ok(a) => a,
            Err(ureq::Error::Status(_, a)) => a,
            Err(ureq::Error::Transport(t)) => {
                protokoll(&format!("netz: {} {} -> {}", methode, pfad, t));
                self.ausgefallen(kein_netz(&t));
                return Err(transportfehler(&t));
            }
        };
        self.ausgefallen(false);
        let status = antwort.status();
        let ort = antwort.header("location").map(|s| s.to_string());
        let mut roh = Vec::new();
        antwort
            .into_reader()
            .take(16 * 1024 * 1024)
            .read_to_end(&mut roh)
            .map_err(|e| format!("Antwort abgebrochen: {}", e))?;
        let text = String::from_utf8_lossy(&roh).into_owned();
        if geheim {
            protokoll(&format!("netz: {} {} -> {} ({} B)", methode, pfad, status, roh.len()));
        } else {
            let anfang: String = text.chars().take(160).collect();
            protokoll(&format!(
                "netz: {} {} -> {} ({} B) {}",
                methode, pfad, status, roh.len(), anfang.replace('\n', " ")
            ));
        }
        Ok(Antwort { status, text, ort })
    }

    /// Laedt eine Datei (Kartenkachel) herunter: (Status, Bytes).
    pub fn holen_roh(&self, url: &str) -> Result<(u16, Vec<u8>), String> {
        self.holen_roh_mit(url, &[])
    }

    /// Wie holen_roh, mit Koepfen (Ticket-PDF mit Anmeldung).
    /// A big file straight to disk (GTFS timetables: 100 MB and more);
    /// fortschritt(bytes so far, total or 0). Stops when abbrechen is set.
    pub fn datei_holen(&self, url: &str, ziel: &std::path::Path, abbrechen: &std::sync::atomic::AtomicBool,
                       mut fortschritt: impl FnMut(u64, u64)) -> Result<u64, String> {
        let antwort = match self.agent.get(url).timeout(Duration::from_secs(3600)).call() {
            Ok(a) => a,
            Err(ureq::Error::Status(c, _)) => return Err(format!("Server antwortet mit {}", c)),
            Err(ureq::Error::Transport(t)) => {
                self.ausgefallen(kein_netz(&t));
                return Err(transportfehler(&t));
            }
        };
        self.ausgefallen(false);
        let gesamt: u64 = antwort.header("Content-Length").and_then(|x| x.parse().ok()).unwrap_or(0);
        let tmp = ziel.with_extension("teil");
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut r = antwort.into_reader();
        let mut puffer = vec![0u8; 64 * 1024];
        let mut n = 0u64;
        let mut gemeldet = 0u64;
        loop {
            if abbrechen.load(std::sync::atomic::Ordering::SeqCst) {
                let _ = std::fs::remove_file(&tmp);
                return Err("Abgebrochen".into());
            }
            let k = r.read(&mut puffer).map_err(|e| format!("Download abgebrochen: {}", e))?;
            if k == 0 {
                break;
            }
            std::io::Write::write_all(&mut f, &puffer[..k]).map_err(|e| format!("Speichern: {}", e))?;
            n += k as u64;
            if n - gemeldet > 256 * 1024 {
                gemeldet = n;
                fortschritt(n, gesamt);
            }
        }
        drop(f);
        if gesamt > 0 && n != gesamt {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Download unvollständig ({} von {} Bytes)", n, gesamt));
        }
        std::fs::rename(&tmp, ziel).map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn holen_roh_mit(&self, url: &str, kopf: &[(String, String)]) -> Result<(u16, Vec<u8>), String> {
        let mut anfrage = self.agent.get(url);
        for (k, v) in kopf {
            anfrage = anfrage.set(k, v);
        }
        let antwort = match anfrage.call() {
            Ok(a) => a,
            Err(ureq::Error::Status(_, a)) => a,
            Err(ureq::Error::Transport(t)) => {
                self.ausgefallen(kein_netz(&t));
                return Err(transportfehler(&t));
            }
        };
        self.ausgefallen(false);
        let status = antwort.status();
        let mut roh = Vec::new();
        antwort
            .into_reader()
            .take(16 * 1024 * 1024)
            .read_to_end(&mut roh)
            .map_err(|e| format!("Download abgebrochen: {}", e))?;
        Ok((status, roh))
    }
}

/// Die Wurzelzertifikate kommen aus dem Binary, nicht vom Geraet.
///
/// Harmattan fuehrt seine eigene Zertifikatsablage, Stand 2013: die kennt
/// die heutigen Wurzeln nicht. Geprueft wird gegen das Mozilla-Buendel von
/// curl.se (certs/cacert.pem, beim Bauen eingebettet). Aktualisieren: die
/// Datei ersetzen und neu bauen.
fn tls_einrichten() -> native_tls::TlsConnector {
    const BUENDEL: &str = include_str!("../certs/cacert.pem");
    let mut bauer = native_tls::TlsConnector::builder();
    bauer.disable_built_in_roots(true);
    let mut anzahl = 0;
    for block in BUENDEL.split("-----END CERTIFICATE-----") {
        let anfang = match block.find("-----BEGIN CERTIFICATE-----") {
            Some(a) => a,
            None => continue,
        };
        let pem = format!("{}-----END CERTIFICATE-----\n", &block[anfang..]);
        if let Ok(zert) = native_tls::Certificate::from_pem(pem.as_bytes()) {
            bauer.add_root_certificate(zert);
            anzahl += 1;
        }
    }
    protokoll(&format!("netz: {} Wurzelzertifikate geladen", anzahl));
    bauer.build().expect("OpenSSL laesst sich nicht einrichten")
}

/// Adresse ohne Abfrageteil fuers Protokoll.
fn kurz(url: &str) -> String {
    let ohne = url.split('?').next().unwrap_or(url);
    ohne.trim_start_matches("https://").to_string()
}

/// No connection at all (no network, no name lookup) -- not a slow answer:
/// a timeout on 2G must not make the app think it is offline.
fn kein_netz(t: &ureq::Transport) -> bool {
    matches!(t.kind(), ureq::ErrorKind::Dns | ureq::ErrorKind::ConnectionFailed)
        && !t.to_string().contains("timed out")
}

fn transportfehler(t: &ureq::Transport) -> String {
    let text = t.to_string();
    if text.contains("Dns") || text.contains("resolve") || text.contains("lookup") {
        "Keine Verbindung: der Server ist nicht erreichbar (kein Netz?).".into()
    } else if text.contains("timed out") || text.contains("Timeout") {
        "Zeitüberschreitung: der Server antwortet nicht.".into()
    } else {
        format!("Netzwerkfehler: {}", text)
    }
}
