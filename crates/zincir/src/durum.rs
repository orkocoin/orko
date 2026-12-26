//! Zincirin durumu: not ağacı, harcanmış nullifier'lar, adres kaydı, olgunlaşmayı bekleyen
//! ödüller, son köklerin penceresi, ekonomi. Düğüm geçmişi değil bunu tutar.
//!
//! `uygula` bir bloğu ya bütünüyle uygular ya hiç uygulamaz: önce her şeyi denetler,
//! sonra değiştirir. Dönen `GeriAlma` ile blok tam olarak geri alınabilir.

use std::collections::{HashMap, HashSet, VecDeque};

use primitive_types::U256;
use wh_kanit::ozet::{ozet_bayt, Ozet, OZET_BAYT};
use wh_kanit::{odul_cm, Agac};
use wh_temel::{kimlik_parcali, Kimlik};

use crate::ayarlar::Kurallar;
use crate::ekonomi::{blok_odulu, Ekonomi};
use crate::is::{hedefi_tutar, IsKaniti};
use crate::tipler::{AnahtarPaketi, Icerik, Kayit};
use crate::Hata;

type NfAnahtar = [u8; OZET_BAYT];

#[derive(Clone)]
pub struct Durum {
    pub yukseklik: u64,
    pub agac: Agac,
    nf: HashSet<NfAnahtar>,
    kayit: HashMap<Kimlik, AnahtarPaketi>,
    /// (yükseklik, taahhüt): olgunlaşınca ağaca girecek ödüller.
    bekleyen_odul: VecDeque<(u64, Ozet)>,
    /// Son `capa_penceresi` bloğun (yükseklik, ağaç kökü).
    kokler: VecDeque<(u64, Ozet)>,
    kok_sayac: HashMap<NfAnahtar, u32>,
    pub eko: Ekonomi,
    /// Eklenen nullifier'ların ve kayıtların sıralı zincir özeti (anlık görüntü doğrulaması için).
    nf_zinciri: Kimlik,
    kayit_zinciri: Kimlik,
}

/// Bir bloğu geri almak için gereken her şey.
pub struct GeriAlma {
    agac_boyut: u64,
    eko: Ekonomi,
    nf_zinciri: Kimlik,
    kayit_zinciri: Kimlik,
    eklenen_nf: Vec<NfAnahtar>,
    eklenen_kayit: Vec<Kimlik>,
    olgunlasan: Vec<(u64, Ozet)>,
    odul_eklendi: bool,
    dusen_kok: Option<(u64, Ozet)>,
    yukseklik: u64,
}

/// Bir kaydın çapası için zincirin verdiği bilgi: çapa son pencere içindeyse damganın
/// RandomX anahtarı.
pub type CapaSorgu<'a> = &'a dyn Fn(&Kimlik) -> Option<Kimlik>;

impl Durum {
    pub fn baslangic(k: &Kurallar) -> Self {
        let agac = Agac::new();
        let kok = agac.kok();
        let mut d = Self {
            yukseklik: 0,
            agac,
            nf: HashSet::new(),
            kayit: HashMap::new(),
            bekleyen_odul: VecDeque::new(),
            kokler: VecDeque::new(),
            kok_sayac: HashMap::new(),
            eko: Ekonomi::baslangic(k),
            nf_zinciri: [0; 32],
            kayit_zinciri: [0; 32],
        };
        d.kok_ekle(0, kok);
        d
    }

    fn kok_ekle(&mut self, h: u64, kok: Ozet) {
        self.kokler.push_back((h, kok));
        *self.kok_sayac.entry(ozet_bayt(&kok)).or_default() += 1;
    }

    fn kok_cikar(&mut self, kok: &Ozet) {
        let a = ozet_bayt(kok);
        let s = self.kok_sayac.get_mut(&a).expect("sayılan kök");
        *s -= 1;
        if *s == 0 {
            self.kok_sayac.remove(&a);
        }
    }

    /// Bu kök, sıradaki blok için geçerli bir çapa mı (son pencere içinde).
    pub fn capa_gecerli(&self, kok: &Ozet) -> bool {
        self.kok_sayac.contains_key(&ozet_bayt(kok))
    }

    pub fn harcanmis(&self, nf: &Ozet) -> bool {
        self.nf.contains(&ozet_bayt(nf))
    }

    pub fn kayitli(&self, parmak: &Kimlik) -> Option<&AnahtarPaketi> {
        self.kayit.get(parmak)
    }

    pub fn kayit_sayisi(&self) -> usize {
        self.kayit.len()
    }

    pub fn nf_sayisi(&self) -> usize {
        self.nf.len()
    }

    /// Durumun tek özeti; başlıkta `durum_kok` olarak durur.
    pub fn kok(&self) -> Kimlik {
        let mut bekleyen = Vec::with_capacity(self.bekleyen_odul.len() * (8 + OZET_BAYT));
        for (h, c) in &self.bekleyen_odul {
            bekleyen.extend_from_slice(&h.to_le_bytes());
            bekleyen.extend_from_slice(&ozet_bayt(c));
        }
        kimlik_parcali(
            "wh3/durum",
            &[
                &self.yukseklik.to_le_bytes(),
                &ozet_bayt(&self.agac.kok()),
                &self.nf_zinciri,
                &self.kayit_zinciri,
                &bekleyen,
                &self.eko.bayt(),
            ],
        )
    }

    /// Sıradaki bloğun işlemleri ve kayıtları için içerik denetimi (kanıtlar hariç;
    /// onları zincir önceden ve paralel doğrular). Durumu değiştirmez.
    pub fn denetle(
        &self,
        k: &Kurallar,
        blok: &Icerik,
        pow: &dyn IsKaniti,
        capa: CapaSorgu,
    ) -> Result<(), Hata> {
        let h = self.yukseklik + 1;
        if blok.izler.len() > k.azami_islem || blok.kayitlar.len() > k.azami_kayit {
            return Err(Hata::BlokBuyuk);
        }
        let mut gorulen: HashSet<NfAnahtar> = HashSet::new();
        for i in &blok.izler {
            if !self.capa_gecerli(&i.kok) {
                return Err(Hata::CapaGecersiz);
            }
            if !self.eko.ucret_gecerli(h, i.ucret) {
                return Err(Hata::UcretYanlis);
            }
            if !crate::tipler::kosullar_acik(&i.kosul, h) {
                return Err(Hata::KilitAcilmadi);
            }
            for nf in &i.nf {
                let a = ozet_bayt(nf);
                if self.nf.contains(&a) || !gorulen.insert(a) {
                    return Err(Hata::CiftHarcama);
                }
            }
        }
        let mut kayit_gorulen: HashSet<Kimlik> = HashSet::new();
        let hedef = U256::MAX / U256::from(self.eko.damga.max(1));
        for r in blok.kayitlar {
            self.kayit_denetle(r, &hedef, pow, capa, &mut kayit_gorulen)?;
        }
        Ok(())
    }

    fn kayit_denetle(
        &self,
        r: &Kayit,
        hedef: &U256,
        pow: &dyn IsKaniti,
        capa: CapaSorgu,
        gorulen: &mut HashSet<Kimlik>,
    ) -> Result<(), Hata> {
        if !r.paket.gecerli() {
            return Err(Hata::PaketBozuk);
        }
        let p = r.paket.parmak_izi();
        if self.kayit.contains_key(&p) || !gorulen.insert(p) {
            return Err(Hata::ZatenKayitli);
        }
        let anahtar = capa(&r.capa).ok_or(Hata::CapaGecersiz)?;
        if !hedefi_tutar(&pow.ozet(&anahtar, &Kayit::damga_verisi(&p, &r.capa, r.nonce)), hedef) {
            return Err(Hata::DamgaYetersiz);
        }
        Ok(())
    }

    /// Tek bir kaydı sıradaki blok için denetler (bekleyen kayıtlar için).
    pub fn kayit_tek_denetle(&self, r: &Kayit, pow: &dyn IsKaniti, capa: CapaSorgu) -> Result<(), Hata> {
        let hedef = U256::MAX / U256::from(self.eko.damga.max(1));
        self.kayit_denetle(r, &hedef, pow, capa, &mut HashSet::new())
    }

    /// Bloğu uygular. `onceki` bloğun ebeveyninin kimliğidir (ödül notu ondan türer).
    pub fn uygula(
        &mut self,
        k: &Kurallar,
        blok: &Icerik,
        onceki: &Kimlik,
        pow: &dyn IsKaniti,
        capa: CapaSorgu,
    ) -> Result<GeriAlma, Hata> {
        self.denetle(k, blok, pow, capa)?;
        let h = self.yukseklik + 1;
        let mut g = GeriAlma {
            agac_boyut: self.agac.boyut(),
            eko: self.eko,
            nf_zinciri: self.nf_zinciri,
            kayit_zinciri: self.kayit_zinciri,
            eklenen_nf: vec![],
            eklenen_kayit: vec![],
            olgunlasan: vec![],
            odul_eklendi: false,
            dusen_kok: None,
            yukseklik: self.yukseklik,
        };
        // 1. Olgunlaşan ödüller ağaca girer.
        while let Some(&(oh, c)) = self.bekleyen_odul.front() {
            if oh + k.olgunluk > h {
                break;
            }
            self.bekleyen_odul.pop_front();
            self.agac.ekle(c).ok_or(Hata::AgacDolu)?;
            g.olgunlasan.push((oh, c));
        }
        // 2. İşlemler: taahhütler ağaca, nullifier'lar kümeye.
        let mut ucretler = 0u64;
        for i in &blok.izler {
            for c in &i.cm {
                self.agac.ekle(*c).ok_or(Hata::AgacDolu)?;
            }
            for nf in &i.nf {
                let a = ozet_bayt(nf);
                self.nf.insert(a);
                self.nf_zinciri = kimlik_parcali("wh3/nf-zinciri", &[&self.nf_zinciri, &a]);
                g.eklenen_nf.push(a);
            }
            ucretler = ucretler.saturating_add(i.ucret);
        }
        // 3. Adres kayıtları.
        for r in blok.kayitlar {
            let p = r.paket.parmak_izi();
            self.kayit.insert(p, r.paket.clone());
            self.kayit_zinciri = kimlik_parcali("wh3/kayit-zinciri", &[&self.kayit_zinciri, &p]);
            g.eklenen_kayit.push(p);
        }
        // 4. Ödül: tutarı kural belirler; not olgunlaşınca ağaca girecek.
        let odul = blok_odulu(k, self.eko.dagitilan);
        let deger = odul.saturating_add(ucretler);
        self.bekleyen_odul.push_back((h, odul_cm(blok.odul_ic, deger, onceki)));
        g.odul_eklendi = true;
        // 5. Ekonomi.
        self.eko.blok_sonrasi(k, h, blok.izler.len(), blok.kayitlar.len(), odul);
        // 6. Kök penceresi.
        self.kok_ekle(h, self.agac.kok());
        if self.kokler.len() as u64 > k.capa_penceresi {
            let (dh, dk) = self.kokler.pop_front().expect("dolu");
            self.kok_cikar(&dk);
            g.dusen_kok = Some((dh, dk));
        }
        self.yukseklik = h;
        Ok(g)
    }

    pub fn geri_al(&mut self, g: GeriAlma) {
        if let Some((dh, dk)) = g.dusen_kok {
            self.kokler.push_front((dh, dk));
            *self.kok_sayac.entry(ozet_bayt(&dk)).or_default() += 1;
        }
        let (_, son) = self.kokler.pop_back().expect("blokun kökü");
        self.kok_cikar(&son);
        if g.odul_eklendi {
            self.bekleyen_odul.pop_back();
        }
        for p in &g.eklenen_kayit {
            self.kayit.remove(p);
        }
        for a in &g.eklenen_nf {
            self.nf.remove(a);
        }
        for x in g.olgunlasan.into_iter().rev() {
            self.bekleyen_odul.push_front(x);
        }
        self.agac.kes(g.agac_boyut);
        self.eko = g.eko;
        self.nf_zinciri = g.nf_zinciri;
        self.kayit_zinciri = g.kayit_zinciri;
        self.yukseklik = g.yukseklik;
    }
}
