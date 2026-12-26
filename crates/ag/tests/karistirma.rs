//! Karıştırma (fuzz): ağdan ve diskten gelen baytları çözen her parça, ne kadar bozuk veri
//! gelirse gelsin panik yapmadan "geçersiz" demeli. Geçerli örnekler bozularak (bit çevirme,
//! kesme, ekleme, parça kopyalama) ve tamamen rastgele baytlarla denenir. Tur sayısı
//! `WH_KARISTIRMA` ile artırılabilir.

use rand::rngs::StdRng;
use rand::{Rng, RngExt, SeedableRng};
use wh_ag::defter::AdresDefteri;
use wh_ag::mesaj::{YeniBlok, AZAMI_MESAJ};
use wh_ag::Mesaj;
use wh_temel::kod::Yazici;
use wh_zincir::tipler::{Blok, Islem, ZARF_BAYT};
use wh_zincir::{genesis, Kurallar};

fn tur() -> usize {
    std::env::var("WH_KARISTIRMA").ok().and_then(|x| x.parse().ok()).unwrap_or(20_000)
}

/// Kanıtı rastgele, alanları sıfır bir işlemin kodu (çözücü için biçimce geçerli).
fn islem_baytlari(r: &mut StdRng) -> Vec<u8> {
    let mut y = Yazici::new();
    for _ in 0..5 {
        y.bayt(&[0u8; 36]);
    }
    y.u64(100_000);
    // Kilit alanları: biri alım (sır), biri iade (yükseklik); bozma ikisini de karıştırsın.
    y.u8(1).bayt(&[5u8; 32]);
    y.u8(2).u64(1_234);
    for _ in 0..2 {
        y.bayt(&vec![7u8; ZARF_BAYT]);
    }
    let kanit: Vec<u8> = (0..r.random_range(0..3000)).map(|_| r.random()).collect();
    y.uzunluklu(&kanit);
    y.bitir()
}

fn boz(r: &mut StdRng, ornek: &[u8], havuz: &[Vec<u8>]) -> Vec<u8> {
    let mut b = ornek.to_vec();
    match r.random_range(0..7) {
        0 if !b.is_empty() => {
            for _ in 0..r.random_range(1..9) {
                let k = r.random_range(0..b.len());
                b[k] ^= 1 << r.random_range(0..8);
            }
        }
        1 if !b.is_empty() => b.truncate(r.random_range(0..b.len())),
        2 => b.extend((0..r.random_range(1..200)).map(|_| r.random::<u8>())),
        3 if !b.is_empty() => {
            // Uzunluk ve sayı alanlarını uç değerlere çevir.
            let k = r.random_range(0..b.len());
            let s = (k + 4).min(b.len());
            b[k..s].fill(if r.random() { 0xFF } else { 0x7F });
        }
        4 => {
            // Başka bir örnekten parça ekle (geçerli alanların karışması).
            let o = &havuz[r.random_range(0..havuz.len())];
            if !o.is_empty() {
                let a = r.random_range(0..o.len());
                let s = (a + r.random_range(1..512)).min(o.len());
                let k = r.random_range(0..=b.len());
                b.splice(k..k, o[a..s].iter().copied());
            }
        }
        5 if b.len() > 1 => {
            let k = r.random_range(1..b.len());
            b = b[k..].to_vec();
        }
        _ => b = (0..r.random_range(0..2048)).map(|_| r.random::<u8>()).collect(),
    }
    b
}

#[test]
fn bozuk_mesajlar_bloklar_islemler_paniksiz_reddedilir() {
    let mut r = StdRng::seed_from_u64(0x0BAD_5EED);
    let k = Kurallar::yerel();
    let g = genesis(&k);
    let islem = islem_baytlari(&mut r);
    let ornekler: Vec<Vec<u8>> = vec![
        Mesaj::Ping(42).kodla(),
        Mesaj::AdresIste.kodla(),
        Mesaj::Adresler(vec!["abcdefghijklmnopabcdefghijklmnopabcdefghijklmnopabcdefgh.onion:9333".into(), "127.0.0.1:9333".into()]).kodla(),
        Mesaj::BasliklarIste(vec![g.baslik.kimlik(); 3]).kodla(),
        Mesaj::Basliklar(vec![g.baslik.clone(); 2]).kodla(),
        Mesaj::BloklarIste(vec![g.baslik.kimlik()]).kodla(),
        Mesaj::Blok(Box::new(g.clone())).kodla(),
        Mesaj::BlokYok(g.baslik.kimlik()).kodla(),
        Mesaj::YeniBlok(Box::new(YeniBlok::blok(&g))).kodla(),
        Mesaj::Duyur { islemler: vec![g.baslik.kimlik()], kayitlar: vec![] }.kodla(),
        Mesaj::Iste { islemler: vec![], kayitlar: vec![g.baslik.kimlik()] }.kodla(),
        [vec![12u8], islem.clone()].concat(),
        g.kodla(),
        islem.clone(),
    ];
    // Örnekler gerçekten çözülebiliyor olmalı; yoksa bozma anlamsızdır.
    for (i, o) in ornekler.iter().take(11).enumerate() {
        assert!(Mesaj::coz(o).is_ok(), "örnek mesaj {i} çözülemedi");
    }
    assert!(Blok::coz(&g.kodla(), k.azami_kayit, k.azami_islem).is_ok());
    assert!(Islem::coz(&islem).is_ok());

    let mut kabul = 0usize;
    for _ in 0..tur() {
        let o = &ornekler[r.random_range(0..ornekler.len())];
        let b = boz(&mut r, o, &ornekler);
        if let Ok(m) = Mesaj::coz(&b) {
            kabul += 1;
            // Çözülen her mesaj yeniden kodlanabilmeli ve aynı mesaja dönmeli.
            let b2 = m.kodla();
            assert!(b2.len() <= AZAMI_MESAJ + 16);
            assert_eq!(Mesaj::coz(&b2).map(|x| x.kodla()).ok(), Some(b2));
        }
        let _ = Blok::coz(&b, k.azami_kayit, k.azami_islem);
        let _ = Islem::coz(&b);
    }
    println!("{} bozuk girdi denendi; biçimce geçerli kalan mesaj: {kabul}", tur());
}

#[test]
fn bozuk_adres_defteri_paniksiz_reddedilir() {
    let mut r = StdRng::seed_from_u64(0xDEF7E5);
    let mut d = AdresDefteri::new(&mut r);
    for i in 0..300u32 {
        d.ekle(&format!("{:0>56}.onion:9333", format!("{i:x}a")), if i % 3 == 0 { "tohum" } else { "es" });
        d.ekle(&format!("10.{}.{}.{}:9333", i % 7, i % 11, i % 251), "es");
    }
    let iyi = d.kaydet();
    assert!(AdresDefteri::yukle(&iyi).is_some());
    let havuz = vec![iyi.clone()];
    for _ in 0..tur() / 4 {
        let b = boz(&mut r, &iyi, &havuz);
        if let Some(x) = AdresDefteri::yukle(&b) {
            let _ = x.kaydet();
        }
    }
    // Rastgele bir kaynak ne kadar adres yollarsa yollasın defter sınırlı kalır.
    let mut saldiri = AdresDefteri::new(&mut r);
    for _ in 0..50_000 {
        let a: String = (0..56).map(|_| (b'a' + r.random_range(0..26u8)) as char).collect();
        saldiri.ekle(&format!("{a}.onion:9333"), "kotu");
    }
    assert!(saldiri.kaydet().len() < 8 * 1024 * 1024, "defter sınırsız büyümemeli");
    let _ = r.next_u64();
}
