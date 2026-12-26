//! Şifreli bağlantı, mesaj biçimi ve adres defteri testleri.

use rand::rngs::StdRng;
use rand::SeedableRng;
use wh_ag::defter::{AdresDefteri, KAYNAK_KOVA, YENI_KOVA};
use wh_ag::mesaj::{Merhaba, AZAMI_ADRES, AZAMI_BLOK_ISTEK};
use wh_ag::oturum::{baslat, yanitla, Cerceveci, OturumHatasi};
use wh_ag::Mesaj;

const AG: [u8; 4] = *b"WHt3";

#[test]
fn el_sikisma_iki_tarafta_ayni_anahtar_ve_gidip_gelir() {
    let (b, ilk) = baslat();
    let (mut karsi, yanit) = yanitla(&AG, &ilk).unwrap();
    let mut ben = b.bitir(&AG, &yanit).unwrap();
    assert_eq!(ben.kimlik, karsi.kimlik);
    for i in 0..5 {
        let mesaj = vec![i as u8; 1000 * i];
        let c = ben.gonderen.sifrele(&mesaj);
        assert_eq!(karsi.alan.coz(&c[4..]).unwrap(), mesaj);
        let c = karsi.gonderen.sifrele(&mesaj);
        assert_eq!(ben.alan.coz(&c[4..]).unwrap(), mesaj);
    }
    // Her bağlantıda yeni anahtar.
    let (b2, ilk2) = baslat();
    let (karsi2, yanit2) = yanitla(&AG, &ilk2).unwrap();
    assert_ne!(b2.bitir(&AG, &yanit2).unwrap().kimlik, ben.kimlik);
    assert_ne!(karsi2.kimlik, karsi.kimlik);
}

#[test]
fn bozulan_tekrarlanan_ve_yanlis_agdan_cerceve_cozulmez() {
    let (b, ilk) = baslat();
    let (mut karsi, yanit) = yanitla(&AG, &ilk).unwrap();
    let mut ben = b.bitir(&AG, &yanit).unwrap();
    let c1 = ben.gonderen.sifrele(b"birinci");
    let c2 = ben.gonderen.sifrele(b"ikinci");
    // Sıra değişikliği.
    assert_eq!(karsi.alan.coz(&c2[4..]), Err(OturumHatasi::CerceveBozuk));
    assert_eq!(karsi.alan.coz(&c1[4..]).unwrap(), b"birinci");
    // Tekrar.
    assert_eq!(karsi.alan.coz(&c1[4..]), Err(OturumHatasi::CerceveBozuk));
    // Bozulmuş bayt.
    let mut c2b = c2.clone();
    c2b[10] ^= 1;
    assert_eq!(karsi.alan.coz(&c2b[4..]), Err(OturumHatasi::CerceveBozuk));
    assert_eq!(karsi.alan.coz(&c2[4..]).unwrap(), b"ikinci");
    // Yanlış ağ: el sıkışma tamamlanır ama ilk çerçeve çözülmez.
    let (b, ilk) = baslat();
    let (mut karsi, yanit) = yanitla(b"WHm3", &ilk).unwrap();
    let mut ben = b.bitir(&AG, &yanit).unwrap();
    let c = ben.gonderen.sifrele(b"merhaba");
    assert_eq!(karsi.alan.coz(&c[4..]), Err(OturumHatasi::CerceveBozuk));
    // Araya giren: yanıtı değiştirirse anahtarlar tutmaz.
    let (b, ilk) = baslat();
    let (mut karsi, mut yanit) = yanitla(&AG, &ilk).unwrap();
    yanit[1600 - 1] ^= 1;
    let mut ben = b.bitir(&AG, &yanit).unwrap();
    let c = ben.gonderen.sifrele(b"x");
    assert!(karsi.alan.coz(&c[4..]).is_err());
    // Bozuk el sıkışma baytları.
    assert!(yanitla(&AG, &[0u8; 1600]).is_err() || yanitla(&AG, &[0u8; 10]).is_err());
    assert!(yanitla(&AG, &[0u8; 10]).is_err());
}

#[test]
fn cerceveci_parca_parca_gelen_akisi_toplar_buyugu_reddeder() {
    let (b, ilk) = baslat();
    let (mut karsi, yanit) = yanitla(&AG, &ilk).unwrap();
    let mut ben = b.bitir(&AG, &yanit).unwrap();
    let mut akis = vec![];
    for i in 0..3u8 {
        akis.extend(ben.gonderen.sifrele(&vec![i; 5000]));
    }
    let mut c = Cerceveci::default();
    let mut cikan = vec![];
    for parca in akis.chunks(7) {
        c.ekle(parca);
        while let Some(g) = c.sonraki().unwrap() {
            cikan.push(karsi.alan.coz(&g).unwrap());
        }
    }
    assert_eq!(cikan, (0..3u8).map(|i| vec![i; 5000]).collect::<Vec<_>>());
    let mut c = Cerceveci::default();
    c.ekle(&u32::MAX.to_le_bytes());
    assert_eq!(c.sonraki(), Err(OturumHatasi::CerceveBuyuk));
}

#[test]
fn mesajlar_gidip_gelir_fazlasi_ve_siniri_asan_reddedilir() {
    let ornekler = vec![
        Mesaj::Merhaba(Merhaba {
            surum: 1,
            ag: AG,
            yukseklik: 7,
            toplam_is: 123456789u64.into(),
            uc: [3; 32],
            arsiv: true,
        }),
        Mesaj::BasliklarIste(vec![[1; 32], [2; 32]]),
        Mesaj::Basliklar(vec![]),
        Mesaj::BloklarIste(vec![[5; 32]]),
        Mesaj::BlokYok([6; 32]),
        Mesaj::Duyur { islemler: vec![[7; 32]], kayitlar: vec![] },
        Mesaj::Iste { islemler: vec![], kayitlar: vec![[8; 32]] },
        Mesaj::AdresIste,
        Mesaj::Adresler(vec!["abc.onion:9000".into(), "1.2.3.4:9000".into()]),
        Mesaj::Ping(42),
        Mesaj::Pong(43),
    ];
    for m in ornekler {
        let b = m.kodla();
        assert_eq!(Mesaj::coz(&b).unwrap(), m);
        let mut fazla = b.clone();
        fazla.push(0);
        assert!(Mesaj::coz(&fazla).is_err(), "fazla bayt: {m:?}");
        if b.len() > 1 {
            assert!(Mesaj::coz(&b[..b.len() - 1]).is_err(), "eksik bayt: {m:?}");
        }
    }
    assert!(Mesaj::coz(&Mesaj::BloklarIste(vec![[0; 32]; AZAMI_BLOK_ISTEK + 1]).kodla()).is_err());
    assert!(Mesaj::coz(&Mesaj::Adresler(vec!["a".into(); AZAMI_ADRES + 1]).kodla()).is_err());
    assert!(Mesaj::coz(&Mesaj::Adresler(vec!["bosluk var".into()]).kodla()).is_err());
    assert!(Mesaj::coz(&[200]).is_err());
    assert!(Mesaj::coz(&[]).is_err());
}

#[test]
fn tek_kaynak_adres_defterini_dolduramaz() {
    let mut rng = StdRng::seed_from_u64(1);
    let mut d = AdresDefteri::new(&mut rng);
    // Saldırgan tek kaynaktan 20.000 adres yollar.
    for i in 0..20_000 {
        d.ekle(&format!("saldirgan{i}.onion:1"), "saldirgan");
    }
    let dolu = d.yeni_kova_sayisi_dolu();
    assert!(dolu as u64 <= KAYNAK_KOVA, "tek kaynak {dolu} kova doldurdu");
    assert!(d.boyut() <= KAYNAK_KOVA as usize * 32);
    // Sonra 200 farklı dürüst kaynaktan birer adres: çoğu yer bulur.
    let mut eklenen = 0;
    for i in 0..200 {
        eklenen += d.ekle(&format!("durust{i}.onion:1"), &format!("kaynak{i}")) as usize;
    }
    assert!(eklenen > 150, "yalnız {eklenen} dürüst adres yer buldu");
    // Saldırganın adresleri dürüstlerin yerini alamaz.
    for i in 20_000..40_000 {
        d.ekle(&format!("saldirgan{i}.onion:1"), "saldirgan");
    }
    let kalan = (0..200).filter(|i| d.iceriyor(&format!("durust{i}.onion:1"))).count();
    assert_eq!(kalan, eklenen);
    assert!(d.yeni_kova_sayisi_dolu() <= YENI_KOVA);
    // Bağlanılan adres "denenmiş" tabloya geçer, seçilebilir.
    d.basarili("durust0.onion:1");
    assert!(d.iceriyor("durust0.onion:1"));
    assert!(d.sec(&mut rng, |a| a.starts_with("durust")).is_some());
}

#[test]
fn adres_defteri_diske_yazilip_aynen_okunur_bozuksa_okunmaz() {
    use rand::SeedableRng;
    let mut r = rand::rngs::StdRng::seed_from_u64(3);
    let mut d = AdresDefteri::new(&mut r);
    for i in 0..300 {
        d.ekle(&format!("10.0.{}.{}:9333", i / 200, i % 200), &format!("k{}", i % 40));
    }
    d.basarili("10.0.0.7:9333");
    d.basarisiz("10.0.0.9:9333");
    let b = d.kaydet();
    let y = AdresDefteri::yukle(&b).unwrap();
    assert_eq!(y.boyut(), d.boyut());
    assert!((0..300).all(|i| {
        let a = format!("10.0.{}.{}:9333", i / 200, i % 200);
        y.iceriyor(&a) == d.iceriyor(&a)
    }));
    assert_eq!(y.yeni_kova_sayisi_dolu(), d.yeni_kova_sayisi_dolu());
    for x in [0, 40, b.len() - 1] {
        let mut z = b.clone();
        z[x] ^= 1;
        assert!(AdresDefteri::yukle(&z).is_none());
    }
    assert!(AdresDefteri::yukle(&b[..20]).is_none());
}

#[test]
fn eslerden_gelen_ic_ag_adresi_ve_alan_adi_alinmaz() {
    use wh_ag::mesaj::adres_genel;
    let onion = format!("{}.onion:9333", "a".repeat(56));
    for a in [onion.as_str(), "8.8.8.8:9333", "[2a00:1450::1]:9333"] {
        assert!(adres_genel(a), "{a}");
    }
    for a in ["127.0.0.1:80", "192.168.1.1:80", "10.1.1.1:22", "169.254.169.254:80", "100.64.0.1:1", "0.0.0.0:9", "8.8.8.8:0",
              "[::1]:80", "[fe80::1]:80", "[::ffff:127.0.0.1]:80", "[2002:7f00:1::]:80", "ornek.com:9333", "kisa.onion:9333", "8.8.8.8"] {
        assert!(!adres_genel(a), "{a}");
    }
}
