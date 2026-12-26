//! Adres defteri: eşlerin adresleri, kovalara bölünmüş.
//!
//! Amaç kuşatma saldırısını (eclipse) zorlaştırmak: tek bir kaynak defteri dolduramamalı.
//! - "Yeni" tablo: duyulan adresler. 64 kova × 32 yer. Bir kaynaktan gelen adresler yalnız
//!   4 kovaya düşebilir (kova = özet(gizli, kaynak, adres özeti mod 4)). Yani tek kaynak
//!   tablonun en çok %6,25'ini doldurabilir.
//! - "Denenmiş" tablo: bağlanılabilmiş adresler. 16 kova × 32 yer.
//! - Dolu bir yere yeni adres yazılmaz; yalnız 3 kez bağlanılamamış adresin yeri alınabilir.
//!   Böylece bir saldırgan sürekli adres yollayarak iyi adresleri silemez.
//! - Gizli değer her düğümde rastgeledir: saldırgan hangi adresin hangi kovaya düştüğünü bilemez.

use std::collections::HashMap;

use rand::seq::IndexedRandom;
use rand::{Rng, RngExt};
use wh_temel::kod::{Okuyucu, Yazici};
use wh_temel::{kimlik, kimlik_parcali};

use crate::mesaj::{adres_gecerli, AZAMI_ADRES_BOY};

pub const YENI_KOVA: usize = 64;
pub const DENENMIS_KOVA: usize = 16;
pub const KOVA_YER: usize = 32;
/// Bir kaynağın adreslerinin düşebileceği kova sayısı.
pub const KAYNAK_KOVA: u64 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tablo {
    Yeni,
    Denenmis,
}

struct Bilgi {
    tablo: Tablo,
    kova: usize,
    yer: usize,
    basarisiz: u32,
}

pub struct AdresDefteri {
    gizli: [u8; 32],
    yeni: Vec<Option<String>>,
    denenmis: Vec<Option<String>>,
    bilgi: HashMap<String, Bilgi>,
}

fn sayi(alan: &str, parcalar: &[&[u8]]) -> u64 {
    u64::from_le_bytes(kimlik_parcali(alan, parcalar)[..8].try_into().unwrap())
}

impl AdresDefteri {
    pub fn new(rng: &mut impl Rng) -> Self {
        let mut gizli = [0u8; 32];
        rng.fill(&mut gizli);
        Self {
            gizli,
            yeni: vec![None; YENI_KOVA * KOVA_YER],
            denenmis: vec![None; DENENMIS_KOVA * KOVA_YER],
            bilgi: HashMap::new(),
        }
    }

    /// Defterin diske yazılacak hâli. Yeniden açılışta saklanır: yoksa her açılışta az sayıda
    /// tohum adrese dönülür ve düğümü kuşatmak kolaylaşırdı.
    pub fn kaydet(&self) -> Vec<u8> {
        let mut y = Yazici::new();
        y.bayt(&self.gizli).u32(self.bilgi.len() as u32);
        for (a, b) in &self.bilgi {
            y.uzunluklu(a.as_bytes()).u8((b.tablo == Tablo::Denenmis) as u8).u32((b.kova * KOVA_YER + b.yer) as u32);
            y.u32(b.basarisiz);
        }
        let v = y.bitir();
        [&kimlik("wh3/adres-defteri", &v)[..], &v].concat()
    }

    /// Kaydı okur; bozuksa `None` (boş defterle başlanır).
    pub fn yukle(b: &[u8]) -> Option<Self> {
        let (oz, v) = b.split_at_checked(32)?;
        if kimlik("wh3/adres-defteri", v) != oz {
            return None;
        }
        let mut o = Okuyucu::new(v);
        let mut d = Self {
            gizli: o.dizi().ok()?,
            yeni: vec![None; YENI_KOVA * KOVA_YER],
            denenmis: vec![None; DENENMIS_KOVA * KOVA_YER],
            bilgi: HashMap::new(),
        };
        for _ in 0..o.u32().ok()? {
            let a = std::str::from_utf8(o.uzunluklu(AZAMI_ADRES_BOY).ok()?).ok()?.to_string();
            let tablo = if o.u8().ok()? == 1 { Tablo::Denenmis } else { Tablo::Yeni };
            let i = o.u32().ok()? as usize;
            let basarisiz = o.u32().ok()?;
            let yer = if tablo == Tablo::Denenmis { &mut d.denenmis } else { &mut d.yeni }.get_mut(i)?;
            if !adres_gecerli(&a) || yer.is_some() || d.bilgi.contains_key(&a) {
                return None;
            }
            *yer = Some(a.clone());
            d.bilgi.insert(a, Bilgi { tablo, kova: i / KOVA_YER, yer: i % KOVA_YER, basarisiz });
        }
        o.bitti().ok()?;
        Some(d)
    }

    pub fn boyut(&self) -> usize {
        self.bilgi.len()
    }

    pub fn iceriyor(&self, a: &str) -> bool {
        self.bilgi.contains_key(a)
    }

    fn yeni_yer(&self, adres: &str, kaynak: &str) -> (usize, usize) {
        let g = &self.gizli;
        let alt = sayi("wh3/defter-alt", &[g, adres.as_bytes()]) % KAYNAK_KOVA;
        let kova = sayi("wh3/defter-yeni", &[g, kaynak.as_bytes(), &alt.to_le_bytes()]) as usize % YENI_KOVA;
        let yer = sayi("wh3/defter-yer", &[g, b"yeni", &(kova as u64).to_le_bytes(), adres.as_bytes()]) as usize % KOVA_YER;
        (kova, yer)
    }

    fn denenmis_yer(&self, adres: &str) -> (usize, usize) {
        let g = &self.gizli;
        let kova = sayi("wh3/defter-denenmis", &[g, adres.as_bytes()]) as usize % DENENMIS_KOVA;
        let yer = sayi("wh3/defter-yer", &[g, b"den", &(kova as u64).to_le_bytes(), adres.as_bytes()]) as usize % KOVA_YER;
        (kova, yer)
    }

    fn sil(&mut self, adres: &str) {
        if let Some(b) = self.bilgi.remove(adres) {
            let t = match b.tablo {
                Tablo::Yeni => &mut self.yeni,
                Tablo::Denenmis => &mut self.denenmis,
            };
            t[b.kova * KOVA_YER + b.yer] = None;
        }
    }

    /// `kaynak`tan duyulan adresi ekler. Eklendiyse `true`.
    pub fn ekle(&mut self, adres: &str, kaynak: &str) -> bool {
        if self.bilgi.contains_key(adres) {
            return false;
        }
        let (kova, yer) = self.yeni_yer(adres, kaynak);
        let i = kova * KOVA_YER + yer;
        if let Some(eski) = &self.yeni[i] {
            if self.bilgi[eski].basarisiz < 3 {
                return false;
            }
            let eski = eski.clone();
            self.sil(&eski);
        }
        self.yeni[i] = Some(adres.to_string());
        self.bilgi.insert(adres.to_string(), Bilgi { tablo: Tablo::Yeni, kova, yer, basarisiz: 0 });
        true
    }

    /// Bağlantı kuruldu: adres "denenmiş" tabloya geçer. Oradaki eski adres yeni tabloya döner.
    pub fn basarili(&mut self, adres: &str) {
        if self.bilgi.get(adres).is_some_and(|b| b.tablo == Tablo::Denenmis) {
            self.bilgi.get_mut(adres).unwrap().basarisiz = 0;
            return;
        }
        self.sil(adres);
        let (kova, yer) = self.denenmis_yer(adres);
        let i = kova * KOVA_YER + yer;
        let eski = self.denenmis[i].take();
        if let Some(e) = &eski {
            self.bilgi.remove(e);
        }
        self.denenmis[i] = Some(adres.to_string());
        self.bilgi.insert(adres.to_string(), Bilgi { tablo: Tablo::Denenmis, kova, yer, basarisiz: 0 });
        if let Some(e) = eski {
            self.ekle(&e, &e);
        }
    }

    pub fn basarisiz(&mut self, adres: &str) {
        if let Some(b) = self.bilgi.get_mut(adres) {
            b.basarisiz += 1;
        }
    }

    /// Bağlanmak için bir adres seçer (yarı yarıya denenmiş / yeni). `uygun` dışındakiler atlanır.
    pub fn sec(&self, rng: &mut impl Rng, uygun: impl Fn(&str) -> bool) -> Option<String> {
        let den: Vec<&String> = self.denenmis.iter().flatten().filter(|a| uygun(a)).collect();
        let yeni: Vec<&String> = self.yeni.iter().flatten().filter(|a| uygun(a)).collect();
        let once_denenmis = rng.random_bool(0.5);
        let (a, b) = if once_denenmis { (&den, &yeni) } else { (&yeni, &den) };
        a.choose(rng).or_else(|| b.choose(rng)).map(|s| (*s).clone())
    }

    /// Eşe göndermek için rastgele en çok `n` adres.
    pub fn ornek(&self, rng: &mut impl Rng, n: usize) -> Vec<String> {
        let hepsi: Vec<&String> = self.bilgi.keys().collect();
        hepsi.sample(rng, n.min(hepsi.len())).map(|s| (*s).clone()).collect()
    }

    /// `kaynak`ın kaç adresi defterde (test ve izleme için).
    pub fn yeni_kova_sayisi_dolu(&self) -> usize {
        (0..YENI_KOVA).filter(|k| self.yeni[k * KOVA_YER..(k + 1) * KOVA_YER].iter().any(Option::is_some)).count()
    }
}
