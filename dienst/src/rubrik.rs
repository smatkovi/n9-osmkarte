//! Search by category: "Supermarkt", "Apotheke", "WC", ... picked from a
//! list or typed into the search field.
//!
//!   rubriken {}                       -> [{id, name, mehrzahl, gruppe, haupt}]
//!   (inside "suche") text "supermarkt offen" -> the nearest supermarkets
//!
//! A category is a set of OSM tags. The places come from Overpass around
//! the search point: first within 2 km, then 10 km, then 50 km until enough
//! are found, nearest first. Without network, or when every Overpass server
//! is busy, the places stored on the phone (map cache and offline areas)
//! are searched instead; those hold eating and drinking, shops,
//! accommodation and the useful things, not stations or doctors.

use crate::details;
use crate::netz::Netz;
use crate::poi;
use crate::route::luftlinie;
use serde_json::{json, Value};

pub struct Rubrik {
    pub id: &'static str,
    /// singular, as typed and shown on the button
    pub name: &'static str,
    /// plural, for "Supermärkte in der Nähe"
    pub mehrzahl: &'static str,
    /// colour group on the map (karte.js GRUPPEN)
    pub gruppe: &'static str,
    /// shown on the first page of buttons
    pub haupt: bool,
    /// (key, values); "" as the only value = any value
    pub tags: &'static [(&'static str, &'static [&'static str])],
    /// further words that mean this category (German, English, a little Swedish)
    pub woerter: &'static [&'static str],
}

const ALLE: &[&str] = &[""];

macro_rules! r {
    ($id:expr, $n:expr, $m:expr, $g:expr, $h:expr, [$($k:expr => [$($v:expr),*]),*], [$($w:expr),*]) => {
        Rubrik { id: $id, name: $n, mehrzahl: $m, gruppe: $g, haupt: $h,
                 tags: &[$(($k, &[$($v),*])),*], woerter: &[$($w),*] }
    };
}

pub static RUBRIKEN: &[Rubrik] = &[
    r!("supermarkt", "Supermarkt", "Supermärkte", "einkauf", true, ["shop" => ["supermarket"]],
       ["supermärkte", "lebensmittel", "einkaufen", "lebensmittelgeschäft", "supermarket", "grocery", "groceries", "livsmedel", "matbutik", "mataffär"]),
    r!("laden", "Laden", "Läden und Kioske", "einkauf", false, ["shop" => ["convenience", "kiosk"]],
       ["läden", "kiosk", "kioske", "trafik", "nahversorger", "greißler", "späti", "spätkauf", "convenience", "pressbyrån"]),
    r!("baeckerei", "Bäckerei", "Bäckereien", "einkauf", true, ["shop" => ["bakery", "pastry"]],
       ["bäcker", "bäckereien", "konditorei", "brot", "gebäck", "bakery", "bageri", "konditori"]),
    r!("restaurant", "Restaurant", "Restaurants", "essen", true, ["amenity" => ["restaurant"]],
       ["restaurants", "essen", "gasthaus", "gasthof", "wirtshaus", "speisen", "mittagessen", "abendessen", "food", "restaurang"]),
    r!("cafe", "Café", "Cafés", "essen", true, ["amenity" => ["cafe"]],
       ["cafés", "cafe", "cafes", "kaffee", "kaffeehaus", "coffee", "kafé", "fika"]),
    r!("imbiss", "Imbiss", "Imbisse", "essen", true, ["amenity" => ["fast_food"]],
       ["imbisse", "imbissstand", "fast food", "fastfood", "kebab", "döner", "burger", "würstelstand", "pizza", "snack", "gatukök"]),
    r!("bar", "Bar", "Bars und Pubs", "essen", true, ["amenity" => ["bar", "pub", "biergarten"]],
       ["bars", "pub", "pubs", "kneipe", "kneipen", "beisl", "beisel", "biergarten", "bier", "lokal", "lokale", "drinks"]),
    r!("eis", "Eis", "Eissalons", "essen", false, ["amenity" => ["ice_cream"]],
       ["eissalon", "eisdiele", "eiscafé", "gelato", "ice cream", "glass"]),
    r!("apotheke", "Apotheke", "Apotheken", "nuetzlich", true, ["amenity" => ["pharmacy"]],
       ["apotheken", "medikamente", "pharmacy", "chemist's", "apotek"]),
    r!("arzt", "Arzt", "Ärzte", "nuetzlich", false, ["amenity" => ["doctors", "clinic"]],
       ["ärzte", "ärztin", "doktor", "praxis", "arztpraxis", "doctor", "vårdcentral"]),
    r!("zahnarzt", "Zahnarzt", "Zahnärzte", "nuetzlich", false, ["amenity" => ["dentist"]],
       ["zahnärzte", "zahnärztin", "dentist", "tandläkare"]),
    r!("krankenhaus", "Krankenhaus", "Krankenhäuser", "nuetzlich", false, ["amenity" => ["hospital"]],
       ["krankenhäuser", "spital", "klinik", "klinikum", "notaufnahme", "hospital", "sjukhus"]),
    r!("bankomat", "Bankomat", "Bankomaten", "nuetzlich", true, ["amenity" => ["atm"]],
       ["bankomaten", "geldautomat", "geldautomaten", "atm", "bargeld", "geld abheben", "uttagsautomat", "bankomat"]),
    r!("bank", "Bank", "Banken", "nuetzlich", false, ["amenity" => ["bank"]],
       ["banken", "geldinstitut"]),
    r!("wc", "WC", "WCs", "nuetzlich", true, ["amenity" => ["toilets"]],
       ["toilette", "toiletten", "klo", "öffentliche toilette", "toilet", "toilets", "restroom", "toalett"]),
    r!("trinkwasser", "Trinkwasser", "Trinkwasserstellen", "nuetzlich", false, ["amenity" => ["drinking_water"]],
       ["wasser", "trinkbrunnen", "brunnen", "wasserstelle", "drinking water", "dricksvatten"]),
    r!("tankstelle", "Tankstelle", "Tankstellen", "nuetzlich", true, ["amenity" => ["fuel"]],
       ["tankstellen", "tanken", "benzin", "diesel", "sprit", "fuel", "gas station", "petrol", "bensinstation"]),
    r!("ladestation", "Ladestation", "Ladestationen", "nuetzlich", false, ["amenity" => ["charging_station"]],
       ["ladestationen", "e-tankstelle", "elektroauto", "e-auto", "laden auto", "charging station", "laddstation"]),
    r!("post", "Post", "Postfilialen", "nuetzlich", true, ["amenity" => ["post_office"]],
       ["postamt", "postfiliale", "postpartner", "post office", "paket"]),
    r!("briefkasten", "Briefkasten", "Briefkästen", "nuetzlich", false, ["amenity" => ["post_box"]],
       ["briefkästen", "postkasten", "mailbox", "brevlåda"]),
    r!("unterkunft", "Unterkunft", "Unterkünfte", "unterkunft", true,
       ["tourism" => ["hotel", "hostel", "guest_house", "motel", "apartment"]],
       ["unterkünfte", "hotel", "hotels", "hostel", "hostels", "pension", "jugendherberge", "übernachtung", "zimmer", "schlafen", "b&b", "vandrarhem"]),
    r!("camping", "Campingplatz", "Campingplätze", "unterkunft", false, ["tourism" => ["camp_site", "caravan_site"]],
       ["camping", "campingplätze", "zeltplatz", "zelten", "wohnmobil", "stellplatz", "campsite", "campingplats"]),
    r!("huette", "Hütte", "Hütten", "unterkunft", false, ["tourism" => ["alpine_hut", "wilderness_hut"]],
       ["hütten", "berghütte", "schutzhütte", "alpenvereinshütte", "biwak", "hut", "stuga", "fjällstuga"]),
    r!("museum", "Museum", "Museen", "sehenswert", true, ["tourism" => ["museum"]],
       ["museen", "ausstellung", "galerie", "museet"]),
    r!("sehenswuerdigkeit", "Sehenswürdigkeit", "Sehenswürdigkeiten", "sehenswert", true,
       ["tourism" => ["attraction"], "historic" => ["castle", "monument", "ruins"]],
       ["sehenswürdigkeiten", "attraktion", "sightseeing", "burg", "schloss", "ruine", "denkmal", "attraction", "sevärdhet"]),
    r!("aussicht", "Aussichtspunkt", "Aussichtspunkte", "sehenswert", false, ["tourism" => ["viewpoint"]],
       ["aussicht", "aussichtspunkte", "ausblick", "viewpoint", "utsiktspunkt"]),
    r!("bahnhof", "Bahnhof", "Bahnhöfe", "verkehr", true, ["railway" => ["station", "halt"]],
       ["bahnhöfe", "zug", "bahn", "station", "train station", "järnvägsstation", "tågstation"]),
    r!("haltestelle", "Haltestelle", "Haltestellen", "verkehr", true,
       ["highway" => ["bus_stop"], "railway" => ["tram_stop"]],
       ["haltestellen", "bushaltestelle", "bus", "straßenbahn", "bim", "tram", "bus stop", "busshållplats", "hållplats"]),
    r!("parkplatz", "Parkplatz", "Parkplätze", "verkehr", false, ["amenity" => ["parking"]],
       ["parkplätze", "parken", "parkhaus", "garage", "parking", "parkering"]),
    r!("fahrrad", "Fahrrad", "Fahrradgeschäfte und -verleih", "verkehr", false,
       ["shop" => ["bicycle"], "amenity" => ["bicycle_rental"]],
       ["rad", "fahrräder", "radgeschäft", "fahrradgeschäft", "fahrradwerkstatt", "fahrradverleih", "radverleih", "citybike", "bike", "bicycle", "cykel"]),
    r!("drogerie", "Drogerie", "Drogerien", "einkauf", false, ["shop" => ["chemist"]],
       ["drogerien", "drogeriemarkt", "dm", "bipa", "müller", "rossmann", "kosmetik"]),
    r!("alkohol", "Alkohol", "Spirituosen und Wein", "einkauf", false, ["shop" => ["alcohol", "wine", "beverages"]],
       ["spirituosen", "wein", "weinhandlung", "getränke", "getränkemarkt", "systembolaget", "vinmonopolet", "liquor"]),
    r!("kleidung", "Kleidung", "Bekleidungsgeschäfte", "einkauf", false, ["shop" => ["clothes", "shoes"]],
       ["gewand", "mode", "bekleidung", "schuhe", "schuhgeschäft", "clothes", "kläder"]),
    r!("sport", "Sport und Outdoor", "Sport- und Outdoorgeschäfte", "einkauf", false, ["shop" => ["sports", "outdoor"]],
       ["sportgeschäft", "outdoor", "outdoorgeschäft", "bergsport", "sport"]),
    r!("elektronik", "Elektronik", "Elektronikgeschäfte", "einkauf", false,
       ["shop" => ["electronics", "mobile_phone", "computer"]],
       ["elektronikgeschäft", "handy", "handygeschäft", "handyshop", "computer", "elektro", "electronics"]),
    r!("baumarkt", "Baumarkt", "Baumärkte", "einkauf", false, ["shop" => ["doityourself", "hardware"]],
       ["baumärkte", "eisenwaren", "werkzeug", "hardware", "järnhandel"]),
    r!("buecher", "Buchhandlung", "Buchhandlungen", "einkauf", false, ["shop" => ["books"]],
       ["bücher", "buchhandlungen", "buchgeschäft", "books", "bokhandel"]),
    r!("friseur", "Friseur", "Friseure", "einkauf", false, ["shop" => ["hairdresser"]],
       ["friseure", "frisör", "frisöre", "haarschnitt", "hairdresser", "barber", "frisör"]),
    r!("waschsalon", "Waschsalon", "Waschsalons", "nuetzlich", false, ["shop" => ["laundry", "dry_cleaning"]],
       ["waschsalons", "wäscherei", "putzerei", "laundry", "tvättomat"]),
    r!("einkaufszentrum", "Einkaufszentrum", "Einkaufszentren", "einkauf", false, ["shop" => ["mall", "department_store"]],
       ["einkaufszentren", "kaufhaus", "warenhaus", "mall", "shopping", "köpcentrum"]),
    r!("polizei", "Polizei", "Polizeistationen", "nuetzlich", false, ["amenity" => ["police"]],
       ["polizeistation", "polizeiinspektion", "police", "polis"]),
    r!("kino", "Kino", "Kinos", "sehenswert", false, ["amenity" => ["cinema"]],
       ["kinos", "film", "cinema"]),
    r!("theater", "Theater", "Theater", "sehenswert", false, ["amenity" => ["theatre"]],
       ["oper", "bühne", "theatre", "teater"]),
    r!("bibliothek", "Bibliothek", "Bibliotheken", "nuetzlich", false, ["amenity" => ["library"]],
       ["bibliotheken", "bücherei", "library", "bibliotek"]),
    r!("kirche", "Kirche", "Kirchen und Gotteshäuser", "sehenswert", false, ["amenity" => ["place_of_worship"]],
       ["kirchen", "gotteshaus", "dom", "kapelle", "moschee", "synagoge", "tempel", "church", "kyrka"]),
    r!("spielplatz", "Spielplatz", "Spielplätze", "sehenswert", false, ["leisure" => ["playground"]],
       ["spielplätze", "kinderspielplatz", "playground", "lekplats"]),
    r!("schwimmbad", "Schwimmbad", "Bäder", "sehenswert", false,
       ["amenity" => ["public_bath"], "leisure" => ["water_park"], "sport" => ["swimming"]],
       ["bad", "bäder", "hallenbad", "freibad", "baden", "schwimmen", "therme", "swimming pool", "badhus", "simhall"]),
    r!("sauna", "Sauna", "Saunen", "sehenswert", false, ["leisure" => ["sauna"], "amenity" => ["sauna"]],
       ["saunen", "bastu"]),
];

/// Lower case, umlauts and accents folded, so "Baeckerei", "Backerei" and
/// "Bäckerei" are the same word.
pub fn falten(s: &str) -> String {
    let mut t = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        match c {
            'ä' | 'á' | 'à' | 'â' | 'å' => t.push('a'),
            'ö' | 'ó' | 'ò' | 'ô' | 'ø' => t.push('o'),
            'ü' | 'ú' | 'ù' | 'û' => t.push('u'),
            'é' | 'è' | 'ê' | 'ë' => t.push('e'),
            'í' | 'ì' | 'î' => t.push('i'),
            'ß' => t.push_str("ss"),
            '-' | '_' | '.' | ',' => t.push(' '),
            c => t.push(c),
        }
    }
    let t = t.replace("ae", "a").replace("oe", "o").replace("ue", "u");
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Words around a category that do not change it ("in der Nähe")
const FUELL: &[&str] = &[
    "in meiner nahe", "in der nahe", "in der umgebung", "near me", "nearby", "nahe", "nachste",
    "nachster", "nachstes", "nachstgelegene", "hier", "um die ecke", "next", "closest",
];
const OFFEN: &[&str] = &["jetzt offen", "jetzt geoffnet", "geoffnet", "offen", "open now", "open", "oppet"];

pub struct Treffer {
    pub rubrik: &'static Rubrik,
    pub nur_offen: bool,
    /// the whole text was a word of the category, not only its beginning
    pub genau: bool,
}

/// Does the search text ask for a category?
pub fn erkennen(text: &str) -> Option<Treffer> {
    let mut t = format!(" {} ", falten(text));
    let mut nur_offen = false;
    for o in OFFEN {
        let w = format!(" {} ", o);
        if t.contains(&w) {
            nur_offen = true;
            t = t.replace(&w, " ");
        }
    }
    for f in FUELL {
        t = t.replace(&format!(" {} ", f), " ");
    }
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() < 2 {
        return None;
    }
    // a whole word first; then the beginning of one ("superm"), from four letters
    let mut anfang: Option<(&'static Rubrik, usize)> = None;
    for r in RUBRIKEN {
        let woerter = std::iter::once(r.name).chain(std::iter::once(r.mehrzahl)).chain(r.woerter.iter().cloned());
        for w in woerter {
            let w = falten(w);
            if w == t {
                return Some(Treffer { rubrik: r, nur_offen, genau: true });
            }
            if t.chars().count() >= 4 && w.starts_with(&t) && anfang.map(|(_, l)| w.len() < l).unwrap_or(true) {
                anfang = Some((r, w.len()));
            }
        }
    }
    anfang.map(|(r, _)| Treffer { rubrik: r, nur_offen, genau: false })
}

pub fn passt(r: &Rubrik, tags: &Value) -> bool {
    r.tags.iter().any(|(k, werte)| match tags.get(*k).and_then(|x| x.as_str()) {
        Some(v) => werte == &ALLE || werte.contains(&v),
        None => false,
    })
}

fn abfrage(r: &Rubrik, lat: f64, lon: f64, radius: f64) -> String {
    let um = format!("(around:{:.0},{:.5},{:.5})", radius, lat, lon);
    let mut teile = String::new();
    for (k, werte) in r.tags {
        if werte == &ALLE {
            teile += &format!("nwr[\"{}\"]{};", k, um);
        } else {
            teile += &format!("nwr[\"{}\"~\"^({})$\"]{};", k, werte.join("|"), um);
        }
    }
    format!("[out:json][timeout:25];({});out center tags 300;", teile)
}

pub fn liste() -> Value {
    Value::Array(
        RUBRIKEN
            .iter()
            .map(|r| json!({ "id": r.id, "name": r.name, "mehrzahl": r.mehrzahl, "gruppe": r.gruppe, "haupt": r.haupt }))
            .collect(),
    )
}

fn text<'a>(tags: &'a Value, k: &str) -> &'a str {
    tags.get(k).and_then(|x| x.as_str()).unwrap_or("")
}

/// One place for the result list
fn eintrag(r: &Rubrik, e: &Value, von: (f64, f64), tag: usize, minute: i32) -> Option<(f64, Value, String, Value)> {
    let tags = e.get("tags").cloned().unwrap_or(json!({}));
    if !passt(r, &tags) {
        return None;
    }
    // private pools, toilets and parking are no use
    if matches!(text(&tags, "access"), "private" | "no" | "customers") && r.id != "supermarkt" {
        return None;
    }
    if r.id == "schwimmbad" && text(&tags, "sport") == "swimming" && text(&tags, "leisure") == "swimming_pool" {
        return None;
    }
    let (lat, lon) = poi::lage(e)?;
    let osm = poi::osm_id(e)?;
    let mut art = poi::art(&tags);
    if art.is_empty() {
        art = r.name.to_string();
    }
    let mut name = text(&tags, "name").to_string();
    if name.is_empty() {
        name = [text(&tags, "brand"), text(&tags, "operator"), text(&tags, "ref")]
            .iter()
            .find(|x| !x.is_empty())
            .map(|x| x.to_string())
            .unwrap_or_else(|| art.clone());
    }
    let strasse = match (text(&tags, "addr:street"), text(&tags, "addr:housenumber")) {
        ("", _) => text(&tags, "addr:place").to_string(),
        (s, "") => s.to_string(),
        (s, n) => format!("{} {}", s, n),
    };
    let zusatz = [strasse, text(&tags, "addr:city").to_string()]
        .iter()
        .filter(|x| !x.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let (offen, _) = details::oeffnung(text(&tags, "opening_hours"), tag, minute);
    let abstand = luftlinie(von, (lat, lon));
    let o = json!({
        "name": name, "zusatz": zusatz, "art": art,
        "lat": (lat * 1e6).round() / 1e6, "lon": (lon * 1e6).round() / 1e6,
        "osm": osm, "offen": offen, "gruppe": r.gruppe, "rubrik": r.mehrzahl,
    });
    let id = osm_of(&o);
    Some((abstand, o, id, tags))
}

fn osm_of(o: &Value) -> String {
    o.get("osm").and_then(|x| x.as_str()).unwrap_or("").to_string()
}

type Ort = (f64, Value, String, Value);

/// Overpass around the point, 2 km, then 10 km, then 50 km until enough.
fn overpass(netz: &Netz, r: &'static Rubrik, nur_offen: bool, von: (f64, f64), wahl: &str, tag: usize, minute: i32)
    -> Result<Vec<Ort>, String> {
    let mut gefunden = Vec::new();
    for radius in [2000.0, 10_000.0, 50_000.0] {
        let roh = poi::holen(netz, &abfrage(r, von.0, von.1, radius), wahl)?;
        let d: Value = serde_json::from_str(&roh).unwrap_or(Value::Null);
        gefunden = d
            .get("elements")
            .and_then(|x| x.as_array())
            .into_iter()
            .flatten()
            .filter_map(|e| eintrag(r, e, von, tag, minute))
            .collect();
        let offene = gefunden.iter().filter(|g: &&Ort| g.1["offen"] == json!(true)).count();
        if if nur_offen { offene >= 3 } else { gefunden.len() >= 8 || (radius >= 10_000.0 && gefunden.len() >= 3) } {
            break;
        }
    }
    Ok(gefunden)
}

/// Photon's category filter: quick and seldom busy, but without opening
/// hours. 3 km around the point, then 30 km.
fn photon(netz: &Netz, r: &'static Rubrik, von: (f64, f64)) -> Result<Vec<Ort>, String> {
    // several categories: one parameter, comma separated (repeated ones are ANDed)
    let mut teile = Vec::new();
    for (k, werte) in r.tags {
        for v in werte.iter() {
            teile.push(format!("osm.{}.{}", k, v));
        }
    }
    let inc = format!("&include={}", teile.join(","));
    let mut gefunden = Vec::new();
    for radius in [3000.0, 30_000.0, 120_000.0] {
        let dlat = radius / 110_540.0;
        let dlon = radius / (111_320.0 * von.0.to_radians().cos().max(0.05));
        let url = format!(
            "https://photon.komoot.io/api/?lang=de&limit=50&lat={:.5}&lon={:.5}&bbox={:.5},{:.5},{:.5},{:.5}{}",
            von.0, von.1, von.1 - dlon, von.0 - dlat, von.1 + dlon, von.0 + dlat, inc
        );
        let a = netz.senden("GET", &url, &[], crate::netz::Rumpf::Keiner, false)?;
        if a.status != 200 {
            return Err(format!("Suche: Server antwortet mit {}", a.status));
        }
        let d = a.json()?;
        gefunden.clear();
        for f in d.get("features").and_then(|x| x.as_array()).into_iter().flatten() {
            let c = match f.pointer("/geometry/coordinates").and_then(|x| x.as_array()) {
                Some(c) if c.len() >= 2 => (c[1].as_f64().unwrap_or(0.0), c[0].as_f64().unwrap_or(0.0)),
                _ => continue,
            };
            let p = f.get("properties").cloned().unwrap_or(json!({}));
            let osm = crate::suche::photon_osm(&p);
            if osm.is_empty() {
                continue;
            }
            let (mut name, _, _) = crate::suche::photon_ort(&p);
            // street and town are enough in a list of nearby places
            let strasse = match (text(&p, "street"), text(&p, "housenumber")) {
                (s, "") => s.to_string(),
                (s, n) => format!("{} {}", s, n),
            };
            let ort = ["city", "town", "village", "district"].iter().map(|k| text(&p, k)).find(|x| !x.is_empty()).unwrap_or("");
            let zusatz = [strasse.as_str(), ort].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(", ");
            let mut tags = json!({});
            tags[text(&p, "osm_key")] = json!(text(&p, "osm_value"));
            let mut art = poi::art(&tags);
            if art.is_empty() {
                art = r.name.to_string();
            }
            if name.is_empty() {
                name = art.clone();
            }
            let o = json!({
                "name": name, "zusatz": zusatz, "art": art, "lat": c.0, "lon": c.1,
                "osm": osm, "offen": Value::Null, "gruppe": r.gruppe, "rubrik": r.mehrzahl,
            });
            gefunden.push((luftlinie(von, c), o, osm, Value::Null));
        }
        if gefunden.len() >= 5 {
            break;
        }
    }
    Ok(gefunden)
}

/// The nearest places of a category. Err when nothing could be asked or read.
pub fn suchen(netz: &std::sync::Arc<Netz>, ablage: &poi::Ablage, t: &Treffer, w: &Value) -> Result<Vec<Value>, String> {
    let r = t.rubrik;
    let von = match (w.get("lat").and_then(|x| x.as_f64()), w.get("lon").and_then(|x| x.as_f64())) {
        (Some(a), Some(o)) => (a, o),
        _ => return Err("Für die Suche nach Rubriken fehlt der Standort".into()),
    };
    let tag_js = w.get("wochentag").and_then(|x| x.as_i64()).unwrap_or(1);
    let tag = ((tag_js + 6) % 7) as usize;
    let minute = w.get("minute").and_then(|x| x.as_i64()).unwrap_or(720) as i32;
    let wahl = w.get("server").and_then(|x| x.as_str()).unwrap_or("auto").to_string();

    let mut gefunden: Vec<Ort> = Vec::new();
    let mut fehler = String::new();
    let mut quelle = "overpass";
    if !netz.eben_offline() && !t.genau {
        // only the beginning of a word, typed just now: Photon alone, so
        // half words do not take Overpass's two slots per address
        match photon(netz, r, von) {
            Ok(l) => { gefunden = l; quelle = "photon"; }
            Err(e) => { fehler = e; quelle = ""; }
        }
    } else if !netz.eben_offline() {
        // both at once; Overpass (with opening hours) when it answers in time
        let (tx, rx) = std::sync::mpsc::channel();
        let (n1, n2, tx2, nur_offen) = (netz.clone(), netz.clone(), tx.clone(), t.nur_offen);
        std::thread::spawn(move || {
            let _ = tx.send(("overpass", overpass(&n1, r, nur_offen, von, &wahl, tag, minute)));
        });
        std::thread::spawn(move || {
            let _ = tx2.send(("photon", photon(&n2, r, von)));
        });
        let ende = std::time::Instant::now() + std::time::Duration::from_secs(6);
        let mut ersatz: Option<Vec<Ort>> = None;
        let mut offen_fragen = 2;
        while offen_fragen > 0 {
            let warte = ende.saturating_duration_since(std::time::Instant::now());
            // past the deadline: take Photon's list as soon as it is there
            let antwort = if warte.is_zero() {
                if ersatz.is_some() { break; }
                rx.recv_timeout(std::time::Duration::from_secs(20))
            } else {
                rx.recv_timeout(warte)
            };
            match antwort {
                Ok(("overpass", Ok(l))) => { gefunden = l; ersatz = None; break; }
                Ok(("overpass", Err(e))) => { fehler = e; offen_fragen -= 1; if ersatz.is_some() { break; } }
                Ok((_, Ok(l))) => { ersatz = Some(l); offen_fragen -= 1; }
                Ok((_, Err(e))) => { if fehler.is_empty() { fehler = e; } offen_fragen -= 1; }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if ersatz.is_some() => break,
                // nothing yet at the deadline: wait on for whichever comes
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !warte.is_zero() => {}
                Err(_) => break,
            }
        }
        if let Some(l) = ersatz {
            crate::protokoll(&format!("rubrik: Overpass zu langsam oder belegt ({}), nehme Photon", fehler));
            gefunden = l;
            quelle = "photon";
        } else if gefunden.is_empty() && !fehler.is_empty() {
            quelle = "";
        }
    } else {
        quelle = "";
    }
    if quelle.is_empty() {
        // the places stored on the phone, 15 km around
        gefunden = ablage
            .gespeicherte(von.0, von.1, 15_000.0)
            .iter()
            .filter_map(|e| eintrag(r, e, von, tag, minute))
            .collect();
        if gefunden.is_empty() {
            return Err(if fehler.is_empty() || fehler == "Kein Netz" {
                format!("Kein Netz – keine {} auf dem Telefon gespeichert", r.mehrzahl)
            } else {
                fehler
            });
        }
    }
    gefunden.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut gesehen = std::collections::HashSet::new();
    gefunden.retain(|g| gesehen.insert(g.2.clone()));
    // Photon knows no opening hours: a place stored on the phone may
    let mut merken = ablage.tags.lock().unwrap_or_else(|e| e.into_inner());
    if quelle == "photon" {
        for g in gefunden.iter_mut() {
            if let Some(tags) = merken.get(&g.2) {
                let roh = tags.get("opening_hours").and_then(|x| x.as_str()).unwrap_or("");
                g.1["offen"] = details::oeffnung(roh, tag, minute).0;
            }
        }
    }
    if t.nur_offen && quelle != "photon" {
        gefunden.retain(|g| g.1["offen"] == json!(true));
    }
    gefunden.truncate(60);
    let mut aus = Vec::new();
    for (_, mut o, osm, tags) in gefunden {
        match quelle {
            "" => o["gespeichert"] = json!(true),
            "photon" => o["ohne_zeiten"] = json!(true),
            _ => {}
        }
        if !tags.is_null() {
            merken.insert(osm, tags);
        }
        aus.push(o);
    }
    Ok(aus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erkennt() {
        let t = erkennen("Supermarkt").unwrap();
        assert_eq!(t.rubrik.id, "supermarkt");
        assert!(t.genau && !t.nur_offen);
        let t = erkennen("supermärkte in der Nähe").unwrap();
        assert_eq!(t.rubrik.id, "supermarkt");
        let t = erkennen("Apotheke offen").unwrap();
        assert_eq!(t.rubrik.id, "apotheke");
        assert!(t.nur_offen);
        assert_eq!(erkennen("Baeckerei").unwrap().rubrik.id, "baeckerei");
        assert_eq!(erkennen("klo").unwrap().rubrik.id, "wc");
        assert_eq!(erkennen("geldautomat").unwrap().rubrik.id, "bankomat");
        assert_eq!(erkennen("bank").unwrap().rubrik.id, "bank");
        assert_eq!(erkennen("bar").unwrap().rubrik.id, "bar");
        let t = erkennen("superm").unwrap();
        assert_eq!(t.rubrik.id, "supermarkt");
        assert!(!t.genau);
        assert!(erkennen("Mariahilfer Straße").is_none());
        assert!(erkennen("Bahnhofstraße 3").is_none());
        assert!(erkennen("Wien").is_none());
        assert!(erkennen("offen").is_none());
    }

    #[test]
    fn woerter_eindeutig() {
        // a word in two categories would make the second unreachable
        let mut alle = std::collections::HashMap::new();
        for r in RUBRIKEN {
            for w in std::iter::once(r.name).chain(std::iter::once(r.mehrzahl)).chain(r.woerter.iter().cloned()) {
                if let Some(alt) = alle.insert(falten(w), r.id) {
                    assert_eq!(alt, r.id, "\"{}\" in {} und {}", w, alt, r.id);
                }
            }
        }
    }

    #[test]
    fn tags_und_abfrage() {
        let r = RUBRIKEN.iter().find(|r| r.id == "haltestelle").unwrap();
        assert!(passt(r, &json!({"highway":"bus_stop"})));
        assert!(passt(r, &json!({"railway":"tram_stop"})));
        assert!(!passt(r, &json!({"railway":"station"})));
        let q = abfrage(r, 48.2, 16.37, 2000.0);
        assert!(q.contains("nwr[\"highway\"~\"^(bus_stop)$\"](around:2000,48.20000,16.37000);"));
    }
}
