//! The street graph from BRouter's segment data (rd5).
//!
//! An rd5 file covers 5°×5°; inside, each 1°×1° part is cut into 32×32
//! cells of 1/32° (about 3.5 × 1.5 km up north). A cell is a small
//! bit-coded blob: nodes with elevation and tags, links with the way's tags
//! and the points in between. Only the cells an offline area needs are
//! fetched (HTTP range requests on brouter.de) and kept as one file each:
//!
//!   <ordner>/<lonIdx>_<latIdx>.zelle    the blob as it is in the rd5
//!
//! lonIdx = ilon / 31250 with ilon = (lon + 180) · 10⁶, latIdx likewise
//! with lat + 90. The decoding is a port of BRouter's DirectWeaver.

use super::bits::{Baum, Bits, Diff};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub const ZELLE: i32 = 31_250; // 1/32 degree in micro-degrees

pub type Tags = Rc<Vec<u8>>;

#[derive(Clone, Copy, Debug)]
pub struct Abbiegeverbot {
    pub positiv: bool,
    pub ausnahmen: u16,
    pub von: (i32, i32),
    pub nach: (i32, i32),
}

pub struct Kante {
    /// the other end, as id (ilon << 32 | ilat)
    pub ziel: u64,
    /// the way's tags; None only for a link whose forward half lies in an
    /// other cell not read yet
    pub tags: Option<Tags>,
    /// points in between, absolute (ilon, ilat, selev), in way direction
    /// (from the link's "n1" to its "n2")
    pub punkte: Option<Rc<Vec<(i32, i32, i16)>>>,
    /// true: this node is the link's n2, walking it goes against the way
    pub rueck: bool,
}

pub struct Knoten {
    pub ilon: i32,
    pub ilat: i32,
    /// elevation in quarter metres, i16::MIN = unknown
    pub selev: i16,
    pub tags: Option<Tags>,
    pub kanten: Vec<Kante>,
    pub verbote: Vec<Abbiegeverbot>,
}

pub fn id(ilon: i32, ilat: i32) -> u64 {
    ((ilon as u32 as u64) << 32) | ilat as u32 as u64
}
pub fn aus_id(id: u64) -> (i32, i32) {
    ((id >> 32) as i32, (id & 0xffff_ffff) as i32)
}

pub fn zelle_von(ilon: i32, ilat: i32) -> (i32, i32) {
    (ilon / ZELLE, ilat / ZELLE)
}

pub fn ilon(lon: f64) -> i32 {
    ((lon + 180.0) * 1e6).round() as i32
}
pub fn ilat(lat: f64) -> i32 {
    ((lat + 90.0) * 1e6).round() as i32
}

/// CheapRuler: metres per micro-degree at a latitude
pub fn massstab(ilat: i32) -> (f64, f64) {
    let lat = ((ilat as f64) * 1e-6 - 90.0).to_radians();
    let cos = lat.cos();
    let cos2 = 2.0 * cos * cos - 1.0;
    let cos3 = 2.0 * cos * cos2 - cos;
    let cos4 = 2.0 * cos * cos3 - cos2;
    let cos5 = 2.0 * cos * cos4 - cos3;
    let kx = (111.41513 * cos - 0.09455 * cos3 + 0.00012 * cos5) * 1e-3;
    let ky = (111.13209 - 0.56605 * cos2 + 0.0012 * cos4) * 1e-3;
    (kx, ky)
}

pub fn abstand(lon1: i32, lat1: i32, lon2: i32, lat2: i32) -> f64 {
    let (kx, ky) = massstab((lat1 + lat2) >> 1);
    let dx = (lon1 - lon2) as f64 * kx;
    let dy = (lat1 - lat2) as f64 * ky;
    (dx * dx + dy * dy).sqrt()
}

fn expand(id32: i32) -> (i32, i32) {
    let mut dlon = 0i32;
    let mut dlat = 0i32;
    let mut v = id32 as u32;
    let mut bm = 1i32;
    while bm < 0x8000 {
        if v & 1 != 0 {
            dlon |= bm;
        }
        if v & 2 != 0 {
            dlat |= bm;
        }
        v >>= 2;
        bm <<= 1;
    }
    (dlon, dlat)
}

/// Decodes one cell into nodes. Links to nodes of other cells point to
/// those by id; they are joined when that cell is read.
pub fn zelle_lesen(ab: &[u8], lon_idx: i32, lat_idx: i32) -> Result<Vec<Knoten>, String> {
    if ab.len() < 5 {
        return Ok(Vec::new());
    }
    let mut b = Bits::neu(&ab[..ab.len() - 4]);
    let basis_lon = lon_idx * ZELLE;
    let basis_lat = lat_idx * ZELLE;
    let weg_tags = Baum::lesen(&mut b);
    let knoten_tags = Baum::lesen(&mut b);
    let idx_diff = Diff::neu(&mut b);
    let ele_diff = Diff::neu(&mut b);
    let ext_lon = Diff::neu(&mut b);
    let ext_lat = Diff::neu(&mut b);
    let trans_ele = Diff::neu(&mut b);
    let n = b.rauschzahl(5);
    if !(0..=200_000).contains(&n) {
        return Err(format!("Zelle {}_{} kaputt", lon_idx, lat_idx));
    }
    let n = n as usize;
    let mut faid = vec![0i32; n];
    if n > 0 {
        b.sortiert(&mut faid, 0, n, 29, 0);
    }
    let mut knoten: Vec<Knoten> = faid.iter().map(|&f| {
        let (dlon, dlat) = expand(f);
        Knoten { ilon: basis_lon + dlon, ilat: basis_lat + dlat, selev: i16::MIN, tags: None, kanten: Vec::new(), verbote: Vec::new() }
    }).collect();
    let _netdatasize = b.rauschzahl(10);
    let mut selev = 0i32;
    // internal links get their second half after the loop
    let mut zweite: Vec<(usize, Kante)> = Vec::new();
    for i in 0..n {
        let (lon, lat) = (knoten[i].ilon, knoten[i].ilat);
        let mut ausnahmen = 0u16;
        loop {
            let merkmal = b.var();
            if merkmal == 0 {
                break;
            }
            let bitsize = b.rauschzahl(5);
            if merkmal == 2 {
                ausnahmen = b.begrenzt(1023) as u16;
            } else if merkmal == 1 {
                let positiv = b.bit();
                let von = (lon + b.rauschdiff(10), lat + b.rauschdiff(10));
                let nach = (lon + b.rauschdiff(10), lat + b.rauschdiff(10));
                knoten[i].verbote.push(Abbiegeverbot { positiv, ausnahmen, von, nach });
                ausnahmen = 0;
            } else {
                for _ in 0..bitsize.max(0) {
                    b.bit();
                }
            }
        }
        selev += ele_diff.lesen(&mut b);
        knoten[i].selev = selev as i16;
        knoten[i].tags = knoten_tags.wert(&mut b);
        let links = b.rauschzahl(1);
        for _ in 0..links.max(0) {
            let ziel_idx = i as i64 + idx_diff.lesen(&mut b) as i64;
            if ziel_idx < 0 || ziel_idx >= n as i64 {
                return Err(format!("Zelle {}_{}: Verweis ins Leere", lon_idx, lat_idx));
            }
            let ziel_idx = ziel_idx as usize;
            let mut rueck = false;
            let (mut dlon_rest, mut dlat_rest);
            if ziel_idx != i {
                dlon_rest = knoten[ziel_idx].ilon - lon;
                dlat_rest = knoten[ziel_idx].ilat - lat;
            } else {
                rueck = b.bit();
                dlon_rest = ext_lon.lesen(&mut b);
                dlat_rest = ext_lat.lesen(&mut b);
            }
            let tags = weg_tags.wert(&mut b);
            let (zlon, zlat) = (lon + dlon_rest, lat + dlat_rest);
            let mut punkte: Vec<(i32, i32, i16)> = Vec::new();
            if !rueck {
                let transcount = b.var() as i32;
                let mut count = transcount + 1;
                let (mut plon, mut plat, mut pele) = (lon, lat, knoten[i].selev as i32);
                for _ in 0..transcount {
                    let dlon = b.vorhergesagt(dlon_rest / count);
                    let dlat = b.vorhergesagt(dlat_rest / count);
                    dlon_rest -= dlon;
                    dlat_rest -= dlat;
                    count -= 1;
                    let ele = trans_ele.lesen(&mut b);
                    plon += dlon;
                    plat += dlat;
                    pele += ele;
                    punkte.push((plon, plat, pele as i16));
                }
            }
            if tags.is_none() {
                continue;
            }
            let punkte = if punkte.is_empty() { None } else { Some(Rc::new(punkte)) };
            if ziel_idx != i {
                let z = id(knoten[ziel_idx].ilon, knoten[ziel_idx].ilat);
                knoten[i].kanten.push(Kante { ziel: z, tags: tags.clone(), punkte: punkte.clone(), rueck: false });
                zweite.push((ziel_idx, Kante { ziel: id(lon, lat), tags, punkte, rueck: true }));
            } else {
                if zlon == lon && zlat == lat {
                    continue;
                }
                knoten[i].kanten.push(Kante { ziel: id(zlon, zlat), tags, punkte, rueck });
            }
        }
    }
    for (k, kante) in zweite {
        knoten[k].kanten.push(kante);
    }
    Ok(knoten)
}

// ---------------------------------------------------------------- the store

/// The cells of one directory, read when first needed.
pub struct Graph {
    ordner: Vec<PathBuf>,
    pub knoten: Vec<Knoten>,
    pub index: HashMap<u64, u32>,
    zellen: HashMap<(i32, i32), bool>,
    /// the nodes of each cell read (for finding the nearest way)
    pub in_zelle: HashMap<(i32, i32), Vec<u32>>,
    pub gelesen: usize,
}

impl Graph {
    pub fn neu(ordner: Vec<PathBuf>) -> Graph {
        Graph { ordner, knoten: Vec::new(), index: HashMap::new(), zellen: HashMap::new(), in_zelle: HashMap::new(), gelesen: 0 }
    }

    pub fn datei(ordner: &Path, z: (i32, i32)) -> PathBuf {
        ordner.join(format!("{}_{}.zelle", z.0, z.1))
    }

    pub fn hat_zelle(&self, z: (i32, i32)) -> bool {
        self.ordner.iter().any(|o| Graph::datei(o, z).exists())
    }

    /// reads the cell if not done yet; false when it is not stored
    pub fn zelle(&mut self, z: (i32, i32)) -> bool {
        if let Some(&da) = self.zellen.get(&z) {
            return da;
        }
        let mut daten = None;
        for o in &self.ordner {
            if let Ok(d) = std::fs::read(Graph::datei(o, z)) {
                daten = Some(d);
                break;
            }
        }
        let da = match daten {
            None => false,
            Some(d) => match zelle_lesen(&d, z.0, z.1) {
                Ok(neu) => {
                    self.gelesen += 1;
                    for k in neu {
                        let kid = id(k.ilon, k.ilat);
                        match self.index.get(&kid) {
                            // a node on the border, met before from the other cell: join
                            Some(&i) => {
                                let alt = &mut self.knoten[i as usize];
                                for kante in k.kanten {
                                    if let Some(vorhanden) = alt.kanten.iter_mut().find(|e| e.ziel == kante.ziel && e.rueck == kante.rueck) {
                                        if vorhanden.tags.is_none() {
                                            vorhanden.tags = kante.tags;
                                        }
                                        if vorhanden.punkte.is_none() {
                                            vorhanden.punkte = kante.punkte;
                                        }
                                    } else {
                                        alt.kanten.push(kante);
                                    }
                                }
                                if alt.selev == i16::MIN {
                                    alt.selev = k.selev;
                                }
                                if alt.tags.is_none() {
                                    alt.tags = k.tags;
                                }
                                alt.verbote.extend(k.verbote);
                            }
                            None => {
                                self.index.insert(kid, self.knoten.len() as u32);
                                self.in_zelle.entry(z).or_default().push(self.knoten.len() as u32);
                                self.knoten.push(k);
                            }
                        }
                    }
                    true
                }
                Err(e) => {
                    crate::protokoll(&format!("brouter: {}", e));
                    false
                }
            },
        };
        self.zellen.insert(z, da);
        da
    }

    /// the node with that id, reading its cell if needed
    pub fn knoten(&mut self, kid: u64) -> Option<u32> {
        if let Some(&i) = self.index.get(&kid) {
            return Some(i);
        }
        let (lon, lat) = aus_id(kid);
        self.zelle(zelle_von(lon, lat));
        self.index.get(&kid).copied()
    }

    /// The points of the link from node a over kante k, in walking order,
    /// without a and with the target. A link walked against the way keeps
    /// its points at the other end: they are fetched from there.
    pub fn kantenpunkte(&mut self, a: u32, k: usize) -> Vec<(i32, i32, i16)> {
        let (ziel, rueck, punkte) = {
            let e = &self.knoten[a as usize].kanten[k];
            (e.ziel, e.rueck, e.punkte.clone())
        };
        let (alon, alat) = (self.knoten[a as usize].ilon, self.knoten[a as usize].ilat);
        let zi = self.knoten(ziel);
        let zpunkt = match zi {
            Some(z) => { let n = &self.knoten[z as usize]; (n.ilon, n.ilat, n.selev) }
            None => { let (lo, la) = aus_id(ziel); (lo, la, i16::MIN) }
        };
        let mut aus: Vec<(i32, i32, i16)> = Vec::new();
        if !rueck {
            if let Some(p) = punkte {
                aus.extend(p.iter().cloned());
            }
        } else {
            let p = punkte.or_else(|| {
                let z = zi?;
                let aid = id(alon, alat);
                self.knoten[z as usize].kanten.iter().find(|e| e.ziel == aid && !e.rueck).and_then(|e| e.punkte.clone())
            });
            if let Some(p) = p {
                aus.extend(p.iter().rev().cloned());
            }
        }
        aus.push(zpunkt);
        aus
    }
}

// ----------------------------------------------------------- downloading

pub const SERVER: &str = "https://brouter.de/brouter/segments4";

/// "E15_N45" for the rd5 holding (lon, lat) in degrees
pub fn rd5_name(lon_grad: i32, lat_grad: i32) -> String {
    let l = (lon_grad + 180) / 5 * 5 - 180;
    let b = (lat_grad + 90) / 5 * 5 - 90;
    format!("{}{}_{}{}", if l < 0 { "W" } else { "E" }, l.abs(), if b < 0 { "S" } else { "N" }, b.abs())
}

fn be_u64(d: &[u8]) -> u64 {
    let mut v = 0u64;
    for &x in &d[..8] {
        v = (v << 8) | x as u64;
    }
    v
}
fn be_u32(d: &[u8]) -> u32 {
    ((d[0] as u32) << 24) | ((d[1] as u32) << 16) | ((d[2] as u32) << 8) | d[3] as u32
}

/// What is needed to cut cells out of one rd5 without loading it whole.
pub struct Rd5Kopf {
    pub name: String,
    pub index: [u64; 25],
    pub version: u16,
    /// per 1° part: the end offsets of its 32×32 cells (relative), when read
    teile: HashMap<usize, Vec<u32>>,
}

impl Rd5Kopf {
    pub fn lesen(netz: &crate::netz::Netz, name: &str) -> Result<Rd5Kopf, String> {
        let url = format!("{}/{}.rd5", SERVER, name);
        let d = holen_bereich(netz, &url, 0, 200)?;
        if d.len() < 200 {
            return Err(format!("{}: Kopf zu kurz", name));
        }
        let mut index = [0u64; 25];
        let mut version = 0;
        for (i, x) in index.iter_mut().enumerate() {
            let v = be_u64(&d[i * 8..]);
            if i == 0 {
                version = (v >> 48) as u16;
            }
            *x = v & 0xffff_ffff_ffff;
        }
        Ok(Rd5Kopf { name: name.to_string(), index, version, teile: HashMap::new() })
    }

    /// The byte range of cell (lon_idx, lat_idx) in the rd5, None = empty.
    pub fn bereich(&mut self, netz: &crate::netz::Netz, lon_idx: i32, lat_idx: i32) -> Result<Option<(u64, u64)>, String> {
        let lon_grad = lon_idx / 32;
        let lat_grad = lat_idx / 32;
        let teil = ((lon_grad % 5) * 5 + (lat_grad % 5)) as usize;
        let anfang = if teil > 0 { self.index[teil - 1] } else { 200 };
        if anfang == self.index[teil] {
            return Ok(None);
        }
        if !self.teile.contains_key(&teil) {
            let url = format!("{}/{}.rd5", SERVER, self.name);
            let d = holen_bereich(netz, &url, anfang, 4096)?;
            if d.len() < 4096 {
                return Err("Zellenindex zu kurz".into());
            }
            let pos: Vec<u32> = (0..1024).map(|i| be_u32(&d[i * 4..])).collect();
            self.teile.insert(teil, pos);
        }
        let pos = &self.teile[&teil];
        let sub = ((lat_idx - 32 * lat_grad) * 32 + (lon_idx - 32 * lon_grad)) as usize;
        let start = if sub == 0 { 4096 } else { pos[sub - 1] };
        let ende = pos[sub];
        if ende <= start {
            return Ok(None);
        }
        Ok(Some((anfang + start as u64, (ende - start) as u64)))
    }
}

pub fn holen_bereich(netz: &crate::netz::Netz, url: &str, von: u64, laenge: u64) -> Result<Vec<u8>, String> {
    let kopf = vec![("Range".to_string(), format!("bytes={}-{}", von, von + laenge - 1))];
    let (status, d) = netz.holen_roh_mit(url, &kopf)?;
    // 200 would be the whole file: not wanted, but holen_roh_mit has read
    // it already; a server without ranges is not usable here
    match status {
        206 => Ok(d),
        _ => Err(format!("brouter.de antwortet mit {}", status)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namen() {
        assert_eq!(rd5_name(16, 48), "E15_N45");
        assert_eq!(rd5_name(20, 67), "E20_N65");
        assert_eq!(rd5_name(-3, 40), "W5_N40");
        assert_eq!(rd5_name(-0, -1), "E0_S5");
    }
}
