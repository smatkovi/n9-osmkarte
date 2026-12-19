//! Details of a place from OpenStreetMap: opening hours, phone, website,
//! wheelchair access.
//!
//!   details {osm: "N123" | "W45" | "R6", wochentag (0 = Sunday, as in JS),
//!            minute (minutes since midnight, the phone's local time)}
//!
//! The tags come from the OSM API (api.openstreetmap.org, one small request).
//! opening_hours is shown with German day names; the common forms
//! ("Mo-Fr 08:00-18:00; Sa 09:00-13:00", "24/7", "off", times past
//! midnight) are also evaluated to "open now until ..." -- for anything
//! fancier (months, holidays, sunrise) only the text is shown.

use crate::netz::{Netz, Rumpf};
use serde_json::{json, Value};

const TAGE_DE: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
const TAGE_OSM: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

pub fn holen(netz: &Netz, w: &Value, bekannt: Option<Value>) -> Result<Value, String> {
    // JS: 0 = Sunday
    let tag_js = w.get("wochentag").and_then(|x| x.as_i64()).unwrap_or(1);
    let minute = w.get("minute").and_then(|x| x.as_i64()).unwrap_or(720) as i32;
    if let Some(tags) = bekannt {
        return Ok(aufbereiten(&tags, tag_js, minute));
    }
    let osm = w.get("osm").and_then(|x| x.as_str()).unwrap_or("");
    let (typ, id) = match (osm.chars().next(), osm.get(1..).and_then(|s| s.parse::<u64>().ok())) {
        (Some('N'), Some(id)) => ("node", id),
        (Some('W'), Some(id)) => ("way", id),
        (Some('R'), Some(id)) => ("relation", id),
        _ => return Err("Kein OSM-Objekt".into()),
    };
    let url = format!("https://api.openstreetmap.org/api/0.6/{}/{}.json", typ, id);
    let a = netz.senden("GET", &url, &[], Rumpf::Keiner, false)?;
    if a.status != 200 {
        return Err(format!("OSM antwortet mit {}", a.status));
    }
    let d = a.json()?;
    let tags = d.pointer("/elements/0/tags").cloned().unwrap_or(json!({}));
    Ok(aufbereiten(&tags, tag_js, minute))
}

/// OSM tags -> what the place panel shows
pub fn aufbereiten(tags: &Value, tag_js: i64, minute: i32) -> Value {
    let t = |k: &str| tags.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let tag = ((tag_js + 6) % 7) as usize;
    let roh = t("opening_hours");
    let (offen, status) = oeffnung(&roh, tag, minute);
    let adresse = {
        let s = format!("{} {}", t("addr:street"), t("addr:housenumber")).trim().to_string();
        let o = format!("{} {}", t("addr:postcode"), t("addr:city")).trim().to_string();
        [s, o].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(", ")
    };
    let web = {
        let w = t("website");
        if w.is_empty() { t("contact:website") } else { w }
    };
    let telefon = {
        let p = t("phone");
        if p.is_empty() { t("contact:phone") } else { p }
    };
    json!({
        "zeiten": if roh.is_empty() { Vec::new() } else { zeilen_de(&roh) },
        "zeiten_roh": roh,
        "offen": offen,
        "status": status,
        "telefon": telefon,
        "web": web,
        "rollstuhl": match t("wheelchair").as_str() {
            "yes" => "ja", "limited" => "eingeschränkt", "no" => "nein", _ => "" },
        "adresse": adresse,
        "kueche": t("cuisine").replace(';', ", ").replace('_', " "),
    })
}

/// (open now as true/false/null, German status) for an opening_hours text;
/// tag: Mo = 0
pub fn oeffnung(roh: &str, tag: usize, minute: i32) -> (Value, String) {
    match woche_lesen(roh) {
        Some(woche) if !roh.trim().is_empty() => status(&woche, tag, minute),
        _ => (Value::Null, String::new()),
    }
}

/// The rules with German day names, one per line.
pub fn zeilen_de(roh: &str) -> Vec<String> {
    roh.replace("||", ";")
        .split(';')
        .map(|r| r.trim())
        .filter(|r| !r.is_empty())
        .map(|r| {
            let mut s = r.to_string();
            for (o, d) in TAGE_OSM.iter().zip(TAGE_DE.iter()) {
                s = s.replace(o, d);
            }
            s.replace("PH", "Feiertag")
                .replace("SH", "Schulferien")
                .replace("off", "geschlossen")
                .replace("closed", "geschlossen")
                .replace("24/7", "rund um die Uhr")
                .replace('-', "–")
        })
        .collect()
}

type Woche = Vec<Vec<(i32, i32)>>; // per day (Mo = 0): intervals in minutes, end may pass 1440

fn zeit_lesen(s: &str) -> Option<i32> {
    let mut t = s.trim().split(':');
    let h: i32 = t.next()?.trim().parse().ok()?;
    let m: i32 = t.next()?.trim().parse().ok()?;
    if t.next().is_some() || h > 48 || m > 59 {
        return None;
    }
    Some(h * 60 + m)
}

fn tag_index(s: &str) -> Option<usize> {
    TAGE_OSM.iter().position(|t| *t == s)
}

/// Days of a selector like "Mo-Fr,Su"; None if it uses anything else.
fn tage_lesen(sel: &str) -> Option<Vec<usize>> {
    let mut aus = Vec::new();
    for teil in sel.split(',') {
        let teil = teil.trim();
        if let Some((a, b)) = teil.split_once('-') {
            let (a, b) = (tag_index(a.trim())?, tag_index(b.trim())?);
            let mut i = a;
            loop {
                aus.push(i);
                if i == b {
                    break;
                }
                i = (i + 1) % 7;
            }
        } else {
            aus.push(tag_index(teil)?);
        }
    }
    Some(aus)
}

/// Evaluates the simple forms; None for anything it does not understand.
pub fn woche_lesen(roh: &str) -> Option<Woche> {
    let roh = roh.trim();
    if roh == "24/7" {
        return Some(vec![vec![(0, 1440)]; 7]);
    }
    let mut woche: Woche = vec![Vec::new(); 7];
    for regel in roh.replace("||", ";").split(';') {
        let regel = regel.trim();
        if regel.is_empty() {
            continue;
        }
        // "PH off" and the like: holidays are not known here, skip the rule
        if regel.starts_with("PH") || regel.starts_with("SH") {
            continue;
        }
        let (sel, rest) = match regel.find(|c: char| c.is_ascii_digit()) {
            Some(i) if i > 0 => (regel[..i].trim(), regel[i..].trim()),
            Some(_) => ("", regel),
            None => {
                // "Su off", "Mo-Fr closed"
                let mut t = regel.rsplitn(2, ' ');
                let wort = t.next().unwrap_or("");
                let sel = t.next().unwrap_or("");
                if wort == "off" || wort == "closed" {
                    for d in tage_lesen(sel)? {
                        woche[d].clear();
                    }
                    continue;
                }
                return None;
            }
        };
        let tage = if sel.is_empty() { (0..7).collect() } else { tage_lesen(sel.trim_end_matches(':'))? };
        let mut intervalle = Vec::new();
        for z in rest.split(',') {
            let z = z.trim();
            if z == "off" || z == "closed" {
                continue;
            }
            let (a, b) = z.split_once('-')?;
            let (a, mut b) = (zeit_lesen(a)?, zeit_lesen(b.trim_end_matches('+'))?);
            if b <= a {
                b += 1440; // past midnight
            }
            intervalle.push((a, b));
        }
        for d in tage {
            woche[d] = intervalle.clone();
        }
    }
    Some(woche)
}

fn hhmm(m: i32) -> String {
    let m = m.rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// (open now?, German status) at day `tag` (Mo = 0), `minute`.
pub fn status(w: &Woche, tag: usize, minute: i32) -> (Value, String) {
    // open from today's intervals or from yesterday's past midnight
    let gestern = (tag + 6) % 7;
    let mut bis: Option<i32> = None;
    for &(a, b) in &w[tag] {
        if minute >= a && minute < b {
            bis = Some(b);
        }
    }
    for &(a, b) in &w[gestern] {
        if b > 1440 && minute + 1440 >= a && minute + 1440 < b {
            bis = Some(b - 1440);
        }
    }
    if let Some(b) = bis {
        if w.iter().all(|d| d.iter().any(|&(a, e)| a == 0 && e >= 1440)) {
            return (json!(true), "Jetzt geöffnet, rund um die Uhr".into());
        }
        if b == 1440 {
            return (json!(true), "Jetzt geöffnet, bis Mitternacht".into());
        }
        return (json!(true), format!("Jetzt geöffnet, bis {}", hhmm(b)));
    }
    // next opening within a week
    for schritt in 0..8 {
        let d = (tag + schritt) % 7;
        let mut erste: Option<i32> = None;
        for &(a, _) in &w[d] {
            if (schritt > 0 || a > minute) && erste.map(|e| a < e).unwrap_or(true) {
                erste = Some(a);
            }
        }
        if let Some(a) = erste {
            let wann = match schritt {
                0 => format!("um {}", hhmm(a)),
                1 => format!("morgen {}", hhmm(a)),
                _ => format!("{} {}", TAGE_DE[d], hhmm(a)),
            };
            return (json!(false), format!("Geschlossen, öffnet {}", wann));
        }
    }
    (json!(false), "Geschlossen".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(roh: &str, tag: usize, h: i32, m: i32) -> String {
        status(&woche_lesen(roh).unwrap(), tag, h * 60 + m).1
    }

    #[test]
    fn einfache_zeiten() {
        let r = "Mo-Fr 08:00-18:00; Sa 09:00-13:00";
        assert_eq!(st(r, 0, 10, 0), "Jetzt geöffnet, bis 18:00");
        assert_eq!(st(r, 0, 19, 0), "Geschlossen, öffnet morgen 08:00");
        assert_eq!(st(r, 5, 14, 0), "Geschlossen, öffnet Mo 08:00");
        assert_eq!(st(r, 6, 7, 0), "Geschlossen, öffnet morgen 08:00");
        assert_eq!(st(r, 0, 7, 0), "Geschlossen, öffnet um 08:00");
    }

    #[test]
    fn mittagspause_und_nacht() {
        let r = "Mo-Sa 08:00-12:00,14:00-18:30; Su off";
        assert_eq!(st(r, 2, 13, 0), "Geschlossen, öffnet um 14:00");
        assert_eq!(st(r, 2, 15, 0), "Jetzt geöffnet, bis 18:30");
        let r = "Fr,Sa 20:00-03:00";
        assert_eq!(st(r, 5, 1, 0), "Jetzt geöffnet, bis 03:00"); // Saturday 1 am, from Friday
        assert_eq!(st("24/7", 3, 3, 0), "Jetzt geöffnet, rund um die Uhr");
    }

    #[test]
    fn spaetere_regel_gewinnt() {
        let r = "Mo-Su 10:00-22:00; We off";
        assert_eq!(st(r, 2, 12, 0), "Geschlossen, öffnet morgen 10:00");
        assert_eq!(st(r, 1, 12, 0), "Jetzt geöffnet, bis 22:00");
    }

    #[test]
    fn unbekanntes() {
        assert!(woche_lesen("Jan-Mar Mo-Fr 10:00-12:00").is_none());
        assert!(woche_lesen("Mo-Fr sunrise-sunset").is_none());
        assert_eq!(zeilen_de("Mo-Fr 08:00-18:00; Su off"), vec!["Mo–Fr 08:00–18:00", "So geschlossen"]);
    }
}
