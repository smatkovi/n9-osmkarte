//! Commands of the service. Every command takes a JSON object and returns
//! one (or an error text in German, shown as it is).
//!
//!   start                        {port}  tile server on 127.0.0.1
//!   suche   {text, lat?, lon?}   [{name, zusatz, art, lat, lon}]
//!   umkehr  {lat, lon}           {name, zusatz}  (place under a long press)
//!   route   {art, punkte, berge} route with steps, see route.rs
//!   oev     {von, nach, zeit?, ankunft?, cursor?} public transport, see oev.rs
//!   abfahrten {lat, lon, zeit?} departures at the nearest stop
//!   fahrplan_quellen / fahrplan_laden  timetables of an offline area, see fahrplan.rs
//!   details {osm, wochentag, minute} opening hours etc., see details.rs
//!   poi     {s, w, n, o, wochentag, minute, server} places on the map, see poi.rs
//!   orte_lesen / orte_schreiben  favourites and recent places (JSON list)
//!   einst_lesen / einst_schreiben settings (defaults filled in)
//!   kacheln_groesse / kacheln_leeren   the cache only, not the offline areas
//!   offline_schaetzen / offline_laden / offline_stand / offline_abbrechen /
//!   offline_loeschen                   offline areas, see offline.rs

use crate::ablage::Ablage;
use crate::netz::Netz;
use crate::{details, fahrplan, kacheln, oev, offline, poi, route, rubrik, suche, zeit};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct Kontext {
    pub ablage: Ablage,
    pub netz: Arc<Netz>,
    pub orte: poi::Ablage,
    pub offline: Arc<offline::Offline>,
}

impl Kontext {
    pub fn neu(ablage: Ablage) -> Kontext {
        let off = offline::Offline::neu(ablage.daten.join("offline"), ablage.kacheln(), ablage.cache.join("orte"));
        let orte = poi::Ablage::neu(ablage.cache.join("orte"), off.orte());
        Kontext { ablage, netz: Arc::new(Netz::neu()), orte, offline: Arc::new(off) }
    }
}

pub fn bearbeiten(k: &Kontext, befehl: &str, w: &Value) -> Result<Value, String> {
    // the phone's time zone, for times written into texts
    if let Some(v) = w.get("versatz").and_then(|x| x.as_i64()) {
        zeit::versatz_setzen(v);
    }
    match befehl {
        "start" => {
            let port = kacheln::port(k.ablage.kacheln(), k.offline.kacheln(), k.netz.clone())?;
            Ok(json!({ "port": port }))
        }
        "suche" => {
            // without network: the names of the places of the offline areas
            let text = w.get("text").and_then(|x| x.as_str()).unwrap_or("");
            let (lat, lon) = (w.get("lat").and_then(|x| x.as_f64()), w.get("lon").and_then(|x| x.as_f64()));
            // a category ("Supermarkt", "WC offen"): the nearest such places first
            let mut aus: Vec<Value> = Vec::new();
            let mut rubrik_fehler = String::new();
            let mut rubrik_genau = false; // a whole category word, and the search worked
            let treffer = rubrik::erkennen(text);
            if let Some(t) = &treffer {
                match rubrik::suchen(&k.netz, &k.orte, t, w) {
                    Ok(l) => {
                        rubrik_genau = t.genau;
                        if l.is_empty() {
                            rubrik_fehler = format!("Keine {} in der Nähe gefunden", t.rubrik.mehrzahl);
                        }
                        aus = l;
                    }
                    Err(e) => rubrik_fehler = e,
                }
            }
            if rubrik_genau {
                // places merely named "Hütte" far away are no help here
                return if aus.is_empty() { Err(rubrik_fehler) } else { Ok(Value::Array(aus)) };
            }
            // then the places by name
            let namen = match suche::suchen(&k.netz, w) {
                Ok(Value::Array(l)) => Ok(l),
                Ok(_) => Ok(Vec::new()),
                Err(e) => {
                    let t = offline::suchen(&k.offline, text, lat, lon);
                    if t.is_empty() { Err(e) } else { Ok(t) }
                }
            };
            match namen {
                Ok(l) => {
                    let schon: std::collections::HashSet<String> =
                        aus.iter().filter_map(|o| o.get("osm").and_then(|x| x.as_str()).map(|s| s.to_string())).collect();
                    aus.extend(l.into_iter().filter(|o| {
                        o.get("osm").and_then(|x| x.as_str()).map(|s| s.is_empty() || !schon.contains(s)).unwrap_or(true)
                    }));
                }
                Err(e) if aus.is_empty() => return Err(if rubrik_fehler.is_empty() { e } else { rubrik_fehler }),
                Err(_) => {}
            }
            Ok(Value::Array(aus))
        }
        "rubriken" => Ok(rubrik::liste()),
        "umkehr" => suche::umkehren(&k.netz, w),
        "route" => route::planen(&k.netz, w, &k.offline.wege()),
        "oev" => {
            let zahl = |n: &str, i: usize| w.get(n).and_then(|x| x.get(i)).and_then(|x| x.as_f64()).unwrap_or(0.0);
            let plan = k.offline.fahrplan_fuer((zahl("von", 0), zahl("von", 1)), (zahl("nach", 0), zahl("nach", 1)));
            let quelle = w.get("quelle").and_then(|x| x.as_str()).unwrap_or("auto");
            match (&plan, quelle) {
                (Some(p), "offline") => fahrplan::suchen(p, &k.offline.wege(), w),
                (None, "offline") => Err("Für diese Strecke ist kein Fahrplan gespeichert (Offline-Gebiete → Fahrplan)".into()),
                (Some(p), _) if k.netz.eben_offline() => fahrplan::suchen(p, &k.offline.wege(), w),
                _ => match oev::transitous(&k.netz, w) {
                    // no network or Transitous fails: the stored timetable
                    Err(e) if plan.is_some() && !e.starts_with("Keine Verbindung") => {
                        crate::protokoll(&format!("oev: online nicht ({}), suche offline", e));
                        fahrplan::suchen(plan.as_ref().unwrap(), &k.offline.wege(), w)
                    }
                    x => x,
                },
            }
        }
        "abfahrten" => {
            let (lat, lon) = (w.get("lat").and_then(|x| x.as_f64()).unwrap_or(0.0), w.get("lon").and_then(|x| x.as_f64()).unwrap_or(0.0));
            let plan = k.offline.fahrplan_fuer((lat, lon), (lat, lon));
            match &plan {
                Some(p) if k.netz.eben_offline() => fahrplan::abfahrten(p, w),
                _ => match oev::abfahrten(&k.netz, w) {
                    Err(_) if plan.is_some() => fahrplan::abfahrten(plan.as_ref().unwrap(), w),
                    x => x,
                },
            }
        }
        "fahrplan_quellen" => offline::fahrplan_quellen(&k.offline, &k.netz, w),
        "fahrplan_laden" => offline::fahrplan_laden(&k.offline, &k.netz, w),
        "details" => {
            let osm = w.get("osm").and_then(|x| x.as_str()).unwrap_or("");
            let mut bekannt = k.orte.tags.lock().unwrap_or_else(|e| e.into_inner()).get(osm).cloned();
            // not on the map just now: from the stored tile (offline too)
            if let (None, Some(lat), Some(lon)) = (&bekannt, w.get("lat").and_then(|x| x.as_f64()),
                                                   w.get("lon").and_then(|x| x.as_f64())) {
                bekannt = poi::tags_lesen(&k.orte, lat, lon, osm);
            }
            details::holen(&k.netz, w, bekannt)
        }
        "poi" => poi::laden(&k.netz, &k.orte, w),
        "orte_lesen" => Ok(k.ablage.lesen(&k.ablage.orte()).unwrap_or(json!([]))),
        "orte_schreiben" => {
            let liste = w.get("orte").cloned().unwrap_or(json!([]));
            k.ablage.schreiben(&k.ablage.orte(), &liste).map_err(|e| e.to_string())?;
            Ok(json!({}))
        }
        "einst_lesen" => Ok(einstellungen(k)),
        "einst_schreiben" => {
            let mut e = einstellungen(k);
            if let (Some(ziel), Some(neu)) = (e.as_object_mut(), w.as_object()) {
                for (key, wert) in neu {
                    ziel.insert(key.clone(), wert.clone());
                }
            }
            k.ablage.schreiben(&k.ablage.einstellungen(), &e).map_err(|e| e.to_string())?;
            Ok(e)
        }
        "kacheln_groesse" => Ok(json!({ "bytes": kacheln::groesse(&k.ablage.kacheln())
                                              + kacheln::groesse(&k.ablage.cache.join("orte")) })),
        "kacheln_leeren" => {
            let _ = std::fs::remove_dir_all(k.ablage.kacheln());
            let _ = std::fs::remove_dir_all(k.ablage.cache.join("orte"));
            Ok(json!({}))
        }
        "offline_schaetzen" => offline::schaetzen(w),
        "offline_laden" => offline::laden(&k.offline, &k.netz, w),
        "offline_stand" => {
            let mut s = offline::stand(&k.offline);
            s["bytes"] = json!(offline::groesse(&k.offline));
            Ok(s)
        }
        "offline_abbrechen" => Ok(offline::abbrechen(&k.offline)),
        "offline_loeschen" => offline::loeschen(&k.offline, w),
        // only the street data of a rectangle (for testing; synchronous)
        "wege_laden" => {
            let z = |n: &str| w.get(n).and_then(|x| x.as_f64()).unwrap_or(0.0);
            let zellen = crate::brouter::zellen_fuer(z("s"), z("w"), z("n"), z("o"), 0.0);
            let stop = std::sync::atomic::AtomicBool::new(false);
            let (bytes, fehlend) = crate::brouter::laden(&k.netz, &k.offline.wege(), &zellen, &stop, |_, _| {})?;
            Ok(json!({ "zellen": zellen.len(), "bytes": bytes, "fehlend": fehlend }))
        }
        _ => Err(format!("Unbekannter Befehl: {}", befehl)),
    }
}

/// Settings with their defaults; stored values win.
fn einstellungen(k: &Kontext) -> Value {
    let mut e = json!({
        "server": "auto",            // auto | brouter | valhalla | osrm | offline
        "suchdienst": "photon",      // photon | nominatim
        "berge": 0.5,                // 0 = hills do not matter, 1 = avoid them
        "ebene": "osm",              // osm | topo
        "art": "fuss",               // fuss | rad | auto | oev
        "oev_quelle": "auto",        // auto | online | offline
        "vibration": true,           // short buzz before a turn
        "ansage": "de",              // spoken turns: de | en | aus
        "fahrt3d": true,             // tilted map while navigating
        "wach": true,                // screen stays on while navigating
        "sparsam": false,            // half the tiles (one zoom level lower)
        "overpass": "auto",          // auto (all servers in turn) or one URL
        "orte_zeigen": true,         // places on the map from zoom 16
        "orte_pruefen": 7,           // days until a stored tile is checked for changes
        "gruppen": ["essen", "einkauf", "unterkunft", "nuetzlich", "sehenswert"],
    });
    if let (Some(ziel), Some(Value::Object(alt))) = (e.as_object_mut(), k.ablage.lesen(&k.ablage.einstellungen())) {
        for (key, wert) in alt {
            ziel.insert(key, wert);
        }
    }
    e
}
