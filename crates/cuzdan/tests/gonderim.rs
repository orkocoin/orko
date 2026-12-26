//! Gönderim güvenliği: yeniden yayın, yenileme, iptal, çatal, yeniden açılış ve saldırgan.
//! Ana iddia: bir ödeme alıcıya **en çok bir kez** ulaşır ve para hiç kaybolmaz.

use std::sync::{Arc, OnceLock};

use wh_cuzdan::{Cuzdan, GonderimDurumu as D, Guven, Hata, Tohum};
use wh_kanit::Kanitci;
use wh_zincir::is::TestIsi;
use wh_zincir::kazici::{kaz, taslak};
use wh_zincir::tipler::{Blok, Islem};
use wh_zincir::{Hata as ZHata, Havuz, Kurallar, Sonuc, Zincir, COIN};

fn kanitci() -> Arc<Kanitci> {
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
    fn kaz(&mut self, m: &Cuzdan) -> Blok {
        self.zaman += 30;
        let on = self.z.uc();
        let mut b = taslak(&mut self.z, &self.havuz, m.odul_ic(&on), self.zaman).unwrap();
        assert!(kaz(self.z.pow(), &self.z.rx_anahtar(&on), &mut b, 10_000_000));
        self.ekle(b.clone());
        b
    }
    fn ekle(&mut self, b: Blok) {
        if let Sonuc::UcDegisti { cikan, .. } = self.z.ekle(b, self.zaman).unwrap() {
            self.havuz.uc_degisti(&mut self.z, &cikan);
        }
    }
    /// Bu zincirin `h` yüksekliğine kadar kopyası (saldırganın gizli dalı).
    fn dal(&self, h: u64) -> Ag {
        let mut y = Ag::new();
        y.zaman = self.zaman;
        for i in 1..=h {
            y.ekle(self.z.blok(&self.z.ana_kimlik(i).unwrap()).unwrap().clone());
        }
        y
    }
    /// Son `derinlik` bloğu, `sahte` işlemlerini içeren daha güçlü dalla değiştirir.
    fn geri_sar(&mut self, derinlik: u64, m: &Cuzdan, sahte: &[Islem]) {
        let mut y = self.dal(self.z.yukseklik() - derinlik);
        let mut yeni = vec![];
        while y.z.toplam_is() <= self.z.toplam_is() {
            for i in sahte {
                let _ = y.havuz.islem_ekle(&mut y.z, i.clone());
            }
            yeni.push(y.kaz(m));
        }
        self.zaman = self.zaman.max(y.zaman);
        yeni.into_iter().for_each(|b| self.ekle(b));
        assert_eq!(self.z.uc(), y.z.uc());
    }
}

struct S {
    ag: Ag,
    a: Cuzdan,
    b: Cuzdan,
    m: Cuzdan,
    ta: Tohum,
    tb: Tohum,
}

impl S {
    fn new() -> Self {
        let k = Kurallar::yerel();
        let (ta, tb) = (Tohum::yeni(), Tohum::yeni());
        let (a, b, m) = (Cuzdan::new(&ta, k.clone()), Cuzdan::new(&tb, k.clone()), Cuzdan::new(&Tohum::yeni(), k));
        let mut ag = Ag::new();
        for i in 0..4 {
            ag.kaz(if i < 2 { &a } else { &b });
        }
        for c in [&a, &b] {
            let r = c.kayit(&ag.z).unwrap();
            ag.havuz.kayit_ekle(&ag.z, r).unwrap();
        }
        for _ in 0..12 {
            ag.kaz(&m);
        }
        let mut s = S { ag, a, b, m, ta, tb };
        s.esitle();
        s
    }
    fn esitle(&mut self) {
        for c in [&mut self.a, &mut self.b, &mut self.m] {
            c.esitle(&self.ag.z).unwrap();
        }
        self.para_denetle();
    }
    /// Üç cüzdanın toplamı basılan paraya birebir eşit.
    fn para_denetle(&self) {
        let t: u64 = [&self.a, &self.b, &self.m]
            .iter()
            .map(|c| c.bakiye())
            .map(|b| b.harcanabilir + b.olgunlasmamis + b.gonderimde)
            .sum();
        assert_eq!(t, self.ag.z.durum().eko.dagitilan, "para kayboldu ya da çoğaldı");
    }
    fn kaz(&mut self, n: u64) {
        for _ in 0..n {
            self.ag.kaz(&self.m);
        }
        self.esitle();
    }
    fn havuza(&mut self, i: &Islem) -> Result<(), ZHata> {
        self.ag.havuz.islem_ekle(&mut self.ag.z, i.clone()).map(|_| ())
    }
    fn a_durum(&self, no: u64) -> D {
        self.a.gonderim_durumu(&self.ag.z, no).unwrap()
    }
}

fn ulasan(c: &Cuzdan, etiket: &str) -> usize {
    let mut e = etiket.as_bytes().to_vec();
    e.resize(128, 0);
    c.notlar().iter().filter(|n| n.not_alani[..] == e[..]).count()
}

#[test]
fn kaybolan_odeme_yeniden_yayinlanir_kilit_sureyle_acilmaz_ve_yenilenir() {
    let mut s = S::new();
    let eski = s.a.gonder(&s.ag.z, &s.b.adres(), 3 * COIN, "kira").unwrap();
    let kilit = s.a.bakiye().gonderimde;
    assert!(kilit > 0);
    // Hemen değil, birkaç blok sonra aynı işlem yeniden yayınlanır.
    s.kaz(1);
    assert!(s.a.bakim(&s.ag.z).unwrap().is_empty());
    while s.ag.z.durum().eko.ucret == eski.ucret {
        s.kaz(1);
        for i in s.a.bakim(&s.ag.z).unwrap() {
            assert!(i == eski || i.ucret != eski.ucret);
        }
    }
    // Çapa penceresi (20 blok) çoktan dolsa da kilit açılmaz: yoksa kullanıcı başka notla
    // yeniden öder ve zincir geri dönerse iki kez ödemiş olurdu.
    s.kaz(25);
    assert_eq!(s.a.bakiye().gonderimde, kilit);
    assert_eq!(s.havuza(&eski), Err(ZHata::CapaGecersiz));
    let v = s.a.bakim(&s.ag.z).unwrap();
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].nf, eski.nf, "yeni sürüm aynı notları harcar");
    assert_eq!(s.a_durum(1), D::Bekliyor);
    s.havuza(&v[0]).unwrap();
    s.kaz(1);
    assert_eq!(s.a_durum(1), D::Odendi { onay: 1 });
    assert_eq!(ulasan(&s.b, "kira"), 1);
    assert!(s.a.bakim(&s.ag.z).unwrap().is_empty());
    assert_eq!(s.a.iptal(&s.ag.z, 1).err(), Some(Hata::ZatenZincirde));
}

#[test]
fn iptal_ile_odemeden_yalniz_biri_girer() {
    // İptal kazanır.
    let mut s = S::new();
    let once = s.a.bakiye().harcanabilir;
    let o = s.a.gonder(&s.ag.z, &s.b.adres(), 3 * COIN, "x").unwrap();
    let p = s.a.iptal(&s.ag.z, 1).unwrap();
    assert_eq!(s.a_durum(1), D::IptalBekliyor);
    assert!(s.a.bakiye().gonderimde > 0, "iptal zincire girmeden para serbest değil");
    assert_eq!(s.a.iptal(&s.ag.z, 1).unwrap(), p, "ikinci istek yeni sürüm üretmez");
    s.havuza(&p).unwrap();
    s.kaz(1);
    assert_eq!(s.a_durum(1), D::IptalEdildi { onay: 1 });
    assert_eq!(s.a.bakiye().harcanabilir, once - p.ucret);
    assert_eq!(s.havuza(&o), Err(ZHata::CiftHarcama));
    assert_eq!(ulasan(&s.b, "x"), 0);
    // Ödeme kazanır.
    let mut s = S::new();
    let o = s.a.gonder(&s.ag.z, &s.b.adres(), 3 * COIN, "x").unwrap();
    s.havuza(&o).unwrap();
    let p = s.a.iptal(&s.ag.z, 1).unwrap();
    assert_eq!(s.havuza(&p), Err(ZHata::CiftHarcama), "başkasının havuzunda ilk gelen kalır");
    s.kaz(1);
    assert_eq!(s.a_durum(1), D::Odendi { onay: 1 });
    assert_eq!(ulasan(&s.b, "x"), 1);
    assert_eq!(s.a.iptal(&s.ag.z, 99).err(), Some(Hata::GonderimYok));
}

#[test]
fn catalda_dusen_odeme_ve_ona_dayanan_odeme_kendiliginden_onarilir() {
    let mut s = S::new();
    let o = s.a.gonder(&s.ag.z, &s.b.adres(), 9 * COIN / 2, "ab").unwrap();
    s.havuza(&o).unwrap();
    s.kaz(1);
    assert_eq!(s.b.gelenler(&s.ag.z).len(), 1);
    // B gelen taze parayı da katıp A'ya öder (en büyük iki not: 4,5 + 4,29).
    let o2 = s.b.gonder(&s.ag.z, &s.a.adres(), 8 * COIN, "ba").unwrap();
    s.havuza(&o2).unwrap();
    s.kaz(1);
    assert_eq!((ulasan(&s.b, "ab"), ulasan(&s.a, "ba")), (1, 1));
    // Üç blokluk çatal ikisini de düşürür (saldırgan dalına koymaz).
    s.ag.geri_sar(3, &s.m, &[]);
    s.esitle();
    assert_eq!((ulasan(&s.b, "ab"), ulasan(&s.a, "ba")), (0, 0));
    assert_eq!(s.b.geri_alinanlar().len(), 1, "alıcı uyarılır");
    assert_eq!(s.b.gonderim_durumu(&s.ag.z, 1), Some(D::KaynakYok));
    for _ in 0..12 {
        for i in s.a.bakim(&s.ag.z).unwrap().into_iter().chain(s.b.bakim(&s.ag.z).unwrap()) {
            let _ = s.havuza(&i);
        }
        s.kaz(1);
    }
    assert_eq!((ulasan(&s.b, "ab"), ulasan(&s.a, "ba")), (1, 1));
    assert!(s.b.geri_alinanlar().is_empty());
    assert!(matches!(s.b.gonderim_durumu(&s.ag.z, 1), Some(D::Odendi { .. })));
}

#[test]
fn defter_kapanip_acilinca_korunur_ve_oynanamaz() {
    let mut s = S::new();
    let o = s.a.gonder(&s.ag.z, &s.b.adres(), 3 * COIN, "gizli-not").unwrap();
    let d = s.a.defter_kaydet().unwrap();
    assert!(!d.windows(9).any(|w| w == b"gizli-not"), "defter diskte açık durmaz");
    let ac = |t: &Tohum, d: &[u8]| {
        let mut c = Cuzdan::new(t, Kurallar::yerel());
        c.defter_yukle(d).map(|_| c)
    };
    let mut c = ac(&s.ta, &d).unwrap();
    c.esitle(&s.ag.z).unwrap();
    assert_eq!(c.bakiye(), s.a.bakiye(), "kilit yeniden açılışta sürer");
    assert_eq!(c.bakim(&s.ag.z).unwrap(), vec![o.clone()]);
    assert_eq!(ac(&s.tb, &d).err(), Some(Hata::DefterBozuk));
    for x in [0, 5, 20, d.len() - 1] {
        let mut b = d.clone();
        b[x] ^= 1;
        assert_eq!(ac(&s.ta, &b).err(), Some(Hata::DefterBozuk));
    }
    assert_eq!(ac(&s.ta, &d[..10]).err(), Some(Hata::DefterBozuk));
    assert_eq!(c.defter_yukle(&d).err(), Some(Hata::DefterGec));
    // Kapalıyken zincire girdiyse açılışta bulunur.
    s.havuza(&o).unwrap();
    s.kaz(2);
    let mut c = ac(&s.ta, &d).unwrap();
    c.esitle(&s.ag.z).unwrap();
    assert_eq!(c.gonderim_durumu(&s.ag.z, 1), Some(D::Odendi { onay: 2 }));
}

#[test]
fn ayni_tohumlu_baska_cihaz_harcarsa_odendi_denmez() {
    let mut s = S::new();
    let mut a2 = Cuzdan::new(&s.ta, Kurallar::yerel());
    a2.esitle(&s.ag.z).unwrap();
    s.a.gonder(&s.ag.z, &s.b.adres(), 3 * COIN, "bir").unwrap();
    let o = a2.gonder(&s.ag.z, &s.b.adres(), 3 * COIN, "iki").unwrap();
    s.havuza(&o).unwrap();
    s.kaz(1);
    assert_eq!(s.a_durum(1), D::BaskaYerdeHarcandi { onay: 1 });
    assert_eq!((ulasan(&s.b, "bir"), ulasan(&s.b, "iki")), (0, 1));
}

#[test]
fn gelen_odeme_once_bekliyor_sonra_guvenli_sonra_kesin() {
    let mut s = S::new();
    let o = s.a.gonder(&s.ag.z, &s.b.adres(), COIN / 10, "kahve").unwrap();
    let g = s.b.bekleyen_gelen(&o);
    assert_eq!((g.len(), g[0].tutar, g[0].guven), (1, COIN / 10, Guven::Bekliyor));
    assert!(s.a.bekleyen_gelen(&o).is_empty(), "para üstü gelen ödeme sayılmaz");
    assert!(s.m.bekleyen_gelen(&o).is_empty());
    let once = s.b.bakiye().harcanabilir;
    // Zarfta yalan tutar: bekleyen ödeme de taahhütle denetlenir.
    let mut y = o.clone();
    y.cm[0] = y.cm[1];
    assert!(s.b.bekleyen_gelen(&y).is_empty());
    s.havuza(&o).unwrap();
    assert_eq!(s.b.bakiye().harcanabilir, once);
    for (onay, guven) in [(1, Guven::Onaylaniyor), (2, Guven::Guvenli), (10, Guven::Guvenli), (11, Guven::Kesin)] {
        while s.b.gelenler(&s.ag.z).first().map_or(0, |g| g.onay) < onay {
            s.kaz(1);
        }
        assert_eq!(s.b.gelenler(&s.ag.z)[0].guven, guven, "{onay} onay");
    }
    assert!(s.a.gelenler(&s.ag.z).is_empty());
    // Onay tutarla büyür, geri alma sınırında durur.
    let v = Cuzdan::new(&s.ta, Kurallar::ana());
    assert_eq!([COIN / 10, 3 * COIN, 100 * COIN, 1_000_000 * COIN].map(|t| v.onerilen_onay(t)), [2, 10, 47, 121]);
}

#[test]
fn catal_alarminda_odeme_guvenli_gorunmez_derin_catalda_yeni_odeme_durur() {
    let mut s = S::new();
    let ayrilma = s.ag.z.yukseklik();
    let o = s.a.gonder(&s.ag.z, &s.b.adres(), COIN / 10, "x").unwrap();
    s.havuza(&o).unwrap();
    s.kaz(4);
    assert_eq!(s.b.gelenler(&s.ag.z)[0].guven, Guven::Guvenli);
    // Rakip dal ödemeden önce ayrılmış, henüz geride: zincir değişmez ama ödeme tehlikede.
    let mut y = s.ag.dal(ayrilma);
    for _ in 0..3 {
        let b = y.kaz(&s.m);
        s.ag.zaman = s.ag.zaman.max(y.zaman);
        s.ag.ekle(b);
    }
    s.esitle();
    assert_eq!(s.b.gelenler(&s.ag.z)[0].guven, Guven::Tehlikede);
    // Ana zincir arayı açınca alarm söner.
    s.kaz(6);
    assert_eq!(s.b.gelenler(&s.ag.z)[0].guven, Guven::Guvenli);
    // Sınırdan derin ve daha güçlü rakip: geçilmez, ama yeni ödeme de yapılmaz.
    s.kaz(2);
    assert_eq!(s.b.gelenler(&s.ag.z)[0].guven, Guven::Kesin);
    s.b.gonder(&s.ag.z, &s.a.adres(), COIN, "").unwrap();
    let uc = s.ag.z.uc();
    while y.z.toplam_is() <= s.ag.z.toplam_is() {
        let b = y.kaz(&s.m);
        s.ag.zaman = s.ag.zaman.max(y.zaman);
        s.ag.ekle(b);
    }
    assert_eq!(s.ag.z.uc(), uc);
    assert_eq!(s.b.gelenler(&s.ag.z)[0].guven, Guven::Tehlikede);
    assert_eq!(s.a.gonder(&s.ag.z, &s.b.adres(), COIN, "").err(), Some(Hata::AgBolunmus));
    assert_eq!(s.b.birlestir(&s.ag.z).err(), Some(Hata::AgBolunmus));
    s.b.iptal(&s.ag.z, 1).unwrap();
}

// ------------------------------------------------------------------ kaos

#[test]
fn tarama_kaydi_gizli_oynanamaz_ve_yalniz_kendi_cuzdanina_yuklenir() {
    let mut s = S::new();
    let o = s.b.gonder(&s.ag.z, &s.a.adres(), 2 * COIN, "gizli-not").unwrap();
    s.havuza(&o).unwrap();
    s.kaz(1);
    let o = s.a.gonder(&s.ag.z, &s.b.adres(), COIN, "x").unwrap();
    s.havuza(&o).unwrap();
    s.kaz(1);
    let (d, t) = (s.a.defter_kaydet().unwrap(), s.a.tarama_kaydet().unwrap());
    assert!(!t.windows(9).any(|w| w == b"gizli-not"));
    let ac = |th: &Tohum, k: Kurallar, t: &[u8]| {
        let mut c = Cuzdan::new(th, k);
        if th.bayt() == s.ta.bayt() {
            c.defter_yukle(&d).unwrap();
        }
        let r = c.tarama_yukle(t);
        (c, r)
    };
    let (c, r) = ac(&s.ta, Kurallar::yerel(), &t);
    r.unwrap();
    assert_eq!((c.yukseklik(), c.bakiye()), (s.a.yukseklik(), s.a.bakiye()));
    assert_eq!(c.gonderim_durumu(&s.ag.z, 1), Some(D::Odendi { onay: 1 }));
    assert_eq!(c.gelenler(&s.ag.z), s.a.gelenler(&s.ag.z));
    // Başka tohum, başka ağ, bozuk bayt: yüklenmez ve cüzdan taramaya hazır kalır.
    assert!(ac(&s.tb, Kurallar::yerel(), &t).1.is_err());
    let baska = Kurallar { genesis_zaman: 5, ..Kurallar::yerel() };
    assert!(ac(&s.ta, baska, &t).1.is_err());
    for x in [0, 6, t.len() / 2, t.len() - 1] {
        let mut b = t.clone();
        b[x] ^= 1;
        let (mut c, r) = ac(&s.ta, Kurallar::yerel(), &b);
        assert_eq!(r, Err(Hata::DefterBozuk));
        c.esitle(&s.ag.z).unwrap();
        assert_eq!(c.bakiye(), s.a.bakiye());
    }
}

#[test]
fn diske_yazilamayan_odeme_geri_alinir_kilit_kalmaz() {
    let mut s = S::new();
    let once = s.a.bakiye();
    let ani = s.a.defter_ani();
    s.a.gonder(&s.ag.z, &s.b.adres(), COIN, "").unwrap();
    assert_ne!(s.a.bakiye(), once);
    s.a.defter_don(ani);
    assert_eq!(s.a.bakiye(), once);
    assert!(s.a.bakim(&s.ag.z).unwrap().is_empty(), "geri alınan ödeme sonradan yayınlanmamalı");
}

struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
}

/// Saldırgan: üretilmiş her işlem sürümünü saklar, istediği an yollar, kendi dalına koyar,
/// son 10 bloğa kadar zinciri geri sarar, yayınları yutar. Cüzdanlar rastgele kapanıp açılır.
fn kaos(tohum: u64) {
    let adim = std::env::var("KAOS_ADIM").ok().and_then(|x| x.parse().ok()).unwrap_or(30);
    let tohum = tohum + std::env::var("KAOS_TOHUM").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    let mut r = Rng(tohum);
    let mut s = S::new();
    let mut hepsi: Vec<Islem> = vec![];
    // (gönderen A mı, gönderim no, etiket)
    let mut odemeler: Vec<(bool, u64, String)> = vec![];
    let (mut sarma, mut iptal, mut acilis, mut kayitli) = (0, 0, 0, 0);
    let mut tarama: [Option<Vec<u8>>; 2] = [None, None];
    for t in 0..adim {
        let mut yeni: Vec<Islem> = vec![];
        let a_mi = r.n(2) == 0;
        match r.n(10) {
            0..=3 => {
                let etiket = format!("odeme-{t}");
                let tutar = COIN / 4 + (r.n(300) as u64) * COIN / 100;
                let (g, al) = if a_mi { (&mut s.a, &s.b) } else { (&mut s.b, &s.a) };
                if let Ok(i) = g.gonder(&s.ag.z, &al.adres(), tutar, &etiket) {
                    odemeler.push((a_mi, g.gonderimler().last().unwrap().no, etiket));
                    yeni.push(i);
                }
            }
            4 | 5 if !odemeler.is_empty() => {
                // Sonuçlanmamış ödemeleri hedefle; yoksa herhangi birini.
                let acik: Vec<_> = odemeler
                    .iter()
                    .filter(|(a, no, _)| {
                        let g = if *a { &s.a } else { &s.b };
                        matches!(g.gonderim_durumu(&s.ag.z, *no), Some(D::Bekliyor | D::KaynakYok))
                    })
                    .cloned()
                    .collect();
                let aday = if acik.is_empty() { &odemeler } else { &acik };
                let (a_mi, no, _) = aday[r.n(aday.len())].clone();
                let g = if a_mi { &mut s.a } else { &mut s.b };
                if let Ok(i) = g.iptal(&s.ag.z, no) {
                    if r.n(2) == 0 {
                        s.ag.havuz.cakisani_cikar(&i);
                    }
                    iptal += 1;
                    yeni.push(i);
                }
            }
            6 => {
                let g = if a_mi { &mut s.a } else { &mut s.b };
                yeni.extend(g.birlestir(&s.ag.z));
            }
            7 => {
                let (g, th) = if a_mi { (&mut s.a, &s.ta) } else { (&mut s.b, &s.tb) };
                let d = g.defter_kaydet().unwrap();
                let mut taze = Cuzdan::new(th, Kurallar::yerel());
                taze.defter_yukle(&d).unwrap();
                taze.esitle(&s.ag.z).unwrap();
                *g = Cuzdan::new(th, Kurallar::yerel());
                g.defter_yukle(&d).unwrap();
                // Tarama kaydı bayat olabilir (zincir o zamandan beri geri sarılmış olabilir).
                if let Some(k) = &tarama[a_mi as usize] {
                    g.tarama_yukle(k).unwrap();
                    kayitli += 1;
                }
                if g.esitle(&s.ag.z) == Err(Hata::DerinGeriDonus) {
                    g.bastan();
                    g.esitle(&s.ag.z).unwrap();
                }
                // Kayıttan açılan cüzdan, zinciri baştan okuyanla aynı şeyi görmeli.
                assert_eq!(g.bakiye(), taze.bakiye());
                assert_eq!(g.notlar(), taze.notlar());
                for x in g.gonderimler() {
                    assert_eq!(g.gonderim_durumu(&s.ag.z, x.no), taze.gonderim_durumu(&s.ag.z, x.no));
                }
                acilis += 1;
            }
            _ => {
                let sahte: Vec<Islem> = (0..4).filter(|_| !hepsi.is_empty()).map(|_| hepsi[r.n(hepsi.len())].clone()).collect();
                s.ag.geri_sar(1 + r.n(10) as u64, &s.m, &sahte);
                sarma += 1;
            }
        }
        s.esitle();
        yeni.extend(s.a.bakim(&s.ag.z).unwrap());
        yeni.extend(s.b.bakim(&s.ag.z).unwrap());
        for i in &yeni {
            if r.n(10) < 4 {
                let _ = s.havuza(i);
            }
        }
        hepsi.extend(yeni);
        for _ in 0..2 {
            if !hepsi.is_empty() {
                let i = hepsi[r.n(hepsi.len())].clone();
                let _ = s.havuza(&i);
            }
        }
        if r.n(3) > 0 {
            s.kaz(1);
        }
        if r.n(4) == 0 {
            tarama = [Some(s.b.tarama_kaydet().unwrap()), Some(s.a.tarama_kaydet().unwrap())];
        }
        denetle(&s, &odemeler);
    }
    // Saldırı durunca her şey kendiliğinden sonuca varır.
    for _ in 0..40 {
        for i in s.a.bakim(&s.ag.z).unwrap().into_iter().chain(s.b.bakim(&s.ag.z).unwrap()) {
            s.ag.havuz.cakisani_cikar(&i);
            let _ = s.havuza(&i);
        }
        s.kaz(1);
        denetle(&s, &odemeler);
    }
    let (mut odendi, mut iptal_oldu, mut kaynaksiz) = (0, 0, 0);
    for (c, ad) in [(&s.a, "A"), (&s.b, "B")] {
        for g in c.gonderimler() {
            match c.gonderim_durumu(&s.ag.z, g.no).unwrap() {
                D::Odendi { .. } => odendi += 1,
                D::IptalEdildi { .. } => iptal_oldu += 1,
                // Dayandığı ödeme iptal edilmişse bu ödeme hiç yapılamaz.
                D::KaynakYok => kaynaksiz += 1,
                d => panic!("tohum {tohum}: {ad} {} sonuçlanmadı: {d:?}", g.no),
            }
        }
    }
    println!(
        "tohum {tohum}: {} ödeme, {} işlem sürümü, {sarma} geri sarma, {iptal} iptal denemesi, {acilis} yeniden açılış ({kayitli} kayıttan) → {odendi} ödendi, {iptal_oldu} iptal, {kaynaksiz} kaynaksız",
        odemeler.len(), hepsi.len()
    );
}

fn denetle(s: &S, odemeler: &[(bool, u64, String)]) {
    for (a_mi, no, e) in odemeler {
        let (g, al) = if *a_mi { (&s.a, &s.b) } else { (&s.b, &s.a) };
        let n = ulasan(al, e);
        assert!(n <= 1, "{e} iki kez ödendi");
        let odendi = matches!(g.gonderim_durumu(&s.ag.z, *no), Some(D::Odendi { .. }));
        assert_eq!(odendi, n == 1, "{e}: gönderenin gördüğü durum gerçekle tutmuyor");
    }
}

#[test]
fn kaos_1() {
    kaos(1);
}
#[test]
fn kaos_2() {
    kaos(2);
}
#[test]
fn kaos_3() {
    kaos(3);
}
#[test]
fn kaos_4() {
    kaos(4);
}
