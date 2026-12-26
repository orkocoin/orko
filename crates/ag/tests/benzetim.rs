//! Bellekte ağ benzetimi: gerçek bağlantı yok, düğümler aynı süreçte, mesajlar bayt olarak
//! (kodlanıp çözülerek) taşınır. Zaman benzetilir.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, OnceLock};

use wh_ag::dugum::YASAK_PUANI;
use wh_ag::mesaj::{Merhaba, YeniBlok, PROTOKOL_SURUMU};
use wh_ag::{Dugum, Eylem, EsNo, Mesaj};
use wh_cuzdan::{Cuzdan, Tohum};
use wh_depo::{Depo, Saklama};
use wh_kanit::Kanitci;
use wh_zincir::is::TestIsi;
use wh_zincir::kazici::{kaz, taslak};
use wh_zincir::{Kurallar, Zincir, COIN};

fn kanitci() -> Arc<Kanitci> {
    static K: OnceLock<Arc<Kanitci>> = OnceLock::new();
    K.get_or_init(|| Arc::new(Kanitci::new())).clone()
}

fn zincir() -> Zincir {
    Zincir::kanitciyla(Kurallar::yerel(), Arc::new(TestIsi), kanitci())
}

struct Benzetim {
    d: Vec<Dugum>,
    /// (düğüm, eş no) → (karşı düğüm, karşıdaki eş no)
    bag: HashMap<(usize, EsNo), (usize, EsNo)>,
    sonraki: EsNo,
    simdi: u64,
    kuyruk: VecDeque<(usize, EsNo, Vec<u8>)>,
    /// Ayrık gruplar: farklı gruptaki düğümler bağlanamaz.
    grup: Vec<u8>,
    /// Mesaj türü → sayı (gönderilen).
    sayac: HashMap<u8, usize>,
    /// (gönderen düğüm, mesaj türü) → sayı.
    gonderen: HashMap<(usize, u8), usize>,
    /// Sap mesajlarını yutan kötü aktarıcı benzetimi.
    sap_yut: bool,
}

impl Benzetim {
    fn new(n: usize) -> Self {
        let simdi = Kurallar::yerel().genesis_zaman;
        let d = (0..n)
            .map(|i| {
                let mut d = Dugum::new(zincir(), None, simdi);
                d.benim_adres = Some(format!("d{i}"));
                if i != 0 {
                    d.defter.ekle("d0", "tohum");
                }
                d
            })
            .collect();
        Self {
            d,
            bag: HashMap::new(),
            sonraki: 1,
            simdi,
            kuyruk: VecDeque::new(),
            grup: vec![0; n],
            sayac: HashMap::new(),
            gonderen: HashMap::new(),
            sap_yut: false,
        }
    }

    fn kopar(&mut self, i: usize, es: EsNo) {
        if let Some((j, es2)) = self.bag.remove(&(i, es)) {
            self.bag.remove(&(j, es2));
            self.d[j].koptu(es2);
        }
    }

    /// Bütün eylemler ve mesajlar bitene kadar çalıştırır.
    fn calistir(&mut self) {
        loop {
            let mut is_var = false;
            for i in 0..self.d.len() {
                while let Some(e) = self.d[i].eylem() {
                    is_var = true;
                    match e {
                        Eylem::Gonder(es, b) => {
                            *self.sayac.entry(b[0]).or_default() += 1;
                            *self.gonderen.entry((i, b[0])).or_default() += 1;
                            if self.sap_yut && (b[0] == 15 || b[0] == 16) {
                                continue;
                            }
                            if let Some(&(j, es2)) = self.bag.get(&(i, es)) {
                                self.kuyruk.push_back((j, es2, b));
                            }
                        }
                        Eylem::Kes(es) => self.kopar(i, es),
                        Eylem::Baglan(adres) => {
                            let j: usize = adres[1..].parse().unwrap();
                            if self.grup[i] != self.grup[j] || i == j {
                                self.d[i].baglanamadi(&adres);
                                continue;
                            }
                            let (a, b) = (self.sonraki, self.sonraki + 1);
                            self.sonraki += 2;
                            if !self.d[j].baglandi(b, false, None, self.simdi) {
                                self.d[i].baglanamadi(&adres);
                                continue;
                            }
                            self.bag.insert((i, a), (j, b));
                            self.bag.insert((j, b), (i, a));
                            if !self.d[i].baglandi(a, true, Some(adres), self.simdi) {
                                self.kopar(j, b);
                            }
                        }
                    }
                }
            }
            while let Some((j, es, b)) = self.kuyruk.pop_front() {
                is_var = true;
                let simdi = self.simdi;
                self.d[j].mesaj(es, &b, simdi);
            }
            if !is_var {
                break;
            }
        }
    }

    fn tik(&mut self, saniye: u64) {
        self.simdi += saniye;
        for i in 0..self.d.len() {
            let s = self.simdi;
            self.d[i].tik(s);
        }
        self.calistir();
    }

    fn kaz(&mut self, i: usize, madenci: &Cuzdan) {
        self.simdi += 30;
        let d = &mut self.d[i];
        let onceki = d.z.uc();
        let mut b = taslak(&mut d.z, &d.havuz, madenci.odul_ic(&onceki), self.simdi).unwrap();
        assert!(kaz(d.z.pow(), &d.z.rx_anahtar(&onceki), &mut b, 1_000_000));
        d.yerel_blok(b, self.simdi).unwrap();
        self.calistir();
    }

    /// Grupları birbirinden ayırır (bağlantılar kopar).
    fn ayir(&mut self, grup: &[u8]) {
        self.grup = grup.to_vec();
        let kopacak: Vec<(usize, EsNo)> =
            self.bag.iter().filter(|((i, _), (j, _))| grup[*i] != grup[*j]).map(|(k, _)| *k).collect();
        for (i, es) in kopacak {
            if self.bag.contains_key(&(i, es)) {
                self.d[i].koptu(es);
                self.kopar(i, es);
            }
        }
    }

    /// Koşul sağlanana kadar 10'ar saniye ilerletir; geçen süreyi döndürür.
    fn bekle(&mut self, adim: &str, mut kosul: impl FnMut(&Self) -> bool) -> u64 {
        let bas = self.simdi;
        for _ in 0..30 {
            if kosul(self) {
                return self.simdi - bas;
            }
            self.tik(10);
        }
        panic!("olmadı: {adim}");
    }

    fn uclar(&self) -> HashSet<[u8; 32]> {
        self.d.iter().map(|d| d.z.uc()).collect()
    }
}

#[test]
fn bes_dugum_birbirini_bulur_ve_esitlenir_eski_bloklar_diskten_sunulur() {
    let mut a = Benzetim::new(5);
    // d0 bellekte az blok tutar, eskileri diskten sunar.
    eski_klasorleri_sil("wh3-ag-esit-");
    let klasor = std::env::temp_dir().join(format!("wh3-ag-esit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&klasor);
    a.d[0].depo = Some(Depo::ac(&klasor, &Kurallar::yerel(), Saklama::NORMAL).unwrap());
    let sinir = a.d[0].z.k.geri_alma + 1;
    a.d[0].z.bellek_siniri(sinir);
    let madenci = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..40 {
        a.kaz(0, &madenci);
    }
    assert!(a.d[0].z.blok(&a.d[0].z.ana_kimlik(3).unwrap()).is_none(), "eski blok bellekte olmamalı");
    for _ in 0..10 {
        a.tik(10);
    }
    assert_eq!(a.uclar().len(), 1, "hepsi aynı uçta olmalı");
    assert_eq!(a.d[4].z.yukseklik(), 40);
    // Adres yayılımı: herkes yalnız d0'ı biliyordu, şimdi birden çok eşe bağlı.
    for (i, d) in a.d.iter().enumerate().take(5).skip(1) {
        assert!(d.esler().len() >= 3, "d{i} yalnız {} eşe bağlı", d.esler().len());
    }
    // Yeni blok bütün ağa yayılır.
    a.kaz(3, &madenci);
    assert_eq!(a.uclar().len(), 1);
    assert_eq!(a.d[0].z.yukseklik(), 41);
}

#[test]
fn ayrilan_ag_birlesince_cok_isli_dal_kazanir() {
    let mut a = Benzetim::new(4);
    let m = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..5 {
        a.kaz(0, &m);
    }
    for _ in 0..10 {
        a.tik(10);
    }
    assert_eq!(a.uclar().len(), 1);
    a.ayir(&[0, 0, 1, 1]);
    for _ in 0..3 {
        a.kaz(0, &m);
    }
    for _ in 0..6 {
        a.kaz(2, &m);
    }
    assert_eq!(a.uclar().len(), 2);
    let kazanan = a.d[2].z.uc();
    a.ayir(&[0, 0, 0, 0]);
    // d0 ve d1 yalnız birbirini ve d0'ı biliyor olabilir; d2'yi bilen var mı?
    a.d[0].defter.ekle("d2", "el");
    a.d[1].defter.ekle("d3", "el");
    for _ in 0..12 {
        a.tik(10);
    }
    assert_eq!(a.uclar(), HashSet::from([kazanan]));
}

#[test]
fn islem_ve_kayit_yayilir_blok_sikistirilmis_gelir() {
    let mut a = Benzetim::new(4);
    let mut x = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let mut y = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..7 {
        a.kaz(0, &x);
    }
    for _ in 0..10 {
        a.tik(10);
    }
    let r = y.kayit(&a.d[1].z).unwrap();
    a.d[1].yerel_kayit(r).unwrap();
    a.calistir();
    a.bekle("kayıt herkese ulaşmalı", |a| a.d.iter().all(|d| d.havuz.kayit_sayisi() == 1));
    a.kaz(2, &x);
    assert!(a.d.iter().all(|d| d.havuz.kayit_sayisi() == 0));
    x.esitle(&a.d[0].z).unwrap();
    let i = x.gonder(&a.d[0].z, &y.adres(), 3 * COIN, "selam").unwrap();
    a.d[0].yerel_islem(i).unwrap();
    a.calistir();
    a.bekle("işlem herkese ulaşmalı", |a| a.d.iter().all(|d| d.havuz.islem_sayisi() == 1));
    let tam_blok_once = a.sayac.get(&4).copied().unwrap_or(0);
    a.kaz(3, &x);
    assert_eq!(a.uclar().len(), 1);
    assert!(a.d.iter().all(|d| d.havuz.islem_sayisi() == 0));
    assert_eq!(a.sayac.get(&4).copied().unwrap_or(0), tam_blok_once, "işlemler havuzda vardı; tam blok gerekmemeli");
    y.esitle(&a.d[3].z).unwrap();
    assert_eq!(y.bakiye().harcanabilir, 3 * COIN);
}

#[test]
fn kendi_kaydi_once_tek_ese_gizli_aktarilir_yutulursa_kendimiz_duyururuz() {
    let mut a = Benzetim::new(6);
    let m = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..7 {
        a.kaz(0, &m);
    }
    for _ in 0..10 {
        a.tik(10);
    }
    assert_eq!(a.uclar().len(), 1);

    // 1) Dürüst ağ: kaynak yalnız TEK bir sap mesajı yollar; kimseye duyuru yapmaz.
    let y = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let r = y.kayit(&a.d[3].z).unwrap();
    let duyuru_once = a.gonderen.get(&(3, 7)).copied().unwrap_or(0);
    a.d[3].yerel_kayit(r).unwrap();
    assert_eq!(a.d[3].sap_sayisi(), 1);
    assert_eq!(a.d[3].havuz.kayit_sayisi(), 0, "kaynak kendi kaydını havuza koyup duyurmaz");
    // Kaynağın ilk yolladığı tek şey sap mesajı.
    let mut ilk = vec![];
    while let Some(e) = a.d[3].eylem() {
        if let Eylem::Gonder(es, b) = &e {
            ilk.push((*es, b[0]));
        }
    }
    assert_eq!(ilk.len(), 1, "yalnız bir eşe: {ilk:?}");
    assert_eq!(ilk[0].1, 16);
    assert_eq!(a.gonderen.get(&(3, 7)).copied().unwrap_or(0), duyuru_once);
    let (es, tur) = ilk[0];
    let b = Mesaj::SapKayit(Box::new(y.kayit(&a.d[3].z).unwrap())).kodla();
    assert_eq!(tur, b[0]);
    let &(j, es2) = a.bag.get(&(3, es)).unwrap();
    a.d[j].mesaj(es2, &b, a.simdi);
    a.calistir();
    a.bekle("kayıt sonunda herkese yayılır", |a| a.d.iter().all(|d| d.havuz.kayit_sayisi() == 1));
    a.kaz(0, &m);
    assert!(a.d.iter().all(|d| d.havuz.kayit_sayisi() == 0));

    // 2) Kötü aktarıcı sap mesajını yutar: kaynak ambargo dolunca kendisi duyurur.
    a.sap_yut = true;
    let y2 = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let r = y2.kayit(&a.d[4].z).unwrap();
    a.d[4].yerel_kayit(r).unwrap();
    a.calistir();
    assert!(a.d.iter().all(|d| d.havuz.kayit_sayisi() == 0), "yutuldu");
    let gecen = a.bekle("yutulan kayıt yine yayılır", |a| a.d.iter().all(|d| d.havuz.kayit_sayisi() == 1));
    assert!(gecen >= 30, "ambargo dolmadan duyurulmamalı ({gecen} sn)");
}

/// Elle sürülen sahte eş.
fn gonder(d: &mut Dugum, es: EsNo, m: &Mesaj, simdi: u64) {
    d.mesaj(es, &m.kodla(), simdi);
}

fn kesildi_mi(d: &mut Dugum, es: EsNo) -> bool {
    let mut k = false;
    while let Some(e) = d.eylem() {
        if e == Eylem::Kes(es) {
            k = true;
        }
    }
    k
}

fn merhaba(d: &Dugum, is: u64) -> Mesaj {
    Mesaj::Merhaba(Merhaba {
        surum: PROTOKOL_SURUMU,
        ag: d.z.k.ag_kimligi,
        yukseklik: 0,
        toplam_is: is.into(),
        uc: [0; 32],
        arsiv: false,
    })
}

#[test]
fn kotu_esler_yasaklanir_yarislar_cezalandirilmaz() {
    let mut a = Benzetim::new(1);
    let m = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..7 {
        a.kaz(0, &m);
    }
    let s = a.simdi;
    let d = &mut a.d[0];

    // 1) Çözülemeyen bayt.
    assert!(d.baglandi(100, false, Some("kotu1".into()), s));
    d.mesaj(100, &[0xEE, 1, 2], s);
    assert!(kesildi_mi(d, 100) && d.yasakli_mi("kotu1"));
    assert!(!d.baglandi(101, true, Some("kotu1".into()), s), "yasaklı adrese bağlanılmaz");

    // 2) Merhaba'dan önce başka mesaj.
    assert!(d.baglandi(102, false, Some("kotu2".into()), s));
    gonder(d, 102, &Mesaj::Ping(1), s);
    assert!(kesildi_mi(d, 102));

    // 3) Geçersiz blok (durum kökü bozuk) sıkıştırılmış blok olarak.
    assert!(d.baglandi(103, false, Some("kotu3".into()), s));
    gonder(d, 103, &merhaba(d, 0), s);
    let onceki = d.z.uc();
    let mut b = taslak(&mut d.z, &d.havuz, m.odul_ic(&onceki), s + 30).unwrap();
    b.baslik.durum_kok[0] ^= 1;
    assert!(kaz(d.z.pow(), &d.z.rx_anahtar(&onceki), &mut b, 1_000_000));
    gonder(d, 103, &Mesaj::YeniBlok(Box::new(YeniBlok::blok(&b))), s + 30);
    assert!(kesildi_mi(d, 103) && d.yasakli_mi("kotu3"));

    // 4) Kanıtı bozuk işlem.
    let tohum = Tohum::yeni();
    let mut x = Cuzdan::new(&tohum, Kurallar::yerel());
    let mut x2 = Cuzdan::new(&tohum, Kurallar::yerel());
    let y = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let mut t = s + 30;
    let blok = |d: &mut Dugum, t: &mut u64| {
        *t += 30;
        let onceki = d.z.uc();
        let mut b = taslak(&mut d.z, &d.havuz, x.odul_ic(&onceki), *t).unwrap();
        assert!(kaz(d.z.pow(), &d.z.rx_anahtar(&onceki), &mut b, 1_000_000));
        d.yerel_blok(b, *t).unwrap();
    };
    for _ in 0..6 {
        blok(d, &mut t);
    }
    let r = y.kayit(&d.z).unwrap();
    d.yerel_kayit(r).unwrap();
    blok(d, &mut t);
    while d.eylem().is_some() {}
    x.esitle(&d.z).unwrap();
    x2.esitle(&d.z).unwrap();
    let i = x.gonder(&d.z, &y.adres(), COIN, "").unwrap();
    let mut bozuk = i.clone();
    let n = bozuk.kanit.len();
    bozuk.kanit[n / 2] ^= 1;
    assert!(d.baglandi(104, false, Some("kotu4".into()), t));
    gonder(d, 104, &merhaba(d, 0), t);
    gonder(d, 104, &Mesaj::Islem(Box::new(bozuk.clone())), t);
    assert!(kesildi_mi(d, 104) && d.yasakli_mi("kotu4"));
    assert!(d.baglandi(108, false, Some("kotu5".into()), t));
    gonder(d, 108, &merhaba(d, 0), t);
    let mut bozuk2 = bozuk;
    bozuk2.kanit[n / 3] ^= 1;
    gonder(d, 108, &Mesaj::SapIslem(Box::new(bozuk2)), t);
    assert!(kesildi_mi(d, 108) && d.yasakli_mi("kotu5"), "gizli aktarımla gelen bozuk kanıt da yasaklanır");

    // 5) Dürüst yarış: aynı notu harcayan ikinci işlem (havuzda çift harcama) cezasız.
    assert!(d.baglandi(105, false, Some("iyi".into()), t));
    gonder(d, 105, &merhaba(d, 0), t);
    gonder(d, 105, &Mesaj::Islem(Box::new(i.clone())), t);
    assert_eq!(d.havuz.islem_sayisi(), 1);
    let i2 = x2.gonder(&d.z, &y.adres(), 2 * COIN, "").unwrap();
    assert!(i2.nf.iter().any(|n| i.nf.contains(n)), "aynı not");
    gonder(d, 105, &Mesaj::Islem(Box::new(i2)), t);
    assert!(!kesildi_mi(d, 105));
    assert_eq!(d.havuz.islem_sayisi(), 1);
    let es = d.esler().into_iter().find(|e| e.no == 105).unwrap();
    assert_eq!(es.ceza, 0);
    let s = t;

    // 6) Çok iş iddia edip başlık vermeyen eş: döngüye girilmez.
    assert!(d.baglandi(106, true, Some("yalanci".into()), s));
    gonder(d, 106, &merhaba(d, u64::MAX), s + 60);
    let mut istek = 0;
    while let Some(e) = d.eylem() {
        if let Eylem::Gonder(106, b) = e {
            istek += (b[0] == 1) as u32;
        }
    }
    assert_eq!(istek, 1);
    gonder(d, 106, &Mesaj::Basliklar(vec![]), s + 60);
    d.tik(s + 70);
    while let Some(e) = d.eylem() {
        if let Eylem::Gonder(106, b) = e {
            assert_ne!(b[0], 1, "boş yanıttan sonra yine başlık istenmemeli");
        }
    }
    // 7) Birbirine bağlanmayan başlıklar.
    let h1 = d.z.uc_baslik().clone();
    let mut h2 = h1.clone();
    h2.onceki = [9; 32];
    d.tik(s + 80);
    assert!(d.baglandi(107, true, Some("kopuk".into()), s));
    gonder(d, 107, &merhaba(d, u64::MAX), s + 80);
    let mut g = h1.clone();
    g.onceki = d.z.ana_kimlik(d.z.yukseklik() - 1).unwrap();
    g.nonce ^= 1;
    gonder(d, 107, &Mesaj::Basliklar(vec![g, h2]), s + 80);
    assert!(kesildi_mi(d, 107));
    // 8) Gerçek, bilinen bir başlık iki kez: iş kanıtı ve hedef doğru, yalnız bağ kopuk.
    d.tik(s + 90);
    assert!(d.baglandi(108, true, Some("tekrar".into()), s));
    gonder(d, 108, &merhaba(d, u64::MAX), s + 90);
    let son = d.z.uc_baslik().clone();
    gonder(d, 108, &Mesaj::Basliklar(vec![son.clone(), son]), s + 90);
    assert!(kesildi_mi(d, 108) && d.yasakli_mi("tekrar"));
    let _ = YASAK_PUANI;
}

#[test]
fn cuzdanin_yeniledigi_islem_kendi_dugumunde_eskisinin_yerine_gecer() {
    let mut s = Benzetim::new(1);
    let k = Kurallar::yerel();
    let mut a = Cuzdan::new(&Tohum::yeni(), k.clone());
    for _ in 0..7 {
        s.kaz(0, &a);
    }
    let r = a.kayit(&s.d[0].z).unwrap();
    s.d[0].yerel_kayit(r).unwrap();
    s.kaz(0, &a);
    a.esitle(&s.d[0].z).unwrap();
    let odeme = a.gonder(&s.d[0].z, &a.adres(), COIN, "").unwrap();
    let id = s.d[0].yerel_islem(odeme.clone()).unwrap();
    assert!(s.d[0].havuz.islem(&id).is_some());
    // Aynı işlemin yeniden yayını hata değildir.
    assert_eq!(s.d[0].yerel_islem(odeme.clone()).unwrap(), id);
    assert_eq!(s.d[0].havuz.islem_sayisi(), 1);
    // Bozuk yenileme eskisini düşürmez.
    let iptal = a.iptal(&s.d[0].z, 1).unwrap();
    let mut bozuk = iptal.clone();
    bozuk.kanit[100] ^= 1;
    assert!(s.d[0].yerel_islem(bozuk).is_err());
    assert!(s.d[0].havuz.islem(&id).is_some());
    let id2 = s.d[0].yerel_islem(iptal).unwrap();
    assert!(s.d[0].havuz.islem(&id).is_none() && s.d[0].havuz.islem(&id2).is_some());
}

#[test]
fn tek_dugume_gosterilen_rakip_dal_butun_agda_alarm_verir() {
    let mut s = Benzetim::new(4);
    let m = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..5 {
        s.kaz(0, &m);
    }
    for _ in 0..10 {
        s.tik(10);
    }
    let mut y = zincir();
    for h in 1..=5 {
        y.ekle(s.d[0].z.blok(&s.d[0].z.ana_kimlik(h).unwrap()).unwrap().clone(), s.simdi).unwrap();
    }
    for _ in 0..5 {
        s.kaz(0, &m);
    }
    let uc = s.d[0].z.uc();
    for i in 1..=4 {
        let on = y.uc();
        let zaman = s.simdi - 150 + 30 * i;
        let mut b = taslak(&mut y, &Default::default(), m.odul_ic(&on), zaman).unwrap();
        // Ana zincirdekinden farklı blok olsun.
        b.baslik.nonce = 1 << 40;
        assert!(kaz(y.pow(), &y.rx_anahtar(&on), &mut b, 1_000_000));
        y.ekle(b.clone(), s.simdi).unwrap();
        s.d[2].yerel_blok(b, s.simdi).unwrap();
        s.calistir();
    }
    for d in &s.d {
        assert_eq!(d.z.uc(), uc, "alarm zincir seçimini değiştirmez");
        assert_eq!(d.z.catal_alarmi().map(|a| (a.catal, a.rakip_boy)), Some((5, 4)));
    }
}

/// `onceki`nin üstüne birbirine bağlı `n` sahte başlık. `is`: iş kanıtı tutsun mu.
fn sahte_basliklar(z: &Zincir, n: u64, is: bool) -> Vec<wh_zincir::tipler::Baslik> {
    let g = z.uc_baslik().clone();
    let (mut onceki, mut zaman, h0) = (z.uc(), g.zaman, z.yukseklik());
    (1..=n)
        .map(|i| {
            let mut b = g.clone();
            b.onceki = onceki;
            b.hedef = wh_zincir::is::hedef_sikistir(&wh_zincir::is::asert(&z.k, h0 + i - 1, zaman));
            b.zaman = zaman + 30;
            b.durum_kok = [7; 32];
            let hedef = wh_zincir::is::hedef_ac(b.hedef);
            let anahtar = z.rx_anahtar(&z.uc());
            while wh_zincir::is::hedefi_tutar(&z.pow().ozet(&anahtar, &b.kodla()), &hedef) != is {
                b.nonce += 1;
            }
            onceki = b.kimlik();
            zaman = b.zaman;
            b
        })
        .collect()
}

#[test]
fn sahte_baslik_yollayan_es_esitlemeyi_durduramaz() {
    // is=false: ucuz sahte başlık. is=true: saldırgan her başlık için gerçekten iş yapmış.
    // yanit: istenen bloklara "yok" der; değilse yalnızca bağlantıyı koparır.
    for (is, n) in [(false, 300), (true, 12)] {
        for yanit in [false, true] {
            let mut s = Benzetim::new(2);
            let m = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
            s.ayir(&[0, 1]);
            for _ in 0..6 {
                s.kaz(0, &m);
            }
            let simdi = s.simdi;
            let d = &mut s.d[1];
            assert!(d.baglandi(900, false, None, simdi));
            gonder(d, 900, &merhaba(d, u64::MAX), simdi);
            let v = sahte_basliklar(&d.z, n, is);
            gonder(d, 900, &Mesaj::Basliklar(v.clone()), simdi);
            assert_eq!(d.esitleniyor(), is, "iş kanıtı tutmayan başlık kuyruğa hiç girmemeli");
            if yanit {
                for b in &v {
                    gonder(d, 900, &Mesaj::BlokYok(b.kimlik()), simdi);
                }
            } else {
                d.koptu(900);
            }
            while d.eylem().is_some() {}
            s.ayir(&[0, 0]);
            for _ in 0..12 {
                s.tik(10);
            }
            assert_eq!(s.d[1].z.uc(), s.d[0].z.uc(), "is={is} yanit={yanit}: düğüm dürüst eşle eşitlenmeli");
            assert!(!s.d[1].esitleniyor(), "is={is} yanit={yanit}: kuyrukta ölü blok kalmamalı");
        }
    }
}

#[test]
fn yenilenen_odeme_gizli_yayin_sayacini_sifirlamaz() {
    let mut s = Benzetim::new(3);
    let mut a = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..7 {
        s.kaz(0, &a);
    }
    for _ in 0..10 {
        s.tik(10);
    }
    let r = a.kayit(&s.d[1].z).unwrap();
    s.d[1].yerel_kayit(r).unwrap();
    s.calistir();
    s.bekle("kayıt", |s| s.d.iter().all(|d| d.havuz.kayit_sayisi() == 1));
    s.kaz(0, &a);
    a.esitle(&s.d[1].z).unwrap();
    s.sap_yut = true;
    let o = a.gonder(&s.d[1].z, &a.adres(), COIN, "").unwrap();
    s.d[1].yerel_islem(o.clone()).unwrap();
    // Aktarıcı yutuyor; cüzdan işlemi 10 saniyede bir yeniden veriyor, arada iptalle yeniliyor.
    let iptal = a.iptal(&s.d[1].z, 1).unwrap();
    for t in 1..=7 {
        s.tik(10);
        if s.d[1].havuz.islem_sayisi() == 0 {
            s.d[1].yerel_islem(if t < 3 { o.clone() } else { iptal.clone() }).unwrap();
        }
    }
    s.calistir();
    assert!(s.d.iter().all(|d| d.havuz.islem_sayisi() == 1), "en geç 60 sn sonra duyurulmalı");
}

#[test]
fn acik_agda_eslerden_gelen_ic_ag_adresi_deftere_girmez() {
    let mut d = Dugum::new(Zincir::yeni(Kurallar::test(), Arc::new(TestIsi)), None, 1000);
    assert!(d.baglandi(1, true, Some("8.8.4.4:9333".into()), 1000));
    let selam = merhaba(&d, 0);
    gonder(&mut d, 1, &selam, 1000);
    gonder(&mut d, 1, &Mesaj::Adresler(vec!["192.168.1.1:80".into(), "8.8.8.8:9333".into(), "ornek.com:80".into()]), 1000);
    let kayit = &d.defter;
    let var = |a: &str| kayit.iceriyor(a);
    assert!(var("8.8.8.8:9333"));
    assert!(!var("192.168.1.1:80") && !var("ornek.com:80"));
}

/// Testlerin geçici klasörleri: aynı önekli ve 1 saatten eski kalıntılar silinir. Son
/// çalışmanınki incelemek için kalır; aynı anda çalışan başka bir denemeninkine dokunulmaz.
fn eski_klasorleri_sil(onek: &str) {
    let Ok(it) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in it.flatten() {
        let eski = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|y| y.as_secs() > 3600);
        if eski && e.file_name().to_string_lossy().starts_with(onek) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}
