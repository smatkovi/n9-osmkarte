//! Commands of the service. Every command takes a JSON object and returns
//! one (or an error text in German, shown as it is).
//!
//!   start                        {port}  tile server on 127.0.0.1
//!   suche   {text, lat?, lon?}   [{name, zusatz, art, lat, lon}]
//!   umkehr  {lat, lon}           {name, zusatz}  (place under a long press)
//!   route   {art, punkte, berge} route with steps, see route.rs
//!   details {osm, wochentag, minute} opening hours etc., see details.rs
//!   poi     {s, w, n, o, wochentag, minute, server} places on the map, see poi.rs
//!   orte_lesen / orte_schreiben  favourites and recent places (JSON list)
//!   einst_lesen / einst_schreiben settings (defaults filled in)
//!   kacheln_groesse / kacheln_leeren

use crate::ablage::Ablage;
use crate::netz::Netz;
use crate::{details, kacheln, poi, route, suche};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct Kontext {
    pub ablage: Ablage,
    pub netz: Arc<Netz>,
    pub orte: poi::Ablage,
}

impl Kontext {
    pub fn neu(ablage: Ablage) -> Kontext {
        let orte = poi::Ablage::neu(ablage.cache.join("orte"));
        Kontext { ablage, netz: Arc::new(Netz::neu()), orte }
    }
}

pub fn bearbeiten(k: &Kontext, befehl: &str, w: &Value) -> Result<Value, String> {
    match befehl {
        "start" => {
            let port = kacheln::port(k.ablage.kacheln(), k.netz.clone())?;
            Ok(json!({ "port": port }))
        }
        "suche" => suche::suchen(&k.netz, w),
        "umkehr" => suche::umkehren(&k.netz, w),
        "route" => route::planen(&k.netz, w),
        "details" => {
            let osm = w.get("osm").and_then(|x| x.as_str()).unwrap_or("");
            let bekannt = k.orte.tags.lock().unwrap_or_else(|e| e.into_inner()).get(osm).cloned();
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
        _ => Err(format!("Unbekannter Befehl: {}", befehl)),
    }
}

/// Settings with their defaults; stored values win.
fn einstellungen(k: &Kontext) -> Value {
    let mut e = json!({
        "server": "auto",            // auto | brouter | valhalla | osrm
        "suchdienst": "photon",      // photon | nominatim
        "berge": 0.5,                // 0 = hills do not matter, 1 = avoid them
        "ebene": "osm",              // osm | topo
        "art": "fuss",               // fuss | rad | auto
        "vibration": true,           // short buzz before a turn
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
