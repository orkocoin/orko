//! Cüzdan testleri: 24 kelime, adres, zarf, kasa ve uçtan uca kaz → kaydol → gönder → al.

use std::sync::Arc;

use wh_cuzdan::kasa::{self, Zorluk};
use wh_cuzdan::zarf::{self, NotBilgisi, NOT_ALANI};
use wh_cuzdan::{adres, Cuzdan, Hata, Tohum};
use wh_kanit::ozet::f;
use wh_kanit::Kanitci;
use wh_zincir::is::TestIsi;
use wh_zincir::kazici::{kaz, taslak};
use wh_zincir::tipler::ZARF_BAYT;
use wh_zincir::{Havuz, Kurallar, Sonuc, Zincir, COIN};

fn kanitci() -> Arc<Kanitci> {
    use std::sync::OnceLock;
    static K: OnceLock<Arc<Kanitci>> = OnceLock::new();
    K.get_or_init(|| Arc::new(Kanitci::new())).clone()
}

// ------------------------------------------------------------------ kelimeler ve adres

#[test]
fn yirmi_dort_kelime_ayni_cuzdani_geri_kurar() {
    let t = Tohum::yeni();
    let k = t.kelimeler();
    assert_eq!(k.len(), 24);
    let metin = format!("  {}  ", k.join("   ").to_uppercase());
    let t2 = Tohum::kelimelerden(&metin).unwrap();
    assert_eq!(t.bayt(), t2.bayt());
    let (a, b) = (Cuzdan::new(&t, Kurallar::yerel()), Cuzdan::new(&t2, Kurallar::yerel()));
    assert_eq!(a.adres(), b.adres());
    assert_ne!(a.adres(), Cuzdan::new(&Tohum::yeni(), Kurallar::yerel()).adres());

    // Listede olmayan kelime, yer değiştirmiş kelimeler (sağlama), eksik kelime.
    let mut yanlis = k.clone();
    yanlis[3] = "zzzz".into();
    assert_eq!(Tohum::kelimelerden(&yanlis.join(" ")).err(), Some(Hata::KelimeGecersiz));
    // Yer değiştirmiş iki kelime: sağlama 8 bit (BIP39), yani her biri 256'da 1 olasılıkla
    // kaçar. Tek denemede kesinlik beklenmez; bütün çiftlerin büyük çoğunluğu yakalanmalı.
    let (mut denenen, mut yakalanan) = (0, 0);
    for i in 0..24 {
        for j in i + 1..24 {
            if k[i] == k[j] {
                continue;
            }
            let mut ters = k.clone();
            ters.swap(i, j);
            denenen += 1;
            match Tohum::kelimelerden(&ters.join(" ")) {
                Err(e) => { assert_eq!(e, Hata::KelimeGecersiz); yakalanan += 1; }
                Ok(t3) => assert_ne!(t3.bayt(), t.bayt()),
            }
        }
    }
    assert!(yakalanan * 100 >= denenen * 95, "{yakalanan}/{denenen} yakalandı");
    assert_eq!(Tohum::kelimelerden(&k[..12].join(" ")).err(), Some(Hata::KelimeSayisi));
}

#[test]
fn adres_kisa_ve_hataya_dayanikli() {
    let c = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let a = c.adres();
    println!("adres: {a} ({} karakter)", a.len());
    assert_eq!(a.len(), 64);
    assert!(a.starts_with("orko1"));
    assert_eq!(adres::coz(&a).unwrap(), c.a.parmak);
    assert_eq!(adres::coz(&a.to_uppercase()).unwrap(), c.a.parmak);
    // Tek harf hatası her yerde yakalanır.
    let harfler = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";
    for i in 3..a.len() {
        let eski = a.as_bytes()[i] as char;
        let yeni = harfler.chars().find(|&h| h != eski).unwrap();
        let mut b = a.clone();
        b.replace_range(i..i + 1, &yeni.to_string());
        assert_eq!(adres::coz(&b), Err(Hata::AdresGecersiz), "konum {i}");
    }
    // bech32 (m değil) ve başka ön ek reddedilir.
    let mut v = vec![0u8];
    v.extend_from_slice(&c.a.parmak);
    let eski_tur = bech32::encode::<bech32::Bech32>(bech32::Hrp::parse("wh").unwrap(), &v).unwrap();
    assert_eq!(adres::coz(&eski_tur), Err(Hata::AdresGecersiz));
    let baska = bech32::encode::<bech32::Bech32m>(bech32::Hrp::parse("bc").unwrap(), &v).unwrap();
    assert_eq!(adres::coz(&baska), Err(Hata::AdresGecersiz));
    // Cüzdanın paketi zincir kurallarına göre geçerli.
    assert!(c.a.paket.gecerli());
}

// ------------------------------------------------------------------ zarf ve kasa

#[test]
fn zarfi_yalniz_alici_acar() {
    let a = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let b = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let mut alan = [0u8; NOT_ALANI];
    alan[..4].copy_from_slice(b"kira");
    let n = NotBilgisi { tutar: 123_456_789, rcm: [f(1), f(2), f(3), f(4), f(5), f(6), f(7)], not_alani: alan };
    let z = zarf::kapat(&a.a.paket, &n).unwrap();
    assert_eq!(z.len(), ZARF_BAYT);
    assert_eq!(zarf::ac(&a.a, &z), Some(n.clone()));
    assert_eq!(zarf::ac(&b.a, &z), None);
    // Aynı not iki kez şifrelenince farklı zarf (bağlanamaz).
    assert_ne!(zarf::kapat(&a.a.paket, &n).unwrap(), z);
    // Her bölgede tek bayt bozulması: ML-KEM metni, X25519 anahtarı, şifreli not.
    for i in [0, 700, 1567, 1568, 1599, 1600, 1700, ZARF_BAYT - 1] {
        let mut k = z.clone();
        k[i] ^= 1;
        assert_eq!(zarf::ac(&a.a, &k), None, "bayt {i}");
    }
}

#[test]
fn kasa_yalniz_dogru_parolayla_acilir() {
    let t = Tohum::yeni();
    let k = kasa::kilitle(&t, "çok gizli parola", Zorluk::TEST).unwrap();
    assert_eq!(k.len(), kasa::KASA_BAYT);
    assert_eq!(kasa::ac(&k, "çok gizli parola").unwrap().bayt(), t.bayt());
    assert_eq!(kasa::ac(&k, "yanlış").err(), Some(Hata::ParolaYanlis));
    // Ayar baytıyla oynamak (daha zayıf ayar) kasayı açmaz.
    let mut b = k.clone();
    b[25] ^= 1;
    assert!(kasa::ac(&b, "çok gizli parola").is_err());
    assert_eq!(kasa::ac(&k[..10], "çok gizli parola").err(), Some(Hata::KasaBozuk));
}

// ------------------------------------------------------------------ uçtan uca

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

    /// Madenci cüzdanına blok kazar.
    fn kaz(&mut self, madenci: &Cuzdan) {
        self.zaman += self.z.k.blok_suresi;
        let onceki = self.z.uc();
        let mut b = taslak(&mut self.z, &self.havuz, madenci.odul_ic(&onceki), self.zaman).unwrap();
        assert!(kaz(self.z.pow(), &self.z.rx_anahtar(&onceki), &mut b, 1_000_000));
        if let Sonuc::UcDegisti { cikan, .. } = self.z.ekle(b, self.zaman).unwrap() {
            self.havuz.uc_degisti(&mut self.z, &cikan);
        }
    }
}

/// Toplam bakiye basılan parayla birebir tutmalı (ücretler madenciye döner).
fn hesap_tutar(ag: &Ag, cuzdanlar: &[&Cuzdan]) {
    let toplam: u64 = cuzdanlar
        .iter()
        .map(|c| {
            let b = c.bakiye();
            b.harcanabilir + b.olgunlasmamis + b.gonderimde
        })
        .sum();
    assert_eq!(toplam, ag.z.durum().eko.dagitilan);
    // Cüzdanın bildiği her notun yeri düğümün ağacıyla aynı.
    for c in cuzdanlar {
        for n in c.notlar().iter().filter(|n| n.harcandi.is_none()) {
            assert_eq!(ag.z.durum().agac.yaprak(n.konum), Some(n.cm));
        }
    }
}

#[test]
fn kaz_kaydol_gonder_al_geri_gonder() {
    let mut ag = Ag::new();
    let mut a = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let mut b = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..8 {
        ag.kaz(&a);
    }
    a.esitle(&ag.z).unwrap();
    b.esitle(&ag.z).unwrap();
    assert!(a.bakiye().harcanabilir > 0 && a.bakiye().olgunlasmamis > 0);
    hesap_tutar(&ag, &[&a, &b]);

    // Kayıtsız adrese gönderilemez.
    assert_eq!(a.gonder(&ag.z, &b.adres(), COIN, "").err(), Some(Hata::AdresKayitsiz));

    // İkisi de kaydolur.
    let rb = b.kayit(&ag.z).unwrap();
    ag.havuz.kayit_ekle(&ag.z, rb).unwrap();
    let ra = a.kayit(&ag.z).unwrap();
    ag.havuz.kayit_ekle(&ag.z, ra).unwrap();
    ag.kaz(&a);
    a.esitle(&ag.z).unwrap();
    assert!(b.kayit(&ag.z).is_none(), "kayıtlı cüzdan yeniden kaydolmaz");

    // A, B'ye 3 coin gönderir.
    let i = a.gonder(&ag.z, &b.adres(), 3 * COIN, "kira, aralık").unwrap();
    assert!(a.bakiye().gonderimde > 0);
    ag.havuz.islem_ekle(&mut ag.z, i).unwrap();
    ag.kaz(&a);
    a.esitle(&ag.z).unwrap();
    b.esitle(&ag.z).unwrap();
    assert_eq!(b.bakiye().harcanabilir, 3 * COIN);
    assert!(b.notlar()[0].not_alani.starts_with("kira, aralık".as_bytes()));
    assert_eq!(a.bakiye().gonderimde, 0);
    hesap_tutar(&ag, &[&a, &b]);

    // B, A'ya 1 coin geri gönderir; ücreti B öder.
    let ucret = ag.z.durum().eko.ucret;
    let i = b.gonder(&ag.z, &a.adres(), COIN, "").unwrap();
    ag.havuz.islem_ekle(&mut ag.z, i).unwrap();
    ag.kaz(&a);
    a.esitle(&ag.z).unwrap();
    b.esitle(&ag.z).unwrap();
    assert_eq!(b.bakiye().harcanabilir, 2 * COIN - ucret);
    hesap_tutar(&ag, &[&a, &b]);

    // Yetersiz bakiye.
    assert!(matches!(b.gonder(&ag.z, &a.adres(), 5 * COIN, ""), Err(Hata::Yetersiz { .. })));
    // Birkaç blok daha: ödüller olgunlaşır, hesap tutmaya devam eder.
    for _ in 0..6 {
        ag.kaz(&a);
    }
    a.esitle(&ag.z).unwrap();
    b.esitle(&ag.z).unwrap();
    hesap_tutar(&ag, &[&a, &b]);
}

#[test]
fn ikiden_fazla_not_gerekiyorsa_once_birlestirilir() {
    let mut ag = Ag::new();
    let mut a = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let mut b = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..7 {
        ag.kaz(&a);
    }
    ag.havuz.kayit_ekle(&ag.z, b.kayit(&ag.z).unwrap()).unwrap();
    ag.kaz(&a);
    // B'ye üç ayrı 1 coin.
    for _ in 0..3 {
        a.esitle(&ag.z).unwrap();
        let i = a.gonder(&ag.z, &b.adres(), COIN, "").unwrap();
        ag.havuz.islem_ekle(&mut ag.z, i).unwrap();
        ag.kaz(&a);
    }
    b.esitle(&ag.z).unwrap();
    assert_eq!(b.bakiye().harcanabilir, 3 * COIN);
    ag.havuz.kayit_ekle(&ag.z, {
        a.esitle(&ag.z).unwrap();
        a.kayit(&ag.z).unwrap()
    })
    .unwrap();
    ag.kaz(&a);
    b.esitle(&ag.z).unwrap();
    // 2,5 coin için iki not yetmez (1+1): önce birleştir.
    assert_eq!(b.gonder(&ag.z, &a.adres(), 5 * COIN / 2, "").err(), Some(Hata::BirlestirmeGerekli));
    let i = b.birlestir(&ag.z).unwrap();
    ag.havuz.islem_ekle(&mut ag.z, i).unwrap();
    ag.kaz(&a);
    b.esitle(&ag.z).unwrap();
    let i = b.gonder(&ag.z, &a.adres(), 5 * COIN / 2, "").unwrap();
    ag.havuz.islem_ekle(&mut ag.z, i).unwrap();
    ag.kaz(&a);
    a.esitle(&ag.z).unwrap();
    b.esitle(&ag.z).unwrap();
    hesap_tutar(&ag, &[&a, &b]);
}

#[test]
fn zincir_geri_donunce_cuzdan_da_geri_sarilir() {
    // İki ayrı düğüm aynı başlangıçtan ilerler; birinde ödeme var, ötekinde yok ve öteki daha uzun.
    let mut x = Ag::new();
    let mut y = Ag::new();
    let mut a = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let b = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..7 {
        x.kaz(&a);
    }
    x.havuz.kayit_ekle(&x.z, b.kayit(&x.z).unwrap()).unwrap();
    x.kaz(&a);
    for h in 1..=x.z.yukseklik() {
        let blok = x.z.blok(&x.z.ana_kimlik(h).unwrap()).unwrap().clone();
        y.z.ekle(blok, x.zaman).unwrap();
    }
    y.zaman = x.zaman;
    a.esitle(&x.z).unwrap();
    let once = a.bakiye();
    let i = a.gonder(&x.z, &b.adres(), 2 * COIN, "").unwrap();
    x.havuz.islem_ekle(&mut x.z, i).unwrap();
    x.kaz(&a);
    a.esitle(&x.z).unwrap();
    assert!(a.notlar().iter().any(|n| n.harcandi.is_some()));
    // y daha çok iş yapar (ödemesiz); x ona geçer.
    let c = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    y.kaz(&c);
    y.kaz(&c);
    for h in x.z.yukseklik()..=y.z.yukseklik() {
        let blok = y.z.blok(&y.z.ana_kimlik(h).unwrap()).unwrap().clone();
        let _ = x.z.ekle(blok, y.zaman);
    }
    assert_eq!(x.z.uc(), y.z.uc());
    a.esitle(&x.z).unwrap();
    // Ödeme zincirden düştü: harcanan not yeniden harcanabilir (gönderim süresi dolana kadar
    // "gönderimde" görünür; işlem havuzda bekliyor olabilir).
    assert!(a.notlar().iter().all(|n| n.harcandi.is_none()));
    let simdi = a.bakiye();
    assert_eq!(simdi.harcanabilir + simdi.gonderimde, once.harcanabilir + once.gonderimde + bekleyen_olgunlasan(&once, &simdi));
}

/// Geri dönüş sırasında olgunlaşan ödüller harcanabilire geçmiş olabilir.
fn bekleyen_olgunlasan(once: &wh_cuzdan::Bakiye, simdi: &wh_cuzdan::Bakiye) -> u64 {
    once.olgunlasmamis.saturating_sub(simdi.olgunlasmamis)
}

#[test]
fn zarfta_yalan_tutar_yazan_gonderen_kandiramaz() {
    // Kanıt zarfı işleme bağlar ama zarfın içeriğini denetlemez. Gönderen zarfa 100 coin
    // yazıp taahhüdü başka bir değerle kurabilir; cüzdan taahhüdü yeniden hesaplayıp
    // tutmayan notu saymamalı.
    use wh_kanit::ozet::{cm, not_ic, SIFIR};
    use wh_zincir::tipler::{Baslik, Blok, Islem};
    let k = Kurallar::yerel();
    let mut b = Cuzdan::new(&Tohum::yeni(), k.clone());
    let g = wh_zincir::genesis(&k);
    let rcm = [f(9); 7];
    let yalan = NotBilgisi { tutar: 100 * COIN, rcm, not_alani: [0; NOT_ALANI] };
    let nf = [[f(11); 9], [f(12); 9]];
    let gercek_cm = cm(&not_ic(&b.a.apk, &nf[0]), COIN, &rcm); // gerçekte 1 coin
    let dogru_cm = cm(&not_ic(&b.a.apk, &nf[1]), 100 * COIN, &rcm);
    let islem = |cm0| Islem {
        kok: SIFIR,
        nf,
        cm: [cm0, dogru_cm],
        ucret: 0,
        kosul: [None, None],
        zarflar: [zarf::kapat(&b.a.paket, &yalan).unwrap(), zarf::kapat(&b.a.paket, &yalan).unwrap()],
        kanit: vec![],
    };
    let blok = Blok {
        baslik: Baslik { onceki: g.kimlik(), ..g.baslik.clone() },
        odul_ic: SIFIR,
        kayitlar: vec![],
        islemler: vec![islem(gercek_cm)],
    };
    b.blok_isle(&(&blok).into()).unwrap();
    // Yalnız taahhüdü tutan ikinci çıktı sayılır (o da yalnız rho = nf[1] ile tutar).
    assert_eq!(b.bakiye().harcanabilir, 100 * COIN);
    assert_eq!(b.notlar().len(), 1);
    assert_eq!(b.notlar()[0].konum, 1);
}
