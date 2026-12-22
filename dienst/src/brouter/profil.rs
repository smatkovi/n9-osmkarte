//! BRouter's profile language (.brf) and the tag tables (lookups.dat).
//! A port of btools.expressions (BRouter, MIT licence, (c) BRouter
//! contributors): the same parsing, the same evaluation in f32, so the
//! public profiles (trekking, hiking-mountain, ...) work unchanged.

use std::collections::HashMap;

/// The tag table of one context (way or node): names and their values.
pub struct Lookups {
    pub namen: Vec<String>,
    nummern: HashMap<String, usize>,
    /// per name: values, index 0 = "", 1 = "unknown", then the file's order
    pub werte: Vec<Vec<String>>,
}

impl Lookups {
    fn neu(fest: &str) -> Lookups {
        let mut l = Lookups { namen: Vec::new(), nummern: HashMap::new(), werte: Vec::new() };
        l.wert_dazu(fest, "yes");
        l
    }
    fn wert_dazu(&mut self, name: &str, wert: &str) {
        let n = match self.nummern.get(name) {
            Some(&n) => n,
            None => {
                let n = self.namen.len();
                self.nummern.insert(name.to_string(), n);
                self.namen.push(name.to_string());
                self.werte.push(vec![String::new(), "unknown".to_string()]);
                n
            }
        };
        if !self.werte[n].iter().any(|w| w == wert) && self.werte[n].len() < 500 {
            self.werte[n].push(wert.to_string());
        }
    }
    pub fn nummer(&self, name: &str) -> Option<usize> {
        self.nummern.get(name).copied()
    }
    pub fn wert_idx(&self, n: usize, wert: &str) -> Option<usize> {
        self.werte[n].iter().position(|w| w == wert)
    }

    /// A description bitmap -> value index per tag name (BExpressionContext.decode)
    pub fn entpacken(&self, ab: &[u8], umgekehrt: bool, ld: &mut Vec<u32>) {
        ld.clear();
        ld.resize(self.namen.len(), 0);
        ld[0] = if umgekehrt { 2 } else { 0 };
        let mut b = super::bits::Bits::neu(ab);
        let mut inum = 1usize;
        loop {
            let delta = b.var() as usize;
            if delta == 0 || inum + delta > ld.len() {
                break;
            }
            inum += delta - 1;
            let dd = b.var();
            let mut d = if dd == 7 { 1 } else if dd < 7 { dd + 2 } else { dd + 1 };
            if d as usize >= self.werte[inum].len() && d < 1000 {
                d = 1;
            }
            ld[inum] = d;
            inum += 1;
        }
    }

    /// "highway=residential surface=asphalt" for debugging
    #[allow(dead_code)]
    pub fn text(&self, ld: &[u32]) -> String {
        let mut aus = Vec::new();
        for (i, &v) in ld.iter().enumerate() {
            if v > 0 {
                let w = if v >= 1000 { format!("{}", (v - 1000) as f32 / 100.0) } else { self.werte[i].get(v as usize).cloned().unwrap_or_default() };
                aus.push(format!("{}={}", self.namen[i], w));
            }
        }
        aus.join(" ")
    }
}

pub struct Tabellen {
    pub weg: Lookups,
    pub knoten: Lookups,
    pub version: u16,
}

pub fn lookups_lesen(text: &str) -> Result<Tabellen, String> {
    let mut weg = Lookups::neu("reversedirection");
    let mut knoten = Lookups::neu("nodeaccessgranted");
    let mut version = 0u16;
    let mut ziel: Option<&mut Lookups> = None;
    for zeile in text.lines() {
        let zeile = zeile.trim();
        if zeile.is_empty() || zeile.starts_with('#') {
            continue;
        }
        if let Some(k) = zeile.strip_prefix("---context:") {
            ziel = match k.trim() {
                "way" => Some(&mut weg),
                "node" => Some(&mut knoten),
                _ => None,
            };
            continue;
        }
        if let Some(v) = zeile.strip_prefix("---lookupversion:") {
            version = v.trim().parse().unwrap_or(0);
            continue;
        }
        if zeile.starts_with("---") {
            continue;
        }
        if let Some(l) = ziel.as_deref_mut() {
            let mut t = zeile.split_whitespace();
            let (name, wert) = match (t.next(), t.next()) {
                (Some(n), Some(w)) => (n, w),
                _ => continue,
            };
            let name = name.split(';').next().unwrap_or(name);
            if name == "reversedirection" || name == "nodeaccessgranted" {
                continue;
            }
            l.wert_dazu(name, wert);
        }
    }
    if weg.namen.len() < 10 || knoten.namen.len() < 2 {
        return Err("lookups.dat unvollständig".into());
    }
    Ok(Tabellen { weg, knoten, version })
}

// ------------------------------------------------------------ expressions

#[derive(Debug, Clone)]
enum Ausdruck {
    Zahl(f32),
    Var(usize),
    Fremd(usize),
    Wert(usize),
    Lookup(usize, Vec<u32>),
    Nicht(Box<Ausdruck>),
    Zwei(u8, Box<Ausdruck>, Box<Ausdruck>),
    Wenn(Box<Ausdruck>, Box<Ausdruck>, Box<Ausdruck>),
}

const OR: u8 = 0;
const AND: u8 = 1;
const ADD: u8 = 2;
const MUL: u8 = 3;
const DIV: u8 = 4;
const MAX: u8 = 5;
const EQ: u8 = 6;
const GT: u8 = 7;
const MIN: u8 = 8;
const SUB: u8 = 9;
const LT: u8 = 10;
const XOR: u8 = 11;

struct Zuweisung {
    var: usize,
    wert: Ausdruck,
}

/// One context of a profile (way or node), with the global part before it.
pub struct Kontext {
    var_namen: HashMap<String, usize>,
    werte: Vec<f32>,
    global: Vec<Zuweisung>,
    regeln: Vec<Zuweisung>,
    eingebaut: Vec<Option<usize>>,
    fremd_namen: Vec<String>,
    /// tag index -> used by the rules (else it cannot change the result)
    pub benutzt: Vec<bool>,
}

struct Leser<'a> {
    toks: Vec<&'a str>,
    pos: usize,
}

impl<'a> Leser<'a> {
    /// the tokens of one context section ("global", "way", "node")
    fn neu(text: &'a str, kontext: &str) -> Leser<'a> {
        let mut toks = Vec::new();
        let mut drin = false;
        for zeile in text.lines() {
            for wort in zeile.split_whitespace() {
                if wort.starts_with('#') {
                    break; // the rest of the line is a comment
                }
                if let Some(k) = wort.strip_prefix("---context:") {
                    drin = k == kontext;
                    continue;
                }
                if wort.starts_with("---model:") {
                    continue;
                }
                if drin {
                    toks.push(wort);
                }
            }
        }
        Leser { toks, pos: 0 }
    }
    fn naechstes(&mut self) -> Option<&'a str> {
        let t = self.toks.get(self.pos).copied();
        self.pos += 1;
        t
    }
}

impl Kontext {
    pub fn neu(text: &str, kontext: &str, lookups: &Lookups, eingebaute: &[&str], fremd: Option<&Kontext>) -> Result<Kontext, String> {
        let mut k = Kontext {
            var_namen: HashMap::new(), werte: Vec::new(), global: Vec::new(), regeln: Vec::new(),
            eingebaut: Vec::new(), fremd_namen: Vec::new(), benutzt: vec![false; lookups.namen.len()],
        };
        let mut l = Leser::neu(text, "global");
        while let Some(z) = k.zuweisung(&mut l, lookups, fremd)? {
            k.global.push(z);
        }
        let mut l = Leser::neu(text, kontext);
        while let Some(z) = k.zuweisung(&mut l, lookups, fremd)? {
            k.regeln.push(z);
        }
        if k.regeln.is_empty() {
            return Err(format!("Profil ohne Regeln für {}", kontext));
        }
        k.werte = vec![0.0; k.var_namen.len()];
        // the global part once; its values stay
        let leer: Vec<u32> = vec![0; lookups.namen.len()];
        for z in &k.global {
            let v = Kontext::rechnen(&z.wert, &k.werte, &leer, lookups, None);
            k.werte[z.var] = v;
        }
        k.eingebaut = eingebaute.iter().map(|n| k.var_namen.get(*n).copied()).collect();
        Ok(k)
    }

    fn var_idx(&mut self, name: &str) -> usize {
        if let Some(&i) = self.var_namen.get(name) {
            return i;
        }
        let i = self.var_namen.len();
        self.var_namen.insert(name.to_string(), i);
        i
    }

    fn zuweisung(&mut self, l: &mut Leser, lookups: &Lookups, fremd: Option<&Kontext>) -> Result<Option<Zuweisung>, String> {
        let mut t = match l.naechstes() {
            None => return Ok(None),
            Some(t) => t,
        };
        let klammer = t == "(";
        if klammer {
            t = l.naechstes().ok_or("Profil endet mitten im Ausdruck")?;
        }
        if t != "assign" {
            return Err(format!("Profil: „{}“ statt assign", t));
        }
        let name = l.naechstes().ok_or("Profil endet nach assign")?;
        let var = self.var_idx(name);
        let wert = self.ausdruck(l, lookups, fremd, Some("="))?;
        if klammer && l.naechstes() != Some(")") {
            return Err("Profil: ) fehlt".into());
        }
        Ok(Some(Zuweisung { var, wert }))
    }

    fn ausdruck(&mut self, l: &mut Leser, lookups: &Lookups, fremd: Option<&Kontext>, optional: Option<&str>) -> Result<Ausdruck, String> {
        let mut op = l.naechstes().ok_or("Profil endet mitten im Ausdruck")?;
        if optional == Some(op) {
            op = l.naechstes().ok_or("Profil endet mitten im Ausdruck")?;
        }
        let klammer = op == "(";
        if klammer {
            op = l.naechstes().ok_or("Profil endet mitten im Ausdruck")?;
        }
        let zwei = match op {
            "or" => Some(OR), "and" => Some(AND), "multiply" => Some(MUL), "divide" => Some(DIV),
            "add" => Some(ADD), "max" => Some(MAX), "min" => Some(MIN), "equal" => Some(EQ),
            "greater" => Some(GT), "sub" => Some(SUB), "lesser" => Some(LT), "xor" => Some(XOR),
            _ => None,
        };
        let e = if op == "switch" || op == "if" {
            let a = self.ausdruck(l, lookups, fremd, None)?;
            if op == "if" && l.naechstes() != Some("then") {
                return Err("Profil: then fehlt".into());
            }
            let b = self.ausdruck(l, lookups, fremd, None)?;
            if op == "if" && l.naechstes() != Some("else") {
                return Err("Profil: else fehlt".into());
            }
            let c = self.ausdruck(l, lookups, fremd, None)?;
            match a {
                Ausdruck::Zahl(x) => if x != 0.0 { b } else { c },
                _ => Ausdruck::Wenn(Box::new(a), Box::new(b), Box::new(c)),
            }
        } else if let Some(art) = zwei {
            let a = self.ausdruck(l, lookups, fremd, None)?;
            let b = self.ausdruck(l, lookups, fremd, None)?;
            if let (Ausdruck::Zahl(x), Ausdruck::Zahl(y)) = (&a, &b) {
                Ausdruck::Zahl(zwei_rechnen(art, *x, *y))
            } else {
                Ausdruck::Zwei(art, Box::new(a), Box::new(b))
            }
        } else if op == "not" {
            let a = self.ausdruck(l, lookups, fremd, None)?;
            match a {
                Ausdruck::Zahl(x) => Ausdruck::Zahl(if x == 0.0 { 1.0 } else { 0.0 }),
                _ => Ausdruck::Nicht(Box::new(a)),
            }
        } else if let Some(i) = op.find('=') {
            let (name, werte) = (&op[..i], &op[i + 1..]);
            let n = lookups.nummer(name).ok_or_else(|| format!("Profil: unbekannter Schlüssel {}", name))?;
            let mut idx = Vec::new();
            let teile: Vec<&str> = if werte.is_empty() { vec![""] } else { werte.split('|').collect() };
            for w in teile {
                idx.push(lookups.wert_idx(n, w).ok_or_else(|| format!("Profil: unbekannter Wert {}={}", name, w))? as u32);
            }
            self.benutzt[n] = true;
            Ausdruck::Lookup(n, idx)
        } else if let Some(i) = op.find(':') {
            if let Some(name) = op.strip_prefix("v:") {
                let n = lookups.nummer(name).ok_or_else(|| format!("Profil: unbekannter Schlüssel {}", name))?;
                self.benutzt[n] = true;
                Ausdruck::Wert(n)
            } else {
                let name = &op[i + 1..];
                let f = fremd.ok_or_else(|| format!("Profil: {} hier nicht erlaubt", op))?;
                if !f.var_namen.contains_key(name) {
                    return Err(format!("Profil: unbekannte Variable {}", op));
                }
                let j = match self.fremd_namen.iter().position(|x| x == name) {
                    Some(j) => j,
                    None => { self.fremd_namen.push(name.to_string()); self.fremd_namen.len() - 1 }
                };
                Ausdruck::Fremd(j)
            }
        } else if let Some(&i) = self.var_namen.get(op) {
            Ausdruck::Var(i)
        } else if op == "true" {
            Ausdruck::Zahl(1.0)
        } else if op == "false" {
            Ausdruck::Zahl(0.0)
        } else {
            Ausdruck::Zahl(op.parse::<f32>().map_err(|_| format!("Profil: unbekannter Ausdruck {}", op))?)
        };
        if klammer && l.naechstes() != Some(")") {
            return Err("Profil: ) fehlt".into());
        }
        Ok(e)
    }

    fn rechnen(e: &Ausdruck, werte: &[f32], ld: &[u32], lookups: &Lookups, fremd: Option<&[f32]>) -> f32 {
        match e {
            Ausdruck::Zahl(x) => *x,
            Ausdruck::Var(i) => werte[*i],
            Ausdruck::Fremd(i) => fremd.and_then(|f| f.get(*i).copied()).unwrap_or(0.0),
            Ausdruck::Wert(n) => {
                let v = ld[*n];
                if v == 0 {
                    f32::NAN
                } else if v < 900 {
                    lookups.werte[*n].get(v as usize).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0)
                } else {
                    (v as f32 - 1000.0) / 100.0
                }
            }
            Ausdruck::Lookup(n, idx) => if idx.contains(&ld[*n]) { 1.0 } else { 0.0 },
            Ausdruck::Nicht(a) => if Kontext::rechnen(a, werte, ld, lookups, fremd) == 0.0 { 1.0 } else { 0.0 },
            Ausdruck::Wenn(a, b, c) => {
                if Kontext::rechnen(a, werte, ld, lookups, fremd) != 0.0 {
                    Kontext::rechnen(b, werte, ld, lookups, fremd)
                } else {
                    Kontext::rechnen(c, werte, ld, lookups, fremd)
                }
            }
            Ausdruck::Zwei(art, a, b) => {
                let x = Kontext::rechnen(a, werte, ld, lookups, fremd);
                // or / and stop early, as in BRouter
                match *art {
                    OR => if x != 0.0 { 1.0 } else if Kontext::rechnen(b, werte, ld, lookups, fremd) != 0.0 { 1.0 } else { 0.0 },
                    AND => if x == 0.0 { 0.0 } else if Kontext::rechnen(b, werte, ld, lookups, fremd) != 0.0 { 1.0 } else { 0.0 },
                    _ => zwei_rechnen(*art, x, Kontext::rechnen(b, werte, ld, lookups, fremd)),
                }
            }
        }
    }

    /// Runs the rules for one set of tags; returns the built-in variables.
    pub fn auswerten(&mut self, ld: &[u32], lookups: &Lookups, fremd: Option<&[f32]>) -> Vec<f32> {
        for z in &self.regeln {
            let v = Kontext::rechnen(&z.wert, &self.werte, ld, lookups, fremd);
            self.werte[z.var] = v;
        }
        self.eingebaut.iter().map(|i| i.map(|i| self.werte[i]).unwrap_or(0.0)).collect()
    }

    /// a global setting of the profile
    pub fn global(&self, name: &str, vorgabe: f32) -> f32 {
        self.var_namen.get(name).map(|&i| self.werte[i]).unwrap_or(vorgabe)
    }

    /// the way variables the node rules read ("way:..."), in their order
    pub fn fremd_namen(&self) -> &[String] {
        &self.fremd_namen
    }
}

fn zwei_rechnen(art: u8, x: f32, y: f32) -> f32 {
    match art {
        OR => if x != 0.0 || y != 0.0 { 1.0 } else { 0.0 },
        AND => if x != 0.0 && y != 0.0 { 1.0 } else { 0.0 },
        XOR => if (x != 0.0) ^ (y != 0.0) { 1.0 } else { 0.0 },
        ADD => x + y,
        SUB => x - y,
        MUL => x * y,
        DIV => if y == 0.0 { f32::INFINITY } else { x / y },
        MAX => if x > y { x } else { y },
        MIN => if x < y { x } else { y },
        EQ => if x == y { 1.0 } else { 0.0 },
        GT => if x > y { 1.0 } else { 0.0 },
        LT => if x < y { 1.0 } else { 0.0 },
        _ => 0.0,
    }
}

pub const WEG_VARIABLEN: [&str; 20] = [
    "costfactor", "turncost", "uphillcostfactor", "downhillcostfactor", "initialcost", "nodeaccessgranted",
    "initialclassifier", "trafficsourcedensity", "istrafficbackbone", "priorityclassifier", "classifiermask",
    "maxspeed", "uphillcost", "downhillcost", "uphillcutoff", "downhillcutoff", "uphillmaxslope",
    "downhillmaxslope", "uphillmaxslopecost", "downhillmaxslopecost",
];
pub const KNOTEN_VARIABLEN: [&str; 1] = ["initialcost"];

// indices into the way's built-in variables
pub const COSTFACTOR: usize = 0;
pub const TURNCOST: usize = 1;
pub const UPHILLCOSTFACTOR: usize = 2;
pub const DOWNHILLCOSTFACTOR: usize = 3;
pub const INITIALCOST: usize = 4;
pub const NODEACCESSGRANTED: usize = 5;
pub const INITIALCLASSIFIER: usize = 6;
pub const ISTRAFFICBACKBONE: usize = 8;
pub const PRIORITYCLASSIFIER: usize = 9;
pub const CLASSIFIERMASK: usize = 10;
pub const MAXSPEED: usize = 11;
pub const UPHILLCOST: usize = 12;
pub const DOWNHILLCOST: usize = 13;
pub const UPHILLCUTOFF: usize = 14;
pub const DOWNHILLCUTOFF: usize = 15;
pub const UPHILLMAXSLOPE: usize = 16;
pub const DOWNHILLMAXSLOPE: usize = 17;
pub const UPHILLMAXSLOPECOST: usize = 18;
pub const DOWNHILLMAXSLOPECOST: usize = 19;

/// A whole profile: way and node rules, evaluation results cached per tag
/// set and direction (as BRouter does).
pub struct Profil {
    pub tab: Tabellen,
    pub weg: Kontext,
    pub knoten: Kontext,
    weg_cache: HashMap<(usize, bool), std::rc::Rc<Vec<f32>>>,
    knoten_cache: HashMap<(usize, bool, u64), f32>,
    ld: Vec<u32>,
}

impl Profil {
    pub fn neu(lookups: &str, brf: &str) -> Result<Profil, String> {
        let tab = lookups_lesen(lookups)?;
        let weg = Kontext::neu(brf, "way", &tab.weg, &WEG_VARIABLEN, None)?;
        let knoten = Kontext::neu(brf, "node", &tab.knoten, &KNOTEN_VARIABLEN, Some(&weg))?;
        Ok(Profil { tab, weg, knoten, weg_cache: HashMap::new(), knoten_cache: HashMap::new(), ld: Vec::new() })
    }

    /// The way's built-in variables for walking it forward or backward.
    /// Tag sets are shared (Rc), so their address is a fine cache key.
    pub fn weg(&mut self, tags: &std::rc::Rc<Vec<u8>>, rueck: bool) -> std::rc::Rc<Vec<f32>> {
        let key = (std::rc::Rc::as_ptr(tags) as usize, rueck);
        if let Some(v) = self.weg_cache.get(&key) {
            return v.clone();
        }
        let mut ld = std::mem::take(&mut self.ld);
        self.tab.weg.entpacken(tags, rueck, &mut ld);
        let v = std::rc::Rc::new(self.weg.auswerten(&ld, &self.tab.weg, None));
        self.ld = ld;
        self.weg_cache.insert(key, v.clone());
        v
    }

    /// initialcost of a node (its tags; access granted by the way or not)
    pub fn knoten(&mut self, tags: &std::rc::Rc<Vec<u8>>, zugang: bool, weg: &[f32]) -> f32 {
        // the node rules may read way variables: those join the key
        let fremd: Vec<f32> = self.knoten.fremd_namen().iter().map(|n| {
            WEG_VARIABLEN.iter().position(|w| w == n).map(|i| weg[i]).unwrap_or_else(|| self.weg.global(n, 0.0))
        }).collect();
        let mut h = 0u64;
        for f in &fremd {
            h = h.wrapping_mul(31).wrapping_add(f.to_bits() as u64);
        }
        let key = (std::rc::Rc::as_ptr(tags) as usize, zugang, h);
        if let Some(&v) = self.knoten_cache.get(&key) {
            return v;
        }
        let mut ld = std::mem::take(&mut self.ld);
        self.tab.knoten.entpacken(tags, zugang, &mut ld);
        let v = self.knoten.auswerten(&ld, &self.tab.knoten, Some(&fremd))[0];
        self.ld = ld;
        self.knoten_cache.insert(key, v);
        v
    }

    pub fn global(&self, name: &str, vorgabe: f32) -> f32 {
        self.weg.global(name, vorgabe)
    }

    /// the tags of a way as text (for the instructions: roundabouts etc.)
    pub fn weg_text(&mut self, tags: &[u8]) -> String {
        let mut ld = std::mem::take(&mut self.ld);
        self.tab.weg.entpacken(tags, false, &mut ld);
        let t = self.tab.weg.text(&ld);
        self.ld = ld;
        t
    }
}
