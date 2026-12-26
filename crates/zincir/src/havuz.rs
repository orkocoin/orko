//! Bekleyen işlem ve kayıt havuzu.
//!
//! Kural: ilk gelen kazanır. Havuzdaki bir işlemle aynı nullifier'ı harcayan ikinci işlem
//! reddedilir (çift harcama denemesi). Uç değişince geçersizleşenler atılır.

use std::collections::{HashMap, HashSet};

use wh_kanit::ozet::{ozet_bayt, OZET_BAYT};
use wh_temel::Kimlik;

use crate::tipler::{Islem, Kayit};
use crate::zincir::Zincir;
use crate::Hata;

/// Havuzdaki en çok işlem (~28 dolu blok, ~115 MB) ve kayıt. Doluyken yenisi alınmaz; ücret
/// herkese aynı olduğundan kimse ötekinin yerini alamaz.
pub const AZAMI_ISLEM: usize = 1000;
pub const AZAMI_KAYIT: usize = 2000;

#[derive(Default)]
pub struct Havuz {
    islemler: HashMap<Kimlik, Islem>,
    /// Geliş sırası.
    sira: Vec<Kimlik>,
    nf: HashMap<[u8; OZET_BAYT], Kimlik>,
    kayitlar: HashMap<Kimlik, Kayit>,
    kayit_sira: Vec<Kimlik>,
    /// Kayıtların parmak izleri (aynı adresin iki kaydı olmasın).
    parmak: HashSet<Kimlik>,
}

impl Havuz {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn islem_sayisi(&self) -> usize {
        self.islemler.len()
    }
    pub fn kayit_sayisi(&self) -> usize {
        self.kayitlar.len()
    }
    /// Bekleyen işlemler, geliş sırasıyla.
    pub fn islemler(&self) -> impl Iterator<Item = &Islem> {
        self.sira.iter().filter_map(|id| self.islemler.get(id))
    }
    pub fn islem(&self, id: &Kimlik) -> Option<&Islem> {
        self.islemler.get(id)
    }
    pub fn kayit(&self, id: &Kimlik) -> Option<&Kayit> {
        self.kayitlar.get(id)
    }

    /// İşlemi sıradaki blok için denetler: çapa, ücret, nullifier'lar, kanıt.
    fn islem_denetle(z: &mut Zincir, i: &Islem) -> Result<(), Hata> {
        let d = z.durum();
        let h = d.yukseklik + 1;
        if !d.capa_gecerli(&i.kok) {
            return Err(Hata::CapaGecersiz);
        }
        if !d.eko.ucret_gecerli(h, i.ucret) {
            return Err(Hata::UcretYanlis);
        }
        if i.nf.iter().any(|n| d.harcanmis(n)) {
            return Err(Hata::CiftHarcama);
        }
        if !crate::tipler::kosullar_acik(&i.kosul, h) {
            return Err(Hata::KilitAcilmadi);
        }
        z.kanitlari_dogrula(std::slice::from_ref(i))
    }

    /// İşlem havuza girebilir mi (eklemeden). Gizli yayın (sap) aşamasında kullanılır.
    pub fn islem_uygun(&self, z: &mut Zincir, i: &Islem) -> Result<(), Hata> {
        if self.islemler.len() >= AZAMI_ISLEM {
            return Err(Hata::HavuzDolu);
        }
        if i.nf.iter().any(|n| self.nf.contains_key(&ozet_bayt(n))) {
            return Err(Hata::CiftHarcama);
        }
        Self::islem_denetle(z, i)
    }

    /// Kayıt havuza girebilir mi (eklemeden).
    pub fn kayit_uygun(&self, z: &Zincir, r: &Kayit) -> Result<(), Hata> {
        if self.kayitlar.len() >= AZAMI_KAYIT {
            return Err(Hata::HavuzDolu);
        }
        if self.parmak.contains(&r.paket.parmak_izi()) {
            return Err(Hata::ZatenKayitli);
        }
        let capa = |c: &Kimlik| z.capa_anahtari(c);
        z.durum().kayit_tek_denetle(r, z.pow(), &capa)
    }

    pub fn islem_ekle(&mut self, z: &mut Zincir, i: Islem) -> Result<Kimlik, Hata> {
        let id = i.kimlik();
        if self.islemler.contains_key(&id) {
            return Ok(id);
        }
        if self.islemler.len() >= AZAMI_ISLEM {
            return Err(Hata::HavuzDolu);
        }
        if i.nf.iter().any(|n| self.nf.contains_key(&ozet_bayt(n))) {
            return Err(Hata::CiftHarcama);
        }
        Self::islem_denetle(z, &i)?;
        for n in &i.nf {
            self.nf.insert(ozet_bayt(n), id);
        }
        self.sira.push(id);
        self.islemler.insert(id, i);
        Ok(id)
    }

    /// Bu notlardan birini harcayan bekleyen işlemleri havuzdan çıkarıp verir. Yalnız cüzdanın
    /// kendi işlemini yenilemesi için; ağdan gelen işlem havuzdakinin yerine geçemez.
    pub fn cakisani_cikar(&mut self, i: &Islem) -> Vec<Islem> {
        let ids: HashSet<Kimlik> = i.nf.iter().filter_map(|n| self.nf.get(&ozet_bayt(n)).copied()).collect();
        let mut v = vec![];
        for id in ids {
            if let Some(e) = self.islemler.remove(&id) {
                for n in &e.nf {
                    self.nf.remove(&ozet_bayt(n));
                }
                self.sira.retain(|x| *x != id);
                v.push(e);
            }
        }
        v
    }

    pub fn kayit_ekle(&mut self, z: &Zincir, r: Kayit) -> Result<Kimlik, Hata> {
        let id = r.kimlik();
        let p = r.paket.parmak_izi();
        if self.kayitlar.len() >= AZAMI_KAYIT {
            return Err(Hata::HavuzDolu);
        }
        if self.parmak.contains(&p) {
            return Err(Hata::ZatenKayitli);
        }
        let capa = |c: &Kimlik| z.capa_anahtari(c);
        z.durum().kayit_tek_denetle(&r, z.pow(), &capa)?;
        self.parmak.insert(p);
        self.kayit_sira.push(id);
        self.kayitlar.insert(id, r);
        Ok(id)
    }

    /// Sıradaki blok için işlemler (geliş sırasıyla) ve kayıtlar.
    pub fn sablon(&self, azami_islem: usize, azami_kayit: usize) -> (Vec<Islem>, Vec<Kayit>) {
        let islemler = self.sira.iter().filter_map(|id| self.islemler.get(id)).take(azami_islem).cloned().collect();
        let kayitlar =
            self.kayit_sira.iter().filter_map(|id| self.kayitlar.get(id)).take(azami_kayit).cloned().collect();
        (islemler, kayitlar)
    }

    /// Uç değişti: zincirden düşen blokların işlemleri ve kayıtları havuza geri döner,
    /// artık geçersiz olanlar atılır.
    pub fn uc_degisti(&mut self, z: &mut Zincir, cikan: &[Kimlik]) {
        let mut geri_donen_islem = vec![];
        let mut geri_donen_kayit = vec![];
        for id in cikan {
            if let Some(b) = z.blok(id) {
                geri_donen_islem.extend(b.islemler.iter().cloned());
                geri_donen_kayit.extend(b.kayitlar.iter().cloned());
            }
        }
        let eski_islem: Vec<Islem> = self.sira.iter().filter_map(|id| self.islemler.get(id)).cloned().collect();
        let eski_kayit: Vec<Kayit> = self.kayit_sira.iter().filter_map(|id| self.kayitlar.get(id)).cloned().collect();
        *self = Havuz::new();
        for i in geri_donen_islem.into_iter().chain(eski_islem) {
            let _ = self.islem_ekle(z, i);
        }
        for r in geri_donen_kayit.into_iter().chain(eski_kayit) {
            let _ = self.kayit_ekle(z, r);
        }
    }
}
