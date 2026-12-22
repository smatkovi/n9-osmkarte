//! The bit coding of BRouter's rd5 segment files, decoding side only.
//! Ported from btools.util.BitCoderContext and btools.codec.StatCoderContext
//! / NoisyDiffCoder / TagValueCoder (BRouter, MIT licence, (c) BRouter
//! contributors). Bits are read LSB first; past the end only zeros come.

pub struct Bits<'a> {
    ab: &'a [u8],
    /// next bit to read, counted from the start
    pos: usize,
}

impl<'a> Bits<'a> {
    pub fn neu(ab: &'a [u8]) -> Bits<'a> {
        Bits { ab, pos: 0 }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    #[inline]
    pub fn bit(&mut self) -> bool {
        let byte = self.ab.get(self.pos >> 3).copied().unwrap_or(0);
        let b = (byte >> (self.pos & 7)) & 1 != 0;
        self.pos += 1;
        b
    }

    /// `count` bits, the first one read is the lowest
    #[inline]
    pub fn bits(&mut self, count: u32) -> u32 {
        let mut v = 0u32;
        let mut i = 0;
        // whole bytes at a time when aligned
        while i < count {
            if self.pos & 7 == 0 && count - i >= 8 {
                let byte = self.ab.get(self.pos >> 3).copied().unwrap_or(0) as u32;
                v |= byte << i;
                self.pos += 8;
                i += 8;
            } else {
                if self.bit() {
                    v |= 1 << i;
                }
                i += 1;
            }
        }
        v
    }

    /// `count` bits, the first one read is the highest
    pub fn bits_umgekehrt(&mut self, count: u32) -> u32 {
        let mut v = 0u32;
        for _ in 0..count {
            v = (v << 1) | self.bit() as u32;
        }
        v
    }

    /// a value 0..=max in as many bits as max needs
    pub fn begrenzt(&mut self, max: u32) -> u32 {
        let mut value = 0u32;
        let mut im = 1u32;
        while (value | im) <= max {
            if self.bit() {
                value |= im;
            }
            im <<= 1;
        }
        value
    }

    /// Elias-gamma-like variable length number
    pub fn var(&mut self) -> u32 {
        let mut range = 0u32;
        while !self.bit() {
            range = 2 * range + 1;
            if range > 0x7fff_ffff {
                return 0; // broken data, do not loop forever
            }
        }
        range + self.begrenzt(range)
    }

    pub fn rauschzahl(&mut self, noisybits: u32) -> i32 {
        let value = self.bits(noisybits);
        (value | (self.var() << noisybits)) as i32
    }

    pub fn rauschdiff(&mut self, noisybits: u32) -> i32 {
        let mut value = 0i32;
        if noisybits > 0 {
            value = self.bits(noisybits) as i32 - (1 << (noisybits - 1));
        }
        let mut val2 = (self.var() << noisybits) as i32;
        if val2 != 0 && self.bit() {
            val2 = -val2;
        }
        value + val2
    }

    pub fn vorhergesagt(&mut self, predictor: i32) -> i32 {
        let mut p = predictor.unsigned_abs();
        let mut noisybits = 0;
        while p > 1023 {
            noisybits += 1;
            p >>= 1;
        }
        let mut q = p;
        let mut nb = 0;
        while q > 2 {
            nb += 1;
            q >>= 1;
        }
        predictor + self.rauschdiff(noisybits + nb)
    }

    pub fn sortiert(&mut self, values: &mut [i32], offset: usize, subsize: usize, nextbitpos: i32, value: i32) {
        if subsize == 1 {
            let mut v = value;
            if nextbitpos >= 0 {
                v |= self.bits_umgekehrt((nextbitpos + 1) as u32) as i32;
            }
            values[offset] = v;
            return;
        }
        if nextbitpos < 0 {
            for x in values.iter_mut().skip(offset).take(subsize) {
                *x = value;
            }
            return;
        }
        let size1 = self.begrenzt(subsize as u32) as usize;
        let size2 = subsize - size1;
        if size1 > 0 {
            self.sortiert(values, offset, size1, nextbitpos - 1, value);
        }
        if size2 > 0 {
            self.sortiert(values, offset + size1, size2, nextbitpos - 1, value | (1 << nextbitpos));
        }
    }
}

/// NoisyDiffCoder: signed differences with a per-cache noise width
pub struct Diff {
    noisybits: u32,
}

impl Diff {
    pub fn neu(b: &mut Bits) -> Diff {
        Diff { noisybits: b.var() }
    }
    #[inline]
    pub fn lesen(&self, b: &mut Bits) -> i32 {
        b.rauschdiff(self.noisybits)
    }
}

/// TagValueCoder: a Huffman tree whose leaves are tag sets ("description
/// bitmaps", re-encoded here exactly as BRouter keeps them). None = no tags.
pub enum Baum {
    Knoten(Box<Baum>, Box<Baum>),
    Blatt(Option<std::rc::Rc<Vec<u8>>>),
}

impl Baum {
    pub fn lesen(b: &mut Bits) -> Baum {
        if b.bit() {
            let k1 = Baum::lesen(b);
            let k2 = Baum::lesen(b);
            return Baum::Knoten(Box::new(k1), Box::new(k2));
        }
        let mut aus = Schreiber::neu();
        let mut inum = 0u32;
        let mut letzter = 0u32;
        let mut daten = false;
        loop {
            let delta = b.var();
            if delta == 0 {
                if !daten {
                    return Baum::Blatt(None);
                }
                aus.var(0);
                break;
            }
            inum += delta;
            let wert = b.var();
            daten = true;
            aus.var(inum - letzter);
            aus.var(wert);
            letzter = inum;
        }
        Baum::Blatt(Some(std::rc::Rc::new(aus.fertig())))
    }

    pub fn wert(&self, b: &mut Bits) -> Option<std::rc::Rc<Vec<u8>>> {
        let mut k = self;
        loop {
            match k {
                Baum::Knoten(a, c) => k = if b.bit() { c } else { a },
                Baum::Blatt(w) => return w.clone(),
            }
        }
    }
}

/// The encoding side of var(), for the tag sets (BitCoderContext.encodeVarBits)
pub struct Schreiber {
    ab: Vec<u8>,
    bits: usize,
}

impl Schreiber {
    pub fn neu() -> Schreiber {
        Schreiber { ab: Vec::new(), bits: 0 }
    }
    fn bit(&mut self, v: bool) {
        if self.bits & 7 == 0 {
            self.ab.push(0);
        }
        if v {
            let n = self.ab.len() - 1;
            self.ab[n] |= 1 << (self.bits & 7);
        }
        self.bits += 1;
    }
    pub fn var(&mut self, mut value: u32) {
        let mut range = 0u32;
        while value > range {
            self.bit(false);
            value -= range + 1;
            range = 2 * range + 1;
        }
        self.bit(true);
        // bounded(range, value)
        let mut max = range;
        let mut im = 1u32;
        while im <= max {
            if value & im != 0 {
                self.bit(true);
                max -= im;
            } else {
                self.bit(false);
            }
            im <<= 1;
        }
    }
    pub fn fertig(self) -> Vec<u8> {
        self.ab
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn var_hin_und_zurueck() {
        let mut s = Schreiber::neu();
        let werte = [0u32, 1, 2, 3, 7, 8, 100, 1000, 65535, 1 << 20];
        for &w in &werte {
            s.var(w);
        }
        let ab = s.fertig();
        let mut b = Bits::neu(&ab);
        for &w in &werte {
            assert_eq!(b.var(), w);
        }
    }
}
