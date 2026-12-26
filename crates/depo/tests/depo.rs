//! Depo testleri: yaz/aç, budama, geri alma, yarım ve bozuk kayıt, kilit, süreç öldürme.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use wh_cuzdan::{Cuzdan, Hata as CHata, Tohum};
use wh_depo::{Depo, Hata, Saklama};
use wh_kanit::ozet::{f, SIFIR};
use wh_kanit::Kanitci;
use wh_zincir::is::TestIsi;
use wh_zincir::kazici::{kaz, taslak};
use wh_zincir::tipler::{Baslik, Blok, Islem, SakliBlok, ZARF_BAYT};
use wh_zincir::{Havuz, Kurallar, Sonuc, Zincir, COIN};

fn kanitci() -> Arc<Kanitci> {
    use std::sync::OnceLock;
    static K: OnceLock<Arc<Kanitci>> = OnceLock::new();
    K.get_or_init(|| Arc::new(Kanitci::new())).clone()
}

fn gecici(ad: &str) -> PathBuf {
    eski_klasorleri_sil("wh3-depo-");
    let p = std::env::temp_dir().join(format!("wh3-depo-{ad}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}

fn yeni_zincir() -> Zincir {
    Zincir::kanitciyla(Kurallar::yerel(), Arc::new(TestIsi), kanitci())
}

struct Ag {
    z: Zincir,
    havuz: Havuz,
    zaman: u64,
    depo: Depo,
}

impl Ag {
    fn new(klasor: &Path, s: Saklama) -> Self {
        let z = yeni_zincir();
        let depo = Depo::ac(klasor, &z.k, s).unwrap();
        Self { zaman: z.k.genesis_zaman, z, havuz: Havuz::new(), depo }
    }

    fn kaz(&mut self, madenci: &Cuzdan) {
        self.zaman += self.z.k.blok_suresi;
        let onceki = self.z.uc();
        let mut b = taslak(&mut self.z, &self.havuz, madenci.odul_ic(&onceki), self.zaman).unwrap();
        assert!(kaz(self.z.pow(), &self.z.rx_anahtar(&onceki), &mut b, 1_000_000));
        let s = self.z.ekle(b, self.zaman).unwrap();
        self.depo.uygula(&self.z, &s).unwrap();
        if let Sonuc::UcDegisti { cikan, .. } = s {
            self.havuz.uc_degisti(&mut self.z, &cikan);
        }
    }

    /// a'dan b'ye ödeme ve bir blok.
    fn ode(&mut self, a: &mut Cuzdan, b: &Cuzdan, tutar: u64) {
        a.esitle(&self.z).unwrap();
        let i = a.gonder(&self.z, &b.adres(), tutar, "").unwrap();
        self.havuz.islem_ekle(&mut self.z, i).unwrap();
        self.kaz(a);
    }
}

/// a kazar, b kaydolur, a b'ye öder: kanıt ve zarf içeren bloklar.
fn hazirla(ag: &mut Ag) -> (Cuzdan, Cuzdan) {
    let mut a = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    let b = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..7 {
        ag.kaz(&a);
    }
    let r = b.kayit(&ag.z).unwrap();
    ag.havuz.kayit_ekle(&ag.z, r).unwrap();
    ag.kaz(&a);
    ag.ode(&mut a, &b, 2 * COIN);
    (a, b)
}

#[test]
fn yazilan_zincir_kapatip_acinca_aynen_yuklenir() {
    let d = gecici("yukle");
    let (uc, kok, beklenen) = {
        let mut ag = Ag::new(&d, Saklama::NORMAL);
        let (mut a, b) = hazirla(&mut ag);
        ag.ode(&mut a, &b, COIN);
        for _ in 0..3 {
            ag.kaz(&a);
        }
        let beklenen: Vec<SakliBlok> =
            (1..=ag.z.yukseklik()).map(|h| SakliBlok::from(ag.z.blok(&ag.z.ana_kimlik(h).unwrap()).unwrap())).collect();
        (ag.z.uc(), ag.z.durum().kok(), beklenen)
    };
    let mut depo = Depo::ac(&d, &Kurallar::yerel(), Saklama::NORMAL).unwrap();
    assert_eq!(depo.yukseklik(), beklenen.len() as u64);
    for (i, b) in beklenen.iter().enumerate() {
        assert_eq!(&depo.oku(i as u64 + 1).unwrap().unwrap(), b);
    }
    let mut z = yeni_zincir();
    depo.zincire_yukle(&mut z).unwrap();
    assert_eq!((z.uc(), z.durum().kok()), (uc, kok));
}

#[test]
fn kanit_ve_zarf_saklama_suresi_dolunca_silinir_durum_yine_kurulur() {
    let d = gecici("buda");
    let s = Saklama { kanit: 2, zarf: 6, kanit_dilim: 2, zarf_dilim: 3 };
    let darc = gecici("arsiv");
    let mut ag = Ag::new(&d, s);
    let (mut a, b) = hazirla(&mut ag);
    let odeme_h = ag.z.yukseklik();
    let mut arsiv = Depo::ac(&darc, &ag.z.k, Saklama::ARSIV).unwrap();
    for h in 1..=ag.z.yukseklik() {
        arsiv.ekle(ag.z.blok(&ag.z.ana_kimlik(h).unwrap()).unwrap()).unwrap();
    }
    for _ in 0..6 {
        ag.kaz(&a);
    }
    let yakin_h = {
        ag.ode(&mut a, &b, COIN);
        ag.z.yukseklik()
    };
    for _ in 0..4 {
        ag.kaz(&a);
    }
    for h in arsiv.yukseklik() + 1..=ag.z.yukseklik() {
        arsiv.ekle(ag.z.blok(&ag.z.ana_kimlik(h).unwrap()).unwrap()).unwrap();
    }
    let uc = ag.z.yukseklik();
    // Eski ödeme bloğunun kanıtı da zarfı da silindi; yakın olanın yalnız kanıtı.
    let eski = ag.depo.oku(odeme_h).unwrap().unwrap();
    assert!(eski.islemler[0].kanit.is_none() && eski.islemler[0].zarflar.is_none());
    assert_eq!(eski.icerik_kok(), eski.baslik.icerik_kok, "budanmış blok yine doğrulanır");
    let yakin = ag.depo.oku(yakin_h).unwrap().unwrap();
    assert!(uc - yakin_h > 2 && uc - yakin_h <= 6);
    assert!(yakin.islemler[0].kanit.is_none() && yakin.islemler[0].zarflar.is_some());
    let kanit_dosyasi = std::fs::read_dir(d.join("kanit")).unwrap().count();
    assert!(kanit_dosyasi <= 2, "eski kanıt dilimleri silinmeli ({kanit_dosyasi})");
    // Arşiv hepsini tutar.
    assert!((1..=uc).all(|h| arsiv.oku(h).unwrap().unwrap().tam().is_some()));

    // Budanmış depodan durum yine aynen kurulur.
    let (kok, uc_id) = (ag.z.durum().kok(), ag.z.uc());
    drop(ag);
    let mut depo = Depo::ac(&d, &Kurallar::yerel(), s).unwrap();
    let mut z = yeni_zincir();
    depo.zincire_yukle(&mut z).unwrap();
    assert_eq!((z.durum().kok(), z.uc()), (kok, uc_id));
    // Yeni kurulan bir cüzdan eski zarfları budanmış depodan okuyamaz; arşivden okur.
    let mut taze = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    assert_eq!(taze.esitle_kaynakla(&z, &|h| depo.oku(h).ok().flatten()).err(), Some(CHata::ZarfBudanmis));
    let mut taze = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    taze.esitle_kaynakla(&z, &|h| arsiv.oku(h).ok().flatten()).unwrap();
}

#[test]
fn catalda_dusen_bloklar_diskten_de_silinir() {
    let d = gecici("catal");
    let mut x = Ag::new(&d, Saklama::NORMAL);
    let (a, _) = hazirla(&mut x);
    // y aynı bloklarla başlar, sonra ödemesiz ve daha uzun ilerler.
    let mut y = yeni_zincir();
    for h in 1..=x.z.yukseklik() - 1 {
        y.ekle(x.z.blok(&x.z.ana_kimlik(h).unwrap()).unwrap().clone(), x.zaman).unwrap();
    }
    let mut zaman = x.zaman;
    let mut yeni = vec![];
    for _ in 0..3 {
        zaman += 30;
        let onceki = y.uc();
        let mut b = taslak(&mut y, &Havuz::new(), a.odul_ic(&onceki), zaman).unwrap();
        assert!(kaz(y.pow(), &y.rx_anahtar(&onceki), &mut b, 1_000_000));
        y.ekle(b.clone(), zaman).unwrap();
        yeni.push(b);
    }
    for b in yeni {
        let s = x.z.ekle(b, zaman).unwrap();
        x.depo.uygula(&x.z, &s).unwrap();
    }
    assert_eq!(x.z.uc(), y.uc());
    assert_eq!(x.depo.son(), y.uc());
    drop(x);
    let mut depo = Depo::ac(&d, &Kurallar::yerel(), Saklama::NORMAL).unwrap();
    let mut z = yeni_zincir();
    depo.zincire_yukle(&mut z).unwrap();
    assert_eq!((z.uc(), z.durum().kok()), (y.uc(), y.durum().kok()));
}

#[test]
fn yarim_kalan_yazim_ve_bozuk_bayt_temizlenir() {
    let d = gecici("yarim");
    let n = {
        let mut ag = Ag::new(&d, Saklama::NORMAL);
        hazirla(&mut ag);
        ag.z.yukseklik()
    };
    // Çökme 1: ana kaydın sonunda yarım kayıt.
    let ana = d.join("ana.wh");
    let mut v = std::fs::read(&ana).unwrap();
    let saglam = v.len();
    v.extend_from_slice(&[200, 1, 0, 0, 9, 9, 9]);
    std::fs::write(&ana, &v).unwrap();
    // Çökme 2: kanıt yazıldı, ana yazılamadı (n+1 için yetim kayıt).
    let kanit_dilimi = std::fs::read_dir(d.join("kanit")).unwrap().next().unwrap().unwrap().path();
    let once = std::fs::metadata(&kanit_dilimi).unwrap().len();
    {
        let mut ic = (n + 1).to_le_bytes().to_vec();
        ic.extend_from_slice(&[0; 20]);
        let mut kayit = (ic.len() as u32).to_le_bytes().to_vec();
        kayit.extend_from_slice(&wh_temel::kimlik("wh3/depo-kayit", &ic)[..8]);
        kayit.extend_from_slice(&ic);
        let mut k = std::fs::read(&kanit_dilimi).unwrap();
        k.extend_from_slice(&kayit);
        std::fs::write(&kanit_dilimi, k).unwrap();
    }
    {
        let mut depo = Depo::ac(&d, &Kurallar::yerel(), Saklama::NORMAL).unwrap();
        assert_eq!(depo.yukseklik(), n);
        assert_eq!(std::fs::metadata(&ana).unwrap().len() as usize, saglam);
        assert_eq!(std::fs::metadata(&kanit_dilimi).unwrap().len(), once);
        let mut z = yeni_zincir();
        depo.zincire_yukle(&mut z).unwrap();
    }
    // Ortadaki bir kayıtta bozuk bayt: o bloktan sonrası atılır (ağdan yeniden alınır).
    let mut v = std::fs::read(&ana).unwrap();
    let orta = v.len() / 2;
    v[orta] ^= 0xff;
    std::fs::write(&ana, &v).unwrap();
    let depo = Depo::ac(&d, &Kurallar::yerel(), Saklama::NORMAL).unwrap();
    assert!(depo.yukseklik() < n && depo.yukseklik() > 0);
    let mut z = yeni_zincir();
    let mut depo = depo;
    depo.zincire_yukle(&mut z).unwrap();
    assert_eq!(z.yukseklik(), depo.yukseklik());
}

#[test]
fn klasoru_ayni_anda_iki_surec_acamaz_sirasiz_blok_yazilamaz() {
    let d = gecici("kilit");
    let k = Kurallar::yerel();
    let mut ilk = Depo::ac(&d, &k, Saklama::NORMAL).unwrap();
    assert!(matches!(Depo::ac(&d, &k, Saklama::NORMAL), Err(Hata::Kilitli)));
    let mut b = sahte_blok(&mut StdRng::seed_from_u64(1), [7; 32], 0);
    assert!(matches!(ilk.ekle(&b), Err(Hata::Sirasiz)));
    b.baslik.onceki = ilk.son();
    ilk.ekle(&b).unwrap();
    drop(ilk);
    assert_eq!(Depo::ac(&d, &k, Saklama::NORMAL).unwrap().yukseklik(), 1);
}

// ------------------------------------------------------------------ süreç öldürme

/// Depo kuralları denetlemez (o zincirin işi); çökme testi için rastgele içerikli bloklar.
fn sahte_blok(r: &mut StdRng, onceki: [u8; 32], islem: usize) -> Blok {
    let islemler = (0..islem)
        .map(|_| {
            let mut z = || {
                let mut b = Box::new([0u8; ZARF_BAYT]);
                r.fill(&mut b[..]);
                b
            };
            let zarflar = [z(), z()];
            let n = r.random_range(500..5000);
            let kanit: Vec<u8> = (0..n).map(|_| r.random()).collect();
            Islem { kok: SIFIR, nf: [[f(r.random_range(0..1000)); 9]; 2], cm: [SIFIR; 2], ucret: 1, kosul: [None, None], zarflar, kanit }
        })
        .collect();
    let mut b = Blok {
        baslik: Baslik { surum: 1, onceki, icerik_kok: [0; 32], durum_kok: [0; 32], zaman: r.random(), hedef: 0, nonce: r.random() },
        odul_ic: SIFIR,
        kayitlar: vec![],
        islemler,
    };
    b.baslik.icerik_kok = b.icerik_kok();
    b
}

const COCUK_SAKLAMA: Saklama = Saklama { kanit: 6, zarf: 20, kanit_dilim: 3, zarf_dilim: 5 };

/// Çocuk süreç: öldürülene kadar blok yazar. Yalnız `surec_oldurulse_de_depo_tutarli` çağırır.
#[test]
#[ignore]
fn cocuk_yazar() {
    let Ok(d) = std::env::var("WH_DEPO_COCUK") else { return };
    let mut depo = Depo::ac(Path::new(&d), &Kurallar::yerel(), COCUK_SAKLAMA).unwrap();
    let mut r = StdRng::seed_from_u64(depo.yukseklik());
    loop {
        let n = r.random_range(0..4);
        let b = sahte_blok(&mut r, depo.son(), n);
        depo.ekle(&b).unwrap();
        depo.buda().unwrap();
    }
}

#[test]
fn surec_oldurulse_de_depo_tutarli() {
    let d = gecici("oldur");
    let mut r = StdRng::seed_from_u64(99);
    let mut onceki = 0;
    for tur in 0..4 {
        let mut cocuk = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "cocuk_yazar", "--ignored", "--test-threads=1"])
            .env("WH_DEPO_COCUK", &d)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(r.random_range(400..1500)));
        cocuk.kill().unwrap();
        cocuk.wait().unwrap();
        let depo = Depo::ac(&d, &Kurallar::yerel(), COCUK_SAKLAMA).unwrap();
        let n = depo.yukseklik();
        // Her blok okunur; parçalar (varsa) özetleriyle tutar (oku bunu denetler).
        for h in 1..=n {
            let b = depo.oku(h).unwrap().unwrap();
            assert_eq!(b.icerik_kok(), b.baslik.icerik_kok, "tur {tur}, blok {h}");
        }
        println!("tur {tur}: {n} blok");
        assert!(n >= onceki, "yazılmış bloklar kaybolmamalı");
        onceki = n;
    }
    assert!(onceki > 10, "çocuk süreç yazabilmeli");
}

#[test]
fn eski_bloklar_bellekten_atilir_cuzdan_diskten_okur_bos_blok_boyutu() {
    let d = gecici("bellek");
    let (b_bakiye, b_tohum) = {
        let mut ag = Ag::new(&d, Saklama::NORMAL);
        let tohum = Tohum::yeni();
        let kelimeler = tohum.kelimeler().join(" ");
        let mut a = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
        let mut b = Cuzdan::new(&tohum, Kurallar::yerel());
        for _ in 0..7 {
            ag.kaz(&a);
        }
        let r = b.kayit(&ag.z).unwrap();
        ag.havuz.kayit_ekle(&ag.z, r).unwrap();
        ag.kaz(&a);
        ag.ode(&mut a, &b, COIN);
        for _ in 0..15 {
            ag.kaz(&a);
        }
        b.esitle(&ag.z).unwrap();
        (b.bakiye(), kelimeler)
    };
    let mut depo = Depo::ac(&d, &Kurallar::yerel(), Saklama::NORMAL).unwrap();
    let mut z = yeni_zincir();
    z.bellek_siniri(z.k.geri_alma + 1);
    depo.zincire_yukle(&mut z).unwrap();
    // Eski blokların gövdesi bellekte yok, başlığı var.
    let eski = z.ana_kimlik(2).unwrap();
    assert!(z.blok(&eski).is_none() && z.baslik(&eski).is_some());
    assert!(z.blok(&z.uc()).is_some());
    // Aynı kelimelerle kurulan cüzdan eski blokları diskten okuyarak aynı bakiyeyi bulur.
    let mut b2 = Cuzdan::new(&Tohum::kelimelerden(&b_tohum).unwrap(), Kurallar::yerel());
    assert_eq!(b2.esitle(&z).err(), Some(CHata::BlokYok));
    let mut b2 = Cuzdan::new(&Tohum::kelimelerden(&b_tohum).unwrap(), Kurallar::yerel());
    b2.esitle_kaynakla(&z, &|h| depo.oku(h).ok().flatten()).unwrap();
    assert_eq!(b2.bakiye(), b_bakiye);

    // Boş bir bloğun ana kayıttaki kalıcı boyutu.
    let d2 = gecici("bos-boy");
    let mut ag = Ag::new(&d2, Saklama::NORMAL);
    let a = Cuzdan::new(&Tohum::yeni(), Kurallar::yerel());
    for _ in 0..100 {
        ag.kaz(&a);
    }
    let boy = std::fs::metadata(d2.join("ana.wh")).unwrap().len() / 100;
    println!("boş blok: {boy} bayt; yılda {} MB (30 sn bloklarla)", boy * 1_051_200 / 1_000_000);
    assert!(boy < 200);
}

// ------------------------------------------------------------------ yazma hatası

/// Kanıt klasörünün yerine dosya koyar: işlemli blok yazılamaz (disk dolması gibi).
fn diski_boz(d: &Path) {
    std::fs::rename(d.join("kanit"), d.join("kanit-asil")).unwrap();
    std::fs::write(d.join("kanit"), b"").unwrap();
}

fn diski_onar(d: &Path) {
    std::fs::remove_file(d.join("kanit")).unwrap();
    std::fs::rename(d.join("kanit-asil"), d.join("kanit")).unwrap();
}

#[test]
fn yazma_hatasindan_sonra_disk_zincire_yetisir_arada_catal_olsa_da() {
    let d = gecici("yazma");
    let mut x = Ag::new(&d, Saklama::NORMAL);
    let (mut a, b) = hazirla(&mut x);
    let once = x.z.yukseklik();
    let mut y = yeni_zincir();
    for h in 1..=once {
        y.ekle(x.z.blok(&x.z.ana_kimlik(h).unwrap()).unwrap().clone(), x.zaman).unwrap();
    }
    // Ödeme ortak bloğa dayanır: iki dalda da geçerli.
    a.esitle(&x.z).unwrap();
    let i = a.gonder(&x.z, &b.adres(), COIN, "").unwrap();
    // Diske yazılan ama çatalda düşecek bir blok: disk sonradan önce onu silmeli.
    x.zaman += 30;
    let on = x.z.uc();
    let mut bl = taslak(&mut x.z, &x.havuz, a.odul_ic(&on), x.zaman).unwrap();
    assert!(kaz(x.z.pow(), &x.z.rx_anahtar(&on), &mut bl, 1_000_000));
    let s = x.z.ekle(bl, x.zaman).unwrap();
    x.depo.uygula(&x.z, &s).unwrap();
    diski_boz(&d);
    // Yazılamayan ödemeli blok ve ardından iki blok daha.
    x.havuz.islem_ekle(&mut x.z, i.clone()).unwrap();
    for _ in 0..3 {
        x.zaman += 30;
        let on = x.z.uc();
        let mut bl = taslak(&mut x.z, &x.havuz, a.odul_ic(&on), x.zaman).unwrap();
        assert!(kaz(x.z.pow(), &x.z.rx_anahtar(&on), &mut bl, 1_000_000));
        let s = x.z.ekle(bl, x.zaman).unwrap();
        x.havuz = Havuz::new();
        assert!(x.depo.uygula(&x.z, &s).is_err());
        assert_eq!(x.depo.yukseklik(), once + 1);
    }
    // Disk hâlâ bozukken zincir çatal değiştirir (disk bundan üç blok geride).
    let mut havuz = Havuz::new();
    havuz.islem_ekle(&mut y, i).unwrap();
    let mut zaman = x.zaman - 90;
    for _ in 0..6 {
        zaman += 30;
        let on = y.uc();
        let mut bl = taslak(&mut y, &havuz, b.odul_ic(&on), zaman).unwrap();
        assert!(kaz(y.pow(), &y.rx_anahtar(&on), &mut bl, 1_000_000));
        y.ekle(bl.clone(), zaman).unwrap();
        havuz = Havuz::new();
        let s = x.z.ekle(bl, zaman).unwrap();
        let _ = x.depo.uygula(&x.z, &s);
    }
    assert_eq!(x.z.uc(), y.uc());
    assert_eq!(x.depo.yukseklik(), once, "düşen dalın bloğu silinmiş, yenisi yazılamamış olmalı");
    diski_onar(&d);
    x.depo.esitle(&x.z).unwrap();
    assert_eq!(x.depo.son(), y.uc());
    drop(x);
    let mut depo = Depo::ac(&d, &Kurallar::yerel(), Saklama::NORMAL).unwrap();
    let mut z = yeni_zincir();
    depo.zincire_yukle(&mut z).unwrap();
    assert_eq!((z.uc(), z.durum().kok()), (y.uc(), y.durum().kok()));
}

#[test]
fn zarfi_kaybolan_blok_sessizce_atlanmaz_zincir_oradan_kesilir() {
    let d = gecici("delik");
    let (mut a, b, once) = {
        let mut x = Ag::new(&d, Saklama::NORMAL);
        let (mut a, b) = hazirla(&mut x);
        let once = x.z.yukseklik();
        x.ode(&mut a, &b, COIN);
        x.kaz(&a);
        (a, b, once)
    };
    // Son zarf kaydının bir baytı bozulur: içindeki ödeme cüzdana görünmez olurdu.
    let yol = std::fs::read_dir(d.join("zarf")).unwrap().next().unwrap().unwrap().path();
    let mut v = std::fs::read(&yol).unwrap();
    let n = v.len();
    v[n - 5] ^= 1;
    std::fs::write(&yol, &v).unwrap();
    let mut depo = Depo::ac(&d, &Kurallar::yerel(), Saklama::NORMAL).unwrap();
    assert_eq!(depo.yukseklik(), once, "bozuk bloktan önce kesilmeli");
    let mut z = yeni_zincir();
    depo.zincire_yukle(&mut z).unwrap();
    let mut b2 = b;
    b2.esitle_kaynakla(&z, &|h| depo.oku(h).unwrap()).unwrap();
    assert_eq!(b2.bakiye().harcanabilir, 2 * COIN);
    let _ = &mut a;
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
