//! RandomX testleri: tuz, resmi test vektörleri, hafif/tam eşitliği, zincirle kazım.

use std::sync::Arc;
use std::time::Instant;

use wh_kanit::ozet::{apk, not_ic, SIFIR};
use wh_kanit::odul_notu;
use wh_randomx::{HafifRandomX, Makine, Onbellek, TamRandomX, VeriKumesi};
use wh_zincir::is::IsKaniti;
use wh_zincir::kazici::{kaz, taslak};
use wh_zincir::{Havuz, Hata, Kurallar, Sonuc, Zincir};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// RandomX'in resmi test vektörleri (Monero tuzuyla).
const RESMI: &[(&[u8], &[u8], &str)] = &[
    (b"test key 000", b"This is a test", "639183aae1bf4c9a35884cb46b09cad9175f04efd7684e7262a0ac1c2f0b4e3f"),
    (b"test key 000", b"Lorem ipsum dolor sit amet", "300a0adb47603dedb42228ccb2b211104f4da45af709cd7547cd049e9489c969"),
];

#[test]
fn tuz_uygulandi() {
    let o = Arc::new(Onbellek::yeni(b"test key 000").unwrap());
    let mut m = Makine::hafif(o).unwrap();
    for (_, girdi, resmi) in RESMI {
        let h = hex(&m.ozet(girdi));
        if cfg!(randomx_standart) {
            // WH_RANDOMX_STANDART=1 ile derlendi: derleme resmi değerleri vermeli.
            assert_eq!(h, *resmi);
        } else {
            // Orko tuzu: Monero'nun karmalarından farklı olmalı (madenciler karışmaz).
            assert_ne!(h, *resmi);
        }
    }
}

#[test]
fn is_kaniti_belirlenimci_ve_anahtara_bagli() {
    let rx = HafifRandomX::new();
    let (a, b) = ([1u8; 32], [2u8; 32]);
    assert_eq!(rx.ozet(&a, b"veri"), rx.ozet(&a, b"veri"));
    assert_ne!(rx.ozet(&a, b"veri"), rx.ozet(&b, b"veri"));
    assert_ne!(rx.ozet(&a, b"veri"), rx.ozet(&a, b"veri2"));
    // Ayrı bir örnek de aynı sonucu verir.
    assert_eq!(HafifRandomX::new().ozet(&a, b"veri"), rx.ozet(&a, b"veri"));
    let t = Instant::now();
    for i in 0..20u32 {
        rx.ozet(&a, &i.to_le_bytes());
    }
    println!("hafif kip: karma başına {:.1} ms", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
}

/// ~2 GB bellek ve birkaç saniye ister; elle çalıştırılır: `cargo test -- --ignored`.
#[test]
#[ignore]
fn tam_kip_hafif_kiple_ayni() {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(4);
    let t = Instant::now();
    let v = Arc::new(VeriKumesi::yeni(Arc::new(Onbellek::yeni(b"test key 000").unwrap()), n).unwrap());
    println!("veri kümesi {:.1} sn", t.elapsed().as_secs_f64());
    let mut tam = Makine::tam(v).unwrap();
    let mut hafif = Makine::hafif(Arc::new(Onbellek::yeni(b"test key 000").unwrap())).unwrap();
    for (_, girdi, _) in RESMI {
        assert_eq!(tam.ozet(girdi), hafif.ozet(girdi));
    }
    let t = Instant::now();
    for i in 0..200u32 {
        tam.ozet(&i.to_le_bytes());
    }
    println!("tam kip: karma başına {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 200.0);
    let rx = TamRandomX::new(n);
    assert_eq!(rx.ozet(&[1; 32], b"x"), HafifRandomX::new().ozet(&[1; 32], b"x"));
}

#[test]
fn randomx_ile_kazilan_zinciri_baska_dugum_dogrular_anahtar_degisimi_dahil() {
    let k = Kurallar::yerel(); // anahtar 16 blokta bir değişir, 4 blok önceden bellidir
    let mut a = Zincir::yeni(k.clone(), Arc::new(HafifRandomX::new()));
    let mut b = Zincir::yeni(k.clone(), Arc::new(HafifRandomX::new()));
    let havuz = Havuz::new();
    let sk = [wh_kanit::ozet::f(7); 9];
    let mut zaman = k.genesis_zaman;
    let mut anahtarlar = std::collections::HashSet::new();
    for _ in 0..24 {
        zaman += k.blok_suresi;
        let onceki = a.uc();
        let ic = not_ic(&apk(&sk), &odul_notu(&onceki).rho);
        let mut blok = taslak(&mut a, &havuz, ic, zaman).unwrap();
        let anahtar = a.rx_anahtar(&onceki);
        anahtarlar.insert(anahtar);
        assert!(kaz(a.pow(), &anahtar, &mut blok, 100_000));
        assert!(matches!(a.ekle(blok.clone(), zaman).unwrap(), Sonuc::UcDegisti { .. }));
        assert!(matches!(b.ekle(blok, zaman).unwrap(), Sonuc::UcDegisti { .. }));
    }
    assert_eq!(anahtarlar.len(), 2, "anahtar değişimi sınanmalı");
    assert_eq!(a.durum().kok(), b.durum().kok());
    // İşi tutmayan blok RandomX ile de reddedilir.
    zaman += k.blok_suresi;
    let onceki = a.uc();
    let mut blok = taslak(&mut a, &havuz, SIFIR, zaman).unwrap();
    let anahtar = a.rx_anahtar(&onceki);
    let hedef = wh_zincir::is::hedef_ac(blok.baslik.hedef);
    while wh_zincir::is::hedefi_tutar(&a.pow().ozet(&anahtar, &blok.baslik.kodla()), &hedef) {
        blok.baslik.nonce += 1;
    }
    assert_eq!(b.ekle(blok, zaman), Err(Hata::IsYetersiz));
}

#[test]
fn kazici_onbellegi_paylasir_kullanilmayan_anahtar_birakilir() {
    let rx = HafifRandomX::new().bosta_birak(std::time::Duration::from_secs(2));
    let (a, b) = ([1u8; 32], [2u8; 32]);
    // Kazıcının istediği önbellek doğrulayıcınınkiyle aynı nesnedir.
    let o1 = rx.onbellek(&a).unwrap();
    let o2 = rx.onbellek(&a).unwrap();
    assert!(Arc::ptr_eq(&o1, &o2));
    let ozet = rx.ozet(&a, b"veri");
    assert_eq!(rx.onbellek_sayisi(), 1);
    // Yeni anahtar gelir; eskisi bir süre kullanılmayınca bırakılır.
    rx.ozet(&b, b"veri");
    assert_eq!(rx.onbellek_sayisi(), 2, "anahtar değişiminde ikisi birlikte durur");
    std::thread::sleep(std::time::Duration::from_millis(2200));
    rx.ozet(&b, b"veri");
    assert_eq!(rx.onbellek_sayisi(), 1, "kullanılmayan eski anahtar bırakılmalı");
    // Yeniden gerekirse aynı sonuçla yeniden kurulur.
    assert_eq!(rx.ozet(&a, b"veri"), ozet);
}
