//! Zincir testleri: kazım, ödül, işlem akışı, çift harcama, kayıt, yeniden düzenleme,
//! geçersiz bloklar, zorluk, kodlama.

use std::sync::Arc;

use primitive_types::U256;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use wh_kanit::agac::DERINLIK;
use wh_kanit::ozet::*;
use wh_kanit::{odul_notu, Cikti, Girdi, Kanitci, KosulTanik, Tanik};
use wh_temel::Kimlik;
use wh_zincir::ekonomi::{blok_odulu, Ekonomi};
use wh_zincir::is::*;
use wh_zincir::kazici::{damga_kaz, kaz, taslak};
use wh_zincir::tipler::*;
use wh_zincir::{Hata, Havuz, Kurallar, Sonuc, Zincir, COIN};

const P: u32 = 0x7f00_0001;

fn oz(r: &mut StdRng) -> Ozet {
    core::array::from_fn(|_| f(r.random_range(0..P)))
}
fn rcm(r: &mut StdRng) -> Rcm {
    oz(r)[..RCM_N].try_into().unwrap()
}

/// Madencinin bir ödül notu.
#[derive(Clone)]
struct OdulNotu {
    onceki: Kimlik,
    tutar: u64,
}

struct Ortam {
    z: Zincir,
    havuz: Havuz,
    zaman: u64,
    r: StdRng,
    sk: Ozet,
    oduller: Vec<OdulNotu>,
}

fn kanitci() -> Arc<Kanitci> {
    use std::sync::OnceLock;
    static K: OnceLock<Arc<Kanitci>> = OnceLock::new();
    K.get_or_init(|| Arc::new(Kanitci::new())).clone()
}

impl Ortam {
    fn new(tohum: u64) -> Self {
        let k = Kurallar::yerel();
        let zaman = k.genesis_zaman;
        let mut r = StdRng::seed_from_u64(tohum);
        let sk = oz(&mut r);
        Self {
            z: Zincir::kanitciyla(k, Arc::new(TestIsi), kanitci()),
            havuz: Havuz::new(),
            zaman,
            r,
            sk,
            oduller: vec![],
        }
    }

    /// Ucun üstüne bir blok kazar ve ekler (havuzdaki işlem ve kayıtlarla).
    fn kaz(&mut self) -> Blok {
        let b = self.taslak_kaz();
        let sonuc = self.z.ekle(b.clone(), self.zaman).unwrap();
        if let Sonuc::UcDegisti { cikan, .. } = &sonuc {
            let c = cikan.clone();
            self.havuz.uc_degisti(&mut self.z, &c);
        }
        b
    }

    fn taslak_kaz(&mut self) -> Blok {
        self.zaman += self.z.k.blok_suresi;
        let onceki = self.z.uc();
        let ic = not_ic(&apk(&self.sk), &odul_notu(&onceki).rho);
        let dagitilan = self.z.durum().eko.dagitilan;
        let mut b = taslak(&mut self.z, &self.havuz, ic, self.zaman).unwrap();
        let ucretler: u64 = b.islemler.iter().map(|i| i.ucret).sum();
        self.oduller.push(OdulNotu {
            onceki,
            tutar: blok_odulu(&self.z.k, dagitilan) + ucretler,
        });
        assert!(kaz(
            self.z.pow(),
            &self.z.rx_anahtar(&onceki),
            &mut b,
            1_000_000
        ));
        b
    }

    fn kaz_n(&mut self, n: usize) {
        for _ in 0..n {
            self.kaz();
        }
    }

    /// Ağaçtaki yerini arar.
    fn konum(&self, c: &Ozet) -> Option<u32> {
        let a = &self.z.durum().agac;
        (0..a.boyut() as u32).find(|&i| a.yaprak(i).as_ref() == Some(c))
    }

    /// Olgunlaşmış ödül notundan harcama girdisi.
    fn odul_girdisi(&self, n: &OdulNotu) -> Girdi {
        let on = odul_notu(&n.onceki);
        let ic = not_ic(&apk(&self.sk), &on.rho);
        let c = cm(&ic, n.tutar, &on.rcm);
        let konum = self.konum(&c).expect("ödül ağaçta olmalı");
        Girdi {
            sk: self.sk,
            tutar: n.tutar,
            rho: on.rho,
            rcm: on.rcm,
            konum,
            yol: self.z.durum().agac.yol(konum).unwrap(),
            bos: false,
            kosul: None,
        }
    }

    fn bos_girdi(&mut self) -> Girdi {
        Girdi {
            sk: oz(&mut self.r),
            tutar: 0,
            rho: oz(&mut self.r),
            rcm: rcm(&mut self.r),
            konum: 0,
            yol: [SIFIR; DERINLIK],
            bos: true,
            kosul: None,
        }
    }

    fn zarflar(&mut self) -> [Box<[u8; ZARF_BAYT]>; 2] {
        let mut z = || {
            let mut b = Box::new([0u8; ZARF_BAYT]);
            self.r.fill(&mut b[..]);
            b
        };
        [z(), z()]
    }

    /// `g` girdisinden `alici`ya `tutar` gönderen, üstünü kendine veren işlem.
    fn islem(&mut self, g: Girdi, alici: Ozet, tutar: u64, ucret: u64) -> Islem {
        let zarflar = self.zarflar();
        let kok = self.z.durum().agac.kok();
        let ustu = g.tutar - tutar - ucret;
        let bos = self.bos_girdi();
        let t = Tanik {
            girdiler: [g, bos],
            ciktilar: [
                Cikti {
                    apk: alici,
                    tutar,
                    rcm: rcm(&mut self.r),
                },
                Cikti {
                    apk: apk(&self.sk),
                    tutar: ustu,
                    rcm: rcm(&mut self.r),
                },
            ],
            ucret,
            kok,
            islem: Islem::baglam(&self.z.k.ag_kimligi, &zarflar),
        };
        let a = t.acik();
        let kanit = self.z.kanitci().kanitla(&t).unwrap();
        Islem {
            kok: a.kok,
            nf: a.nf,
            cm: a.cm,
            ucret,
            kosul: [None, None],
            zarflar,
            kanit,
        }
    }

    fn islem_rastgele(&mut self, g: Girdi, tutar: u64, ucret: u64) -> Islem {
        let alici = oz(&mut self.r);
        self.islem(g, alici, tutar, ucret)
    }

    fn ucret(&self) -> u64 {
        self.z.durum().eko.ucret
    }

    /// Geçerli ML-KEM katsayılarıyla rastgele anahtar paketi.
    fn paket(&mut self) -> AnahtarPaketi {
        let mut ek = [0u8; MLKEM_EK_BAYT];
        for c in ek[..1536].as_chunks_mut::<3>().0 {
            let a: u16 = self.r.random_range(0..3329);
            let b: u16 = self.r.random_range(0..3329);
            c[0] = a as u8;
            c[1] = ((a >> 8) as u8) | ((b as u8 & 0x0f) << 4);
            c[2] = (b >> 4) as u8;
        }
        self.r.fill(&mut ek[1536..]);
        let mut x = [0u8; 32];
        self.r.fill(&mut x);
        AnahtarPaketi::yeni(&oz(&mut self.r), &x, &ek)
    }

    fn kayit(&mut self, paket: AnahtarPaketi) -> Kayit {
        let capa = self.z.uc();
        let anahtar = self.z.capa_anahtari(&capa).unwrap();
        let nonce = damga_kaz(
            self.z.pow(),
            &anahtar,
            &paket.parmak_izi(),
            &capa,
            self.z.durum().eko.damga,
        );
        Kayit { paket, capa, nonce }
    }
}

// ------------------------------------------------------------------ kazım ve ödül

#[test]
fn bos_bloklar_kazilir_oduller_olgunlasinca_agaca_girer() {
    let mut o = Ortam::new(1);
    let mut toplam = 0;
    for i in 1..=12u64 {
        let dagitilan = o.z.durum().eko.dagitilan;
        toplam += blok_odulu(&o.z.k, dagitilan);
        let b = o.kaz();
        assert_eq!(o.z.yukseklik(), i);
        assert_eq!(o.z.durum().kok(), b.baslik.durum_kok);
        // Ödül 5 blok sonra ağaca girer.
        assert_eq!(
            o.z.durum().agac.boyut(),
            i.saturating_sub(o.z.k.olgunluk - 1).saturating_sub(1)
        );
    }
    assert_eq!(o.z.durum().eko.dagitilan, toplam);
    // Ağaçtaki ödüller madencinin notlarıyla aynı.
    for n in o.oduller.clone().iter().take(7) {
        o.odul_girdisi(n);
    }
}

#[test]
fn odul_formulu_belgeyle_uyusur() {
    let k = Kurallar::ana();
    assert_eq!(blok_odulu(&k, 0), 429_153_442); // ~4,29 coin
    assert_eq!(blok_odulu(&k, k.ana_arz), COIN / 10);
    assert_eq!(blok_odulu(&k, k.ana_arz - 1000 * COIN), COIN / 10);
    // Toplam arz: ödül tabana inene kadar ana arza yaklaşır ama aşmaz.
    let mut d = 0u64;
    let mut n = 0u64;
    while blok_odulu(&k, d) > k.taban_odul {
        d += blok_odulu(&k, d);
        n += 1;
    }
    let yil = n as f64 * 30.0 / (365.0 * 86400.0);
    assert!((14.0..16.0).contains(&yil), "tabana {yil:.1} yılda iniyor");
    assert!(d < k.ana_arz && d > 17_500_000 * COIN);
}

// ------------------------------------------------------------------ işlem akışı

#[test]
fn odul_harcanir_alici_notu_agaca_girer_cift_harcama_reddedilir() {
    let mut o = Ortam::new(2);
    o.kaz_n(7);
    let n = o.oduller[0].clone();
    let g = o.odul_girdisi(&n);
    let alici = oz(&mut o.r);
    let ucret = o.ucret();
    let i = o.islem(g.clone(), alici, 1_000_000, ucret);
    o.havuz.islem_ekle(&mut o.z, i.clone()).unwrap();
    // Aynı notu harcayan ikinci işlem havuzda reddedilir (ilk gelen kazanır).
    let i2 = o.islem_rastgele(g.clone(), 2_000_000, ucret);
    assert_eq!(
        o.havuz.islem_ekle(&mut o.z, i2.clone()),
        Err(Hata::CiftHarcama)
    );
    let b = o.kaz();
    assert_eq!(b.islemler.len(), 1);
    assert!(o.z.durum().harcanmis(&i.nf[0]));
    assert!(o.konum(&i.cm[0]).is_some() && o.konum(&i.cm[1]).is_some());
    assert_eq!(o.havuz.islem_sayisi(), 0);
    // Zincire girdikten sonra aynı not ikinci kez harcanamaz: havuz da blok da reddeder.
    assert_eq!(
        o.havuz.islem_ekle(&mut o.z, i2.clone()),
        Err(Hata::CiftHarcama)
    );
    let mut b2 = o.taslak_kaz();
    b2.islemler.push(i2);
    b2.baslik.icerik_kok = b2.icerik_kok();
    assert_eq!(o.z.durum_koku_hesapla(&b2), Err(Hata::CiftHarcama));
}

#[test]
fn ucret_tutmayan_islem_reddedilir() {
    let mut o = Ortam::new(3);
    o.kaz_n(7);
    let g = o.odul_girdisi(&o.oduller[0].clone());
    let ucret = o.ucret() + 1;
    let i = o.islem_rastgele(g, 1_000, ucret);
    assert_eq!(o.havuz.islem_ekle(&mut o.z, i), Err(Hata::UcretYanlis));
}

#[test]
fn eski_capa_reddedilir() {
    let mut o = Ortam::new(4);
    o.kaz_n(7);
    let g = o.odul_girdisi(&o.oduller[0].clone());
    let ucret = o.ucret();
    let i = o.islem_rastgele(g, 1_000, ucret); // çapa: şimdiki kök
    o.kaz_n(o.z.k.capa_penceresi as usize + 1);
    assert_eq!(
        o.havuz.islem_ekle(&mut o.z, i.clone()),
        Err(Hata::CapaGecersiz)
    );
    // Ağdan doğrudan gelen blok havuzdan geçmez: blok kuralı da reddetmeli.
    let mut b = o.taslak_kaz();
    b.islemler.push(i);
    b.baslik.icerik_kok = b.icerik_kok();
    assert_eq!(o.z.durum_koku_hesapla(&b), Err(Hata::CapaGecersiz));
}

#[test]
fn kanit_baska_zarflara_tasinamaz() {
    let mut o = Ortam::new(5);
    o.kaz_n(7);
    let g = o.odul_girdisi(&o.oduller[0].clone());
    let ucret = o.ucret();
    let mut i = o.islem_rastgele(g, 1_000, ucret);
    i.zarflar[0][0] ^= 1; // alıcıya giden bilgi değiştirildi
    assert!(matches!(
        o.havuz.islem_ekle(&mut o.z, i),
        Err(Hata::Kanit(_))
    ));
}

// ------------------------------------------------------------------ adres kaydı

#[test]
fn adres_kaydi() {
    let mut o = Ortam::new(6);
    o.kaz_n(3);
    let paket = o.paket();
    let parmak = paket.parmak_izi();
    let r = o.kayit(paket.clone());
    o.havuz.kayit_ekle(&o.z, r.clone()).unwrap();
    // Aynı adres havuzda ikinci kez.
    let r2 = o.kayit(paket.clone());
    assert_eq!(
        o.havuz.kayit_ekle(&o.z, r2.clone()),
        Err(Hata::ZatenKayitli)
    );
    let b = o.kaz();
    assert_eq!(b.kayitlar.len(), 1);
    assert_eq!(o.z.durum().kayitli(&parmak), Some(&paket));
    // Zincirde kayıtlıyken yeniden: havuz da blok da reddeder.
    let r3 = o.kayit(paket);
    assert_eq!(
        o.havuz.kayit_ekle(&o.z, r3.clone()),
        Err(Hata::ZatenKayitli)
    );
    let mut b = o.taslak_kaz();
    b.kayitlar = vec![r3];
    b.baslik.icerik_kok = b.icerik_kok();
    assert_eq!(o.z.durum_koku_hesapla(&b), Err(Hata::ZatenKayitli));
}

#[test]
fn bozuk_paket_eksik_damga_ve_eski_capa_reddedilir() {
    let mut o = Ortam::new(7);
    o.kaz_n(3);
    // ML-KEM katsayısı modülden büyük.
    let mut p = o.paket();
    p.0[1 + OZET_BAYT + 32] = 0xff;
    p.0[1 + OZET_BAYT + 33] |= 0x0f;
    let r = o.kayit(p);
    assert_eq!(o.havuz.kayit_ekle(&o.z, r), Err(Hata::PaketBozuk));
    // Damgası tutmayan nonce.
    let p = o.paket();
    let mut r = o.kayit(p);
    let anahtar = o.z.capa_anahtari(&r.capa).unwrap();
    let hedef = U256::MAX / U256::from(o.z.durum().eko.damga);
    r.nonce = (0..)
        .find(|&n| {
            !hedefi_tutar(
                &o.z.pow().ozet(
                    &anahtar,
                    &Kayit::damga_verisi(&r.paket.parmak_izi(), &r.capa, n),
                ),
                &hedef,
            )
        })
        .unwrap();
    assert_eq!(o.havuz.kayit_ekle(&o.z, r), Err(Hata::DamgaYetersiz));
    // Çapası pencerenin dışında kalmış kayıt.
    let p = o.paket();
    let r = o.kayit(p);
    o.kaz_n(o.z.k.capa_penceresi as usize);
    assert_eq!(o.havuz.kayit_ekle(&o.z, r), Err(Hata::CapaGecersiz));
}

// ------------------------------------------------------------------ yeniden düzenleme

#[test]
fn daha_cok_isli_dala_gecilir_dusen_islem_havuza_doner() {
    let mut a = Ortam::new(8);
    a.kaz_n(7);
    let mut b = Ortam::new(9);
    // b, a ile aynı ilk 7 bloğu alır.
    for h in 1..=7 {
        let blok = a.z.blok(&a.z.ana_kimlik(h).unwrap()).unwrap().clone();
        b.z.ekle(blok, a.zaman).unwrap();
    }
    b.zaman = a.zaman;
    // a'da bir işlem zincire girer.
    let g = a.odul_girdisi(&a.oduller[0].clone());
    let ucret = a.ucret();
    let i = a.islem_rastgele(g, 5_000, ucret);
    a.havuz.islem_ekle(&mut a.z, i.clone()).unwrap();
    a.kaz();
    assert!(a.z.durum().harcanmis(&i.nf[0]));
    let a_kok_once = a.z.durum().kok();
    // b, işlemi görmeden iki blok kazar: daha çok iş.
    let b1 = b.kaz();
    let b2 = b.kaz();
    assert_eq!(a.z.ekle(b1, b.zaman).unwrap(), Sonuc::YanDal);
    match a.z.ekle(b2.clone(), b.zaman).unwrap() {
        Sonuc::UcDegisti { eklenen, cikan } => {
            assert_eq!(eklenen.len(), 2);
            assert_eq!(cikan.len(), 1);
            a.havuz.uc_degisti(&mut a.z, &cikan);
        }
        s => panic!("uç değişmeliydi: {s:?}"),
    }
    assert_eq!(a.z.uc(), b2.kimlik());
    assert_eq!(a.z.durum().kok(), b.z.durum().kok());
    assert!(!a.z.durum().harcanmis(&i.nf[0]));
    // Düşen bloğun işlemi havuza döndü ve yeni uçta da geçerli.
    assert_eq!(a.havuz.islem_sayisi(), 1);
    assert_ne!(a.z.durum().kok(), a_kok_once);
}

#[test]
fn geri_alma_sinirindan_derin_catal_reddedilir() {
    let mut a = Ortam::new(10);
    let mut b = Ortam::new(11);
    a.kaz_n(12);
    b.kaz_n(15);
    let uc = a.z.uc();
    let mut son = None;
    for h in 1..=15 {
        let blok = b.z.blok(&b.z.ana_kimlik(h).unwrap()).unwrap().clone();
        son = Some(a.z.ekle(blok, b.zaman).unwrap());
    }
    assert_eq!(son, Some(Sonuc::DerinCatal));
    assert_eq!(a.z.uc(), uc);
}

// ------------------------------------------------------------------ geçersiz bloklar

#[test]
fn gecersiz_bloklar_reddedilir_durum_degismez() {
    let mut o = Ortam::new(12);
    o.kaz_n(3);
    let once = o.z.durum().kok();
    let iyi = o.taslak_kaz();
    let anahtar = o.z.rx_anahtar(&iyi.baslik.onceki);

    // Yanlış durum kökü (iş yeniden yapılır ki yalnız bu kural düşsün).
    let mut b = iyi.clone();
    b.baslik.durum_kok[0] ^= 1;
    assert!(kaz(o.z.pow(), &anahtar, &mut b, 1_000_000));
    assert_eq!(o.z.ekle(b, o.zaman), Err(Hata::DurumKokYanlis));
    assert_eq!(o.z.durum().kok(), once);

    // İçerik kökü tutmuyor.
    let mut b = iyi.clone();
    b.odul_ic[0] += f(1);
    assert_eq!(o.z.ekle(b, o.zaman), Err(Hata::IcerikKokYanlis));

    // İş yetersiz.
    let mut b = iyi.clone();
    let hedef = hedef_ac(b.baslik.hedef);
    while hedefi_tutar(&o.z.pow().ozet(&anahtar, &b.baslik.kodla()), &hedef) {
        b.baslik.nonce += 1;
    }
    assert_eq!(o.z.ekle(b, o.zaman), Err(Hata::IsYetersiz));

    // Yanlış hedef (daha kolay).
    let mut b = iyi.clone();
    b.baslik.hedef = hedef_sikistir(&(hedef_ac(b.baslik.hedef) * 2));
    assert_eq!(o.z.ekle(b, o.zaman), Err(Hata::HedefYanlis));

    // Zaman: ortancadan eski ve çok ileride.
    let mut b = iyi.clone();
    b.baslik.zaman = o.z.k.genesis_zaman;
    assert_eq!(o.z.ekle(b, o.zaman), Err(Hata::ZamanEski));
    assert_eq!(
        o.z.ekle(iyi.clone(), iyi.baslik.zaman - o.z.k.gelecek_siniri - 1),
        Err(Hata::ZamanIleride)
    );

    // Ebeveyni bilinmeyen.
    let mut b = iyi.clone();
    b.baslik.onceki = [9; 32];
    assert_eq!(o.z.ekle(b, o.zaman), Err(Hata::EbeveynYok));

    assert_eq!(o.z.durum().kok(), once);
    // Doğrusu hâlâ kabul edilir.
    assert!(matches!(
        o.z.ekle(iyi, o.zaman),
        Ok(Sonuc::UcDegisti { .. })
    ));
}

#[test]
fn gecersiz_blogun_torunlari_da_reddedilir() {
    let mut a = Ortam::new(13);
    a.kaz_n(2);
    let mut kotu = a.taslak_kaz();
    kotu.baslik.durum_kok[0] ^= 1;
    let anahtar = a.z.rx_anahtar(&kotu.baslik.onceki);
    assert!(kaz(a.z.pow(), &anahtar, &mut kotu, 1_000_000));
    assert_eq!(a.z.ekle(kotu.clone(), a.zaman), Err(Hata::DurumKokYanlis));
    assert_eq!(a.z.ekle(kotu, a.zaman), Err(Hata::BilinenGecersiz));
}

// ------------------------------------------------------------------ zorluk

#[test]
fn asert_takvime_gore_ayarlar() {
    let k = Kurallar::ana();
    let ilk = yuvarla(&k.ilk_hedef);
    // Takvimde: hedef değişmez.
    assert_eq!(asert(&k, 1000, k.genesis_zaman + 30 * 1000), ilk);
    // Bir yarı ömür geride (bloklar yavaş): hedef iki katı (kolay).
    assert_eq!(
        asert(&k, 1000, k.genesis_zaman + 30 * 1000 + 3600),
        yuvarla(&(k.ilk_hedef * 2))
    );
    // Bir yarı ömür önde (bloklar hızlı): hedef yarısı (zor).
    assert_eq!(
        asert(&k, 1000, k.genesis_zaman + 30 * 1000 - 3600),
        yuvarla(&(k.ilk_hedef / 2))
    );
    // Uç durumlar sınırlarda kalır.
    assert_eq!(
        asert(&k, 0, k.genesis_zaman + 10_000_000),
        yuvarla(&k.hedef_siniri)
    );
    assert_eq!(
        asert(&k, 10_000_000, k.genesis_zaman),
        yuvarla(&U256::one())
    );
}

#[test]
fn hedef_sikistirma_gidip_gelir() {
    for h in [
        U256::one(),
        U256::from(0xffffu64),
        U256::MAX >> 3,
        U256::MAX >> 100,
        U256::from(0x12345678u64),
    ] {
        let y = yuvarla(&h);
        assert_eq!(hedef_ac(hedef_sikistir(&y)), y);
        assert!(y <= h);
    }
}

#[test]
fn randomx_anahtar_takvimi() {
    let k = Kurallar::ana();
    assert_eq!(rx_anahtar_yuksekligi(&k, 1), 0);
    assert_eq!(rx_anahtar_yuksekligi(&k, 2048 + 64), 0);
    assert_eq!(rx_anahtar_yuksekligi(&k, 2048 + 65), 2048);
    assert_eq!(rx_anahtar_yuksekligi(&k, 4096 + 64), 2048);
    assert_eq!(rx_anahtar_yuksekligi(&k, 4096 + 65), 4096);
}

// ------------------------------------------------------------------ ekonomi

#[test]
fn ucret_ve_damga_donemle_ayarlanir() {
    let k = Kurallar::yerel(); // dönem 10 blok, 36 işlem, 20 kayıt
    let mut e = Ekonomi::baslangic(&k);
    let ilk = e.ucret;
    for h in 1..=10 {
        e.blok_sonrasi(&k, h, k.azami_islem, k.azami_kayit, 0); // dolu bloklar
    }
    assert_eq!(e.ucret, ilk + ilk / 8);
    assert!(e.ucret_gecerli(11, ilk) && e.ucret_gecerli(14, ilk) && !e.ucret_gecerli(15, ilk));
    assert!(e.ucret_gecerli(15, e.ucret));
    let damga = e.damga;
    for h in 11..=20 {
        e.blok_sonrasi(&k, h, 0, 0, 0); // boş bloklar
    }
    assert_eq!(e.ucret, (ilk + ilk / 8) - (ilk + ilk / 8) / 8);
    assert!(e.damga <= damga);
    // Ücret alt sınırın altına inmez.
    for h in 21..=2000 {
        e.blok_sonrasi(&k, h, 0, 0, 0);
    }
    assert_eq!(e.ucret, k.asgari_ucret);
    assert_eq!(e.damga, k.asgari_damga);
}

// ------------------------------------------------------------------ kodlama

#[test]
fn blok_kodlamasi_gidip_gelir_ve_kanoniktir() {
    let mut o = Ortam::new(14);
    o.kaz_n(7);
    let g = o.odul_girdisi(&o.oduller[0].clone());
    let ucret = o.ucret();
    let i = o.islem_rastgele(g, 5_000, ucret);
    o.havuz.islem_ekle(&mut o.z, i).unwrap();
    let p = o.paket();
    let r = o.kayit(p);
    o.havuz.kayit_ekle(&o.z, r).unwrap();
    let b = o.kaz();
    let k = &o.z.k;
    let bayt = b.kodla();
    assert_eq!(Blok::coz(&bayt, k.azami_kayit, k.azami_islem).unwrap(), b);
    let mut fazla = bayt.clone();
    fazla.push(0);
    assert!(Blok::coz(&fazla, k.azami_kayit, k.azami_islem).is_err());
    assert!(Blok::coz(&bayt[..bayt.len() - 1], k.azami_kayit, k.azami_islem).is_err());
    // İşlemdeki özet elemanı kanonik değil.
    let ib = b.islemler[0].kodla();
    let mut kotu = ib.clone();
    kotu[0..4].copy_from_slice(&P.to_le_bytes());
    assert!(Islem::coz(&kotu).is_err());
    assert_eq!(Islem::coz(&ib).unwrap(), b.islemler[0]);
    println!(
        "işlem {} bayt, blok (1 işlem + 1 kayıt) {} bayt",
        ib.len(),
        bayt.len()
    );
}

// ------------------------------------------------------------------ yan dallar ve çatal alarmı

/// `o`nun zincirinin `h` yüksekliğine kadar kopyası; kendi madencisiyle ayrı dal kazar.
fn dal(o: &Ortam, h: u64, tohum: u64) -> Ortam {
    let mut y = Ortam::new(tohum);
    y.zaman = o.zaman;
    for i in 1..=h {
        y.z.ekle(
            o.z.blok(&o.z.ana_kimlik(i).unwrap()).unwrap().clone(),
            o.zaman,
        )
        .unwrap();
    }
    y
}

#[test]
fn benimsenen_yan_dalin_bloklari_sonradan_silinmez() {
    let mut o = Ortam::new(60);
    o.kaz_n(5);
    let mut y = dal(&o, 5, 61);
    o.kaz_n(1);
    for b in [y.kaz(), y.kaz()] {
        o.z.ekle(b, y.zaman).unwrap();
    }
    assert_eq!(o.z.uc(), y.z.uc());
    o.zaman = y.zaman;
    o.kaz_n(15);
    for h in 0..=o.z.yukseklik() {
        assert!(
            o.z.blok(&o.z.ana_kimlik(h).unwrap()).is_some(),
            "ana zincir bloğu kayıp: {h}"
        );
    }
    // Yan blok sınırı dolunca da ana zincire dokunulmaz.
    o.z.yan_siniri(0);
    for h in 0..=o.z.yukseklik() {
        assert!(
            o.z.baslik(&o.z.ana_kimlik(h).unwrap()).is_some(),
            "ana zincir başlığı kayıp: {h}"
        );
    }
}

#[test]
fn budanan_yan_dali_uzatmak_dugumu_cokertmez() {
    let mut o = Ortam::new(62);
    o.z.bellek_siniri(0);
    o.kaz_n(5);
    let mut y = dal(&o, 5, 63);
    let yan: Vec<Blok> = (0..14).map(|_| y.kaz()).collect();
    o.kaz_n(3);
    for b in &yan[..3] {
        let _ = o.z.ekle(b.clone(), y.zaman);
    }
    // Dalın ilk blokları sınırın dışına düşer, sonrakiler düşmez.
    o.kaz_n(9);
    for b in &yan[3..] {
        let _ = o.z.ekle(b.clone(), y.zaman);
    }
    o.kaz_n(1);
}

#[test]
fn catal_alarmi_guclu_rakipte_calar_ve_soner() {
    let mut o = Ortam::new(64);
    o.kaz_n(5);
    let mut y = dal(&o, 5, 65);
    o.kaz_n(4);
    let mut ver = |o: &mut Ortam, n: usize| {
        for _ in 0..n {
            let b = y.kaz();
            o.z.ekle(b, y.zaman).unwrap();
        }
    };
    ver(&mut o, 2);
    assert_eq!(o.z.catal_alarmi(), None, "iki blokluk çatal sıradan");
    ver(&mut o, 1);
    let a = o.z.catal_alarmi().unwrap();
    assert_eq!((a.catal, a.rakip_boy, a.ana_boy, a.derin), (5, 3, 4, false));
    // Rakip kazanınca bu kez düşen dal rakiptir.
    ver(&mut o, 3);
    let a = o.z.catal_alarmi().unwrap();
    assert_eq!((a.catal, a.rakip_boy, a.derin), (5, 4, false));
    o.zaman += 300;
    o.kaz_n(5);
    assert_eq!(o.z.catal_alarmi(), None, "ana zincir arayı açtı");
}

#[test]
fn catal_alarmi_ana_zincir_iki_kat_one_gecince_soner() {
    let mut o = Ortam::new(70);
    o.kaz_n(5);
    let mut y = dal(&o, 5, 71);
    o.kaz_n(4);
    for _ in 0..3 {
        let b = y.kaz();
        o.z.ekle(b, y.zaman).unwrap();
    }
    assert!(o.z.catal_alarmi().is_some());
    // Çatal hâlâ geri alma sınırının (10) içinde; söndüren yalnız iş farkıdır.
    o.kaz_n(5);
    assert_eq!(o.z.yukseklik() - 5, 9);
    assert_eq!(o.z.catal_alarmi(), None);
}

#[test]
fn derin_catal_alarmi_budanmis_dugumde_de_calar() {
    let mut o = Ortam::new(66);
    o.z.bellek_siniri(0);
    o.kaz_n(3);
    let mut y = dal(&o, 3, 67);
    o.kaz_n(15);
    let uc = o.z.uc();
    let mut son = Sonuc::YanDal;
    while y.z.toplam_is() <= o.z.toplam_is() {
        let b = y.kaz();
        let id = b.kimlik();
        son = o.z.ekle(b, y.zaman).unwrap();
        assert!(o.z.biliniyor(&id), "yan dal yeniden indirilip durmamalı");
    }
    assert_eq!(son, Sonuc::DerinCatal);
    assert_eq!(o.z.uc(), uc);
    let a = o.z.catal_alarmi().unwrap();
    assert!(a.derin && a.catal == 3 && a.ana_boy == 15);
}

#[test]
fn yan_blok_sayisi_sinirli_ve_torunlar_birlikte_silinir() {
    let mut o = Ortam::new(68);
    o.kaz_n(5);
    let mut y = dal(&o, 5, 69);
    o.kaz_n(6);
    let yan: Vec<Blok> = (0..5).map(|_| y.kaz()).collect();
    for b in &yan[..4] {
        o.z.ekle(b.clone(), y.zaman).unwrap();
    }
    o.z.yan_siniri(3);
    assert!(
        yan[..4].iter().all(|b| !o.z.biliniyor(&b.kimlik())),
        "ebeveynsiz blok kalmaz"
    );
    assert_eq!(o.z.ekle(yan[4].clone(), y.zaman), Err(Hata::EbeveynYok));
    assert_eq!(o.z.catal_alarmi(), None);
}

#[test]
fn goreli_kip_kapali_kalan_agda_hizli_blok_basmaz() {
    let mut k = Kurallar::yerel();
    k.yari_omur = 300;
    k.bekleme_siniri = 180;
    let ebeveyn = hedef_sikistir(&(k.ilk_hedef >> 4));
    let taban = hedef_ac(ebeveyn);
    let z = k.genesis_zaman + 100_000;
    // Ebeveyn başlangıç bloğu: hedef değişmez.
    assert_eq!(sonraki_hedef(&k, 0, k.genesis_zaman, ebeveyn, None), taban);
    // Blok tam 30 sn'de geldi: hedef değişmez.
    assert_eq!(sonraki_hedef(&k, 50, z, ebeveyn, Some(z - 30)), taban);
    // Bir yarı ömür hızlı (30 - 300 sn): hedef yarısı (zor).
    assert_eq!(
        sonraki_hedef(&k, 50, z, ebeveyn, Some(z + 270)),
        yuvarla(&(taban / 2))
    );
    // Ağ bir gün kapalı kaldı: bekleme 180 sn sayılır, hedef yalnız 2^(150/300) ≈ 1,41 kat kolaylaşır.
    let gun = sonraki_hedef(&k, 50, z, ebeveyn, Some(z - 86_400));
    assert_eq!(gun, sonraki_hedef(&k, 50, z, ebeveyn, Some(z - 180)));
    assert!(gun > taban * 14 / 10 && gun < taban * 15 / 10);
    // Takvimden geride kalınsa da mutlak ASERT'teki gibi sınıra fırlamaz.
    assert!(gun < yuvarla(&k.hedef_siniri));
    // Bekleme sınırı 0 ise eski kural (mutlak ASERT) geçerli.
    k.bekleme_siniri = 0;
    assert_eq!(
        sonraki_hedef(&k, 50, z, ebeveyn, Some(z - 30)),
        asert(&k, 50, z)
    );
}

// ------------------------------------------------------------------ takas kilidi

/// Ağaçtaki kilitli bir not.
struct KilitliNot {
    tutar: u64,
    rho: Ozet,
    rcm: Rcm,
    konum: u32,
}

const SIR: [u8; 32] = [9; 32];

/// Madencinin ilk ödülünü `ali` (alım) ve madencinin kendisi (iade) arasında kilitler.
fn kilitle(o: &mut Ortam, ali: &Ozet, iade_yuksekligi: u64) -> KilitliNot {
    let sahip = kilitli_sahip(&apk(ali), &apk(&o.sk), &takas_kilidi(&SIR), iade_yuksekligi);
    let g = o.odul_girdisi(&o.oduller[0].clone());
    let ucret = o.ucret();
    let tutar = 20 * ucret;
    let ustu = g.tutar - tutar - ucret;
    let zarflar = o.zarflar();
    let kok = o.z.durum().agac.kok();
    let bos = o.bos_girdi();
    let rc = rcm(&mut o.r);
    let t = Tanik {
        girdiler: [g, bos],
        ciktilar: [
            Cikti {
                apk: sahip,
                tutar,
                rcm: rc,
            },
            Cikti {
                apk: apk(&o.sk),
                tutar: ustu,
                rcm: rcm(&mut o.r),
            },
        ],
        ucret,
        kok,
        islem: Islem::baglam(&o.z.k.ag_kimligi, &zarflar),
    };
    let rho = t.nf(0);
    let a = t.acik();
    let kanit = o.z.kanitci().kanitla(&t).unwrap();
    let i = Islem {
        kok: a.kok,
        nf: a.nf,
        cm: a.cm,
        ucret,
        kosul: [None, None],
        zarflar,
        kanit,
    };
    o.havuz.islem_ekle(&mut o.z, i).unwrap();
    o.kaz();
    let konum = o
        .konum(&cm(&not_ic(&sahip, &rho), tutar, &rc))
        .expect("kilitli not ağaçta");
    KilitliNot {
        tutar,
        rho,
        rcm: rc,
        konum,
    }
}

/// Kilitli notu `sk` ile, verilen dal ve işlemde yazılan koşulla harcar.
fn kilit_harca(o: &mut Ortam, sk: Ozet, n: &KilitliNot, dal: KosulTanik, kosul: Kosul) -> Islem {
    let g = Girdi {
        sk,
        tutar: n.tutar,
        rho: n.rho,
        rcm: n.rcm,
        konum: n.konum,
        yol: o.z.durum().agac.yol(n.konum).unwrap(),
        bos: false,
        kosul: Some(dal),
    };
    let ucret = o.ucret();
    let zarflar = o.zarflar();
    let kok = o.z.durum().agac.kok();
    let bos = o.bos_girdi();
    let t = Tanik {
        girdiler: [g, bos],
        ciktilar: [
            Cikti {
                apk: apk(&sk),
                tutar: n.tutar - ucret,
                rcm: rcm(&mut o.r),
            },
            Cikti {
                apk: oz(&mut o.r),
                tutar: 0,
                rcm: rcm(&mut o.r),
            },
        ],
        ucret,
        kok,
        islem: Islem::baglam(&o.z.k.ag_kimligi, &zarflar),
    };
    let a = t.acik();
    let kanit = o.z.kanitci().kanitla(&t).unwrap();
    Islem {
        kok: a.kok,
        nf: a.nf,
        cm: a.cm,
        ucret,
        kosul: [Some(kosul), None],
        zarflar,
        kanit,
    }
}

fn alim(o: &Ortam, iade_yuksekligi: u64) -> KosulTanik {
    KosulTanik {
        iade: false,
        sart: alim_sarti(&takas_kilidi(&SIR)),
        kardes: kosul_dali(&apk(&o.sk), &iade_sarti(iade_yuksekligi)),
    }
}

fn iade(ali: &Ozet, iade_yuksekligi: u64) -> KosulTanik {
    KosulTanik {
        iade: true,
        sart: iade_sarti(iade_yuksekligi),
        kardes: kosul_dali(&apk(ali), &alim_sarti(&takas_kilidi(&SIR))),
    }
}

#[test]
fn takas_alici_sirri_gostererek_hemen_alir() {
    let mut o = Ortam::new(40);
    o.kaz_n(7);
    let ali = oz(&mut o.r);
    let ih = o.z.yukseklik() + 50;
    let n = kilitle(&mut o, &ali, ih);
    // Yanlış sır: düğüm şartı işlemdeki sırdan hesaplar, kanıt tutmaz.
    let mut yanlis = {
        let d = alim(&o, ih);
        kilit_harca(&mut o, ali, &n, d, Kosul::Alim { sir: SIR })
    };
    yanlis.kosul[0] = Some(Kosul::Alim { sir: [8; 32] });
    assert!(matches!(
        o.havuz.islem_ekle(&mut o.z, yanlis),
        Err(Hata::Kanit(_))
    ));
    // Doğru sır kabul; aynı notu iade etmek artık çift harcama.
    let i = {
        let d = alim(&o, ih);
        kilit_harca(&mut o, ali, &n, d, Kosul::Alim { sir: SIR })
    };
    let geri = Islem::coz(&i.kodla()).unwrap();
    assert_eq!(geri, i);
    o.havuz.islem_ekle(&mut o.z, i).unwrap();
    o.kaz();
    assert_eq!(o.havuz.islemler().count(), 0);
    while o.z.yukseklik() + 1 < ih {
        o.kaz();
    }
    let sk = o.sk;
    let i = kilit_harca(
        &mut o,
        sk,
        &n,
        iade(&ali, ih),
        Kosul::Iade { yukseklik: ih },
    );
    assert!(matches!(
        o.havuz.islem_ekle(&mut o.z, i),
        Err(Hata::CiftHarcama)
    ));
}

#[test]
fn takas_iadesi_sure_dolmadan_giremez_dolunca_girer() {
    let mut o = Ortam::new(41);
    o.kaz_n(7);
    let ali = oz(&mut o.r);
    let ih = o.z.yukseklik() + 4;
    let n = kilitle(&mut o, &ali, ih);
    let sk = o.sk;
    let erken = kilit_harca(
        &mut o,
        sk,
        &n,
        iade(&ali, ih),
        Kosul::Iade { yukseklik: ih },
    );
    assert_eq!(
        o.havuz.islem_ekle(&mut o.z, erken.clone()),
        Err(Hata::KilitAcilmadi)
    );
    // İşlemde daha erken bir yükseklik yazmak: kanıt iade şartını ih'ye bağladığı için düşer.
    let mut hileli = erken.clone();
    hileli.kosul[0] = Some(Kosul::Iade {
        yukseklik: o.z.yukseklik(),
    });
    assert!(matches!(
        o.havuz.islem_ekle(&mut o.z, hileli),
        Err(Hata::Kanit(_))
    ));
    while o.z.yukseklik() + 1 < ih {
        o.kaz();
    }
    let i = kilit_harca(
        &mut o,
        sk,
        &n,
        iade(&ali, ih),
        Kosul::Iade { yukseklik: ih },
    );
    o.havuz.islem_ekle(&mut o.z, i).unwrap();
    o.kaz();
    assert_eq!(o.z.yukseklik(), ih);
    assert_eq!(o.havuz.islemler().count(), 0);
    // Alıcı artık alamaz.
    let a = {
        let d = alim(&o, ih);
        kilit_harca(&mut o, ali, &n, d, Kosul::Alim { sir: SIR })
    };
    assert!(matches!(
        o.havuz.islem_ekle(&mut o.z, a),
        Err(Hata::CiftHarcama)
    ));
}
