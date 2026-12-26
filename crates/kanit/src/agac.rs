//! Not ağacı: derinlik 32, yapraklar soldan eklenir.
//!
//! Her ekleme yalnız yaprağın atalarını günceller (32 sıkıştırma). Kök ve yol hemen okunur.

use crate::ozet::{sikistir, Ozet, ET_MERKLE, SIFIR};

pub const DERINLIK: usize = 32;
pub type Yol = [Ozet; DERINLIK];

/// Seviye h'deki iki düğümü birleştirir.
pub fn birlestir(sol: &Ozet, sag: &Ozet, h: usize) -> Ozet {
    sikistir(sol, sag, ET_MERKLE + h as u32)
}

/// Boş alt ağaçların özetleri: bos[h], h yüksekliğinde boş bir alt ağacın kökü.
pub fn bos_dallar() -> Vec<Ozet> {
    let mut bos = vec![SIFIR];
    for h in 0..DERINLIK {
        bos.push(birlestir(&bos[h], &bos[h], h));
    }
    bos
}

/// Yolu izleyerek kökü hesaplar.
pub fn yoldan_kok(yaprak: &Ozet, konum: u32, yol: &Yol) -> Ozet {
    let mut cur = *yaprak;
    for (h, kardes) in yol.iter().enumerate() {
        cur = if (konum >> h) & 1 == 1 {
            birlestir(kardes, &cur, h)
        } else {
            birlestir(&cur, kardes, h)
        };
    }
    cur
}

#[derive(Clone)]
pub struct Agac {
    /// seviyeler[0] yapraklar, seviyeler[h] h yüksekliğindeki düğümler.
    seviyeler: Vec<Vec<Ozet>>,
    bos: Vec<Ozet>,
}

impl Default for Agac {
    fn default() -> Self {
        Self::new()
    }
}

impl Agac {
    pub fn new() -> Self {
        Self { seviyeler: vec![Vec::new(); DERINLIK + 1], bos: bos_dallar() }
    }

    pub fn boyut(&self) -> u64 {
        self.seviyeler[0].len() as u64
    }

    /// Yaprağı ekler, konumunu döndürür. Ağaç doluysa `None`.
    pub fn ekle(&mut self, yaprak: Ozet) -> Option<u32> {
        let konum = self.seviyeler[0].len();
        if konum as u64 >= 1u64 << DERINLIK {
            return None;
        }
        self.seviyeler[0].push(yaprak);
        let mut i = konum;
        for h in 0..DERINLIK {
            let sol_i = i & !1;
            let sol = self.seviyeler[h][sol_i];
            let sag = self.seviyeler[h].get(sol_i + 1).copied().unwrap_or(self.bos[h]);
            let ust = birlestir(&sol, &sag, h);
            i >>= 1;
            if i < self.seviyeler[h + 1].len() {
                self.seviyeler[h + 1][i] = ust;
            } else {
                self.seviyeler[h + 1].push(ust);
            }
        }
        Some(konum as u32)
    }

    /// Ağacı ilk `boyut` yaprağa geri keser (zincir geri alınırken). Yalnız etkilenen
    /// düğümler yeniden hesaplanır.
    pub fn kes(&mut self, boyut: u64) {
        let mut adet = boyut as usize;
        if adet >= self.seviyeler[0].len() {
            return;
        }
        self.seviyeler[0].truncate(adet);
        for h in 0..DERINLIK {
            let ust_adet = adet.div_ceil(2);
            self.seviyeler[h + 1].truncate(ust_adet);
            if ust_adet > 0 {
                // Son üst düğümün sağ çocuğu silinmiş olabilir: yeniden hesapla.
                let i = ust_adet - 1;
                let sol = self.seviyeler[h][2 * i];
                let sag = self.seviyeler[h].get(2 * i + 1).copied().unwrap_or(self.bos[h]);
                self.seviyeler[h + 1][i] = birlestir(&sol, &sag, h);
            }
            adet = ust_adet;
        }
    }

    pub fn kok(&self) -> Ozet {
        self.seviyeler[DERINLIK].first().copied().unwrap_or(self.bos[DERINLIK])
    }

    pub fn yaprak(&self, konum: u32) -> Option<Ozet> {
        self.seviyeler[0].get(konum as usize).copied()
    }

    pub fn yol(&self, konum: u32) -> Option<Yol> {
        if konum as usize >= self.seviyeler[0].len() {
            return None;
        }
        let mut yol = [SIFIR; DERINLIK];
        let mut i = konum as usize;
        for (h, y) in yol.iter_mut().enumerate() {
            *y = self.seviyeler[h].get(i ^ 1).copied().unwrap_or(self.bos[h]);
            i >>= 1;
        }
        Some(yol)
    }
}
