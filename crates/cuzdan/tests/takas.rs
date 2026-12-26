//! Cüzdan takas testleri: Ayşe, Ali'ye ORKO kilitler. Ali sırla alır ya da süre dolunca
//! Ayşe geri alır. Sır zincirde açıklanınca Ayşe'nin cüzdanı da öğrenir (Bitcoin tarafını
//! alabilmek için). Tohumdan geri yüklenen cüzdan kilidini yine bulur.

use std::sync::Arc;

use wh_cuzdan::{Cuzdan, Hata, Tohum};
use wh_kanit::Kanitci;
use wh_zincir::is::TestIsi;
use wh_zincir::kazici::{kaz, taslak};
use wh_zincir::tipler::takas_kilidi;
use wh_zincir::{Havuz, Kurallar, Sonuc, Zincir, COIN};

fn kanitci() -> Arc<Kanitci> {
    use std::sync::OnceLock;
    static K: OnceLock<Arc<Kanitci>> = OnceLock::new();
    K.get_or_init(|| Arc::new(Kanitci::new())).clone()
}

struct Ag {
    z: Zincir,
    havuz: Havuz,
    zaman: u64,
}

impl Ag {
    fn new() -> Self {
        let k = Kurallar::yerel();
        let zaman = k.genesis_zaman;
        Self { z: Zincir::kanitciyla(k, Arc::new(TestIsi), kanitci()), havuz: Havuz::new(), zaman }
    }

    fn kaz(&mut self, madenci: &Cuzdan) {
        self.zaman += self.z.k.blok_suresi;
        let onceki = self.z.uc();
        let mut b = taslak(&mut self.z, &self.havuz, madenci.odul_ic(&onceki), self.zaman).unwrap();
        assert!(kaz(self.z.pow(), &self.z.rx_anahtar(&onceki), &mut b, 1_000_000));
        if let Sonuc::UcDegisti { cikan, .. } = self.z.ekle(b, self.zaman).unwrap() {
            self.havuz.uc_degisti(&mut self.z, &cikan);
        }
    }

    /// Bir blok kazar, cüzdanları eşitler, bakımın işlemlerini havuza koyar.
    fn tur(&mut self, madenci: &Cuzdan, cuzdanlar: &mut [&mut Cuzdan]) {
        self.kaz(madenci);
        for c in cuzdanlar.iter_mut() {
            c.esitle(&self.z).unwrap();
            for i in c.bakim(&self.z).unwrap() {
                let _ = self.havuz.islem_ekle(&mut self.z, i);
            }
        }
    }
}

const SIR: [u8; 32] = [42; 32];

/// Ayşe kazar, ikisi kaydolur, Ayşe Ali'ye 5 ORKO kilitler.
fn kur() -> (Ag, Cuzdan, Cuzdan, Tohum, u64) {
    let mut ag = Ag::new();
    let ayse_t = Tohum::yeni();
    let mut ayse = Cuzdan::new(&ayse_t, Kurallar::yerel());
    let mut ali = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let madenci = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..8 {
        ag.kaz(&ayse);
    }
    ayse.esitle(&ag.z).unwrap();
    ali.esitle(&ag.z).unwrap();
    for c in [&ayse, &ali] {
        let r = c.kayit(&ag.z).unwrap();
        ag.havuz.kayit_ekle(&ag.z, r).unwrap();
    }
    ag.tur(&madenci, &mut [&mut ayse, &mut ali]);
    let ih = ag.z.yukseklik() + 8;
    // Geçmişte ya da şimdiki blokta iade olmaz.
    let h = ag.z.yukseklik();
    assert_eq!(ayse.kilitle(&ag.z, &ali.adres(), 5 * COIN, takas_kilidi(&SIR), h + 1, "").err(), Some(Hata::IadeGecersiz));
    let i = ayse.kilitle(&ag.z, &ali.adres(), 5 * COIN, takas_kilidi(&SIR), ih, "takas #7").unwrap();
    ag.havuz.islem_ekle(&mut ag.z, i).unwrap();
    ag.tur(&madenci, &mut [&mut ayse, &mut ali]);
    (ag, ayse, ali, ayse_t, ih)
}

#[test]
fn ali_sirla_alir_ayse_sirri_ogrenir() {
    let (mut ag, mut ayse, mut ali, _, _) = kur();
    let madenci = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    // İkisi de kilidi görür; para henüz kimsede harcanabilir değil.
    assert_eq!(ali.kilitler().len(), 1);
    assert_eq!(ayse.kilitler().len(), 1);
    let k = &ali.kilitler()[0];
    assert!(k.alici && k.tutar == 5 * COIN && k.sir.is_none());
    assert!(k.metin.starts_with(b"takas #7"));
    assert_eq!(ali.kilitler()[0].nf, ayse.kilitler()[0].nf);
    assert_eq!(ali.bakiye().takasta, 5 * COIN);
    assert_eq!(ali.bakiye().harcanabilir, 0);
    assert!(!ayse.kilitler()[0].alici);

    // Yanlış sır kabul edilmez; doğru sırla bakım alımı kurar.
    assert_eq!(ali.kilit_sirri([1; 32]).err(), Some(Hata::KilitYok));
    ali.kilit_sirri(SIR).unwrap();
    let ucret = ag.z.durum().eko.ucret;
    let v = ali.bakim(&ag.z).unwrap();
    assert_eq!(v.len(), 1);
    ag.havuz.islem_ekle(&mut ag.z, v[0].clone()).unwrap();
    ag.tur(&madenci, &mut [&mut ayse, &mut ali]);
    assert_eq!(ali.bakiye().harcanabilir, 5 * COIN - ucret);
    assert_eq!(ali.bakiye().takasta, 0);
    assert_eq!(ali.kilitler()[0].bizde_bitti(), Some(true));
    // Ayşe sırrı zincirden öğrendi: Bitcoin tarafını alabilir. İade artık kurulmaz.
    assert_eq!(ayse.kilitler()[0].sir, Some(SIR));
    assert_eq!(ayse.kilitler()[0].bizde_bitti(), Some(false));
    assert_eq!(ayse.bakiye().takasta, 0);
}

#[test]
fn sure_dolunca_ayse_geri_alir_tohumdan_geri_yuklense_bile() {
    let (mut ag, ayse, mut ali, ayse_t, ih) = kur();
    let madenci = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let once = ayse.bakiye().harcanabilir;
    // Ayşe'nin cüzdanı kaybolur; 24 kelimeden geri yüklenen cüzdan kilidi zincirden bulur.
    let mut yeni = Cuzdan::new(&ayse_t, Kurallar::yerel());
    yeni.esitle(&ag.z).unwrap();
    assert_eq!(yeni.kilitler(), ayse.kilitler());
    // Diske yazılan tarama da kilitleri taşır.
    let mut acilan = Cuzdan::new(&ayse_t, Kurallar::yerel());
    acilan.tarama_yukle(&ayse.tarama_kaydet().unwrap()).unwrap();
    assert_eq!(acilan.kilitler(), ayse.kilitler());
    drop(ayse);
    while ag.z.yukseklik() + 1 < ih {
        ag.tur(&madenci, &mut [&mut yeni, &mut ali]);
        assert_eq!(yeni.kilitler()[0].harcandi, None, "süre dolmadan iade olmamalı");
    }
    // Süre doldu: bakım iadeyi kurdu, sıradaki blokta zincire girer.
    ag.tur(&madenci, &mut [&mut yeni, &mut ali]);
    ag.tur(&madenci, &mut [&mut yeni, &mut ali]);
    let ucret = ag.z.durum().eko.ucret;
    assert_eq!(yeni.kilitler()[0].bizde_bitti(), Some(true));
    assert!(yeni.bakiye().harcanabilir >= once + 5 * COIN - ucret);
    assert_eq!(yeni.bakiye().takasta, 0);
    // Ali artık alamaz: sırrı öğrense de kilit harcanmış.
    assert_eq!(ali.kilitler()[0].bizde_bitti(), Some(false));
    let _ = ali.kilit_sirri(SIR);
    assert!(ali.bakim(&ag.z).unwrap().is_empty());
}
