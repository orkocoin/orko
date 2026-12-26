//! Harcama kanıtına saldırı testleri. Her saldırı ya kanıt üretiminde ya doğrulamada
//! düşmelidir; dürüst işlemler her zaman geçmelidir.

use p3_field::PrimeCharacteristicRing;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use wh_kanit::agac::{bos_dallar, yoldan_kok, DERINLIK};
use wh_kanit::ozet::*;
use wh_kanit::{ayar, odul_cm, odul_notu, Acik, Agac, Cikti, Girdi, Hata, Hile, Kanitci, Tanik};

const P: u32 = 0x7f00_0001;

fn oz(r: &mut StdRng) -> Ozet {
    core::array::from_fn(|_| f(r.random_range(0..P)))
}
fn rcm(r: &mut StdRng) -> Rcm {
    oz(r)[..RCM_N].try_into().unwrap()
}

struct Dunya {
    r: StdRng,
    agac: Agac,
    k: Kanitci,
}

/// Ağaçta duran ve sahibinin anahtarı bilinen bir not.
#[derive(Clone)]
struct Not {
    sk: Ozet,
    tutar: u64,
    rho: Ozet,
    rcm: Rcm,
    konum: u32,
}

impl Dunya {
    fn new(tohum: u64) -> Self {
        Self { r: StdRng::seed_from_u64(tohum), agac: Agac::new(), k: Kanitci::new() }
    }
    fn not_ekle(&mut self, sk: Ozet, tutar: u64) -> Not {
        let rho = oz(&mut self.r);
        let rc = rcm(&mut self.r);
        let c = cm(&not_ic(&apk(&sk), &rho), tutar, &rc);
        // Ağaçta yalnız olmasın: araya başka notlar da girsin.
        for _ in 0..self.r.random_range(0..3) {
            let x = oz(&mut self.r);
            self.agac.ekle(x);
        }
        let konum = self.agac.ekle(c).unwrap();
        Not { sk, tutar, rho, rcm: rc, konum }
    }
    fn girdi(&self, n: &Not) -> Girdi {
        Girdi {
            sk: n.sk,
            tutar: n.tutar,
            rho: n.rho,
            rcm: n.rcm,
            konum: n.konum,
            yol: self.agac.yol(n.konum).unwrap(),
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
    /// İki not harcayan, birini alıcıya birini kendine gönderen dürüst işlem.
    fn durust(&mut self) -> Tanik {
        let sk = oz(&mut self.r);
        let a = self.not_ekle(sk, 70_000);
        let b = self.not_ekle(sk, 30_000);
        let alici = oz(&mut self.r);
        Tanik {
            girdiler: [self.girdi(&a), self.girdi(&b)],
            ciktilar: [
                Cikti { apk: alici, tutar: 60_000, rcm: rcm(&mut self.r) },
                Cikti { apk: apk(&sk), tutar: 39_990, rcm: rcm(&mut self.r) },
            ],
            ucret: 10,
            kok: self.agac.kok(),
            islem: oz(&mut self.r),
        }
    }
    /// Saldırı: tanık ve açık değerler ne olursa olsun kanıt üretmeyi dener, sonra doğrular.
    /// Kabul edildiyse `true`.
    fn kabul(&self, t: &Tanik, acik: &Acik, h: &Hile) -> bool {
        match self.k.kanitla_ham(t, acik, h) {
            Ok(b) => self.k.dogrula(acik, &b).is_ok(),
            Err(_) => false,
        }
    }
}

fn parcalar(t: &Tanik) -> [F; 8] {
    Hile::durust(t).parcalar
}

/// Verilen parçalarla açık değerler (çıktı taahhütleri parçalardan kurulur).
fn acik_parcalarla(t: &Tanik, v: &[F; 8]) -> Acik {
    let mut a = t.acik();
    for j in 0..2 {
        let ic = not_ic(&t.ciktilar[j].apk, &a.nf[j]);
        a.cm[j] = sikistir(&ic, &cm_ikinci(v[4 + 2 * j], v[5 + 2 * j], &t.ciktilar[j].rcm), ET_CM);
    }
    a
}

// ------------------------------------------------------------------ dürüst işlemler

#[test]
fn durust_islem_kabul_edilir() {
    let mut d = Dunya::new(1);
    let t = d.durust();
    let b = d.k.kanitla(&t).unwrap();
    d.k.dogrula(&t.acik(), &b).unwrap();
}

#[test]
fn bos_girdili_islem_kabul_edilir() {
    let mut d = Dunya::new(2);
    let sk = oz(&mut d.r);
    let n = d.not_ekle(sk, 5_000);
    let bos = d.bos_girdi();
    let t = Tanik {
        girdiler: [d.girdi(&n), bos],
        ciktilar: [
            Cikti { apk: oz(&mut d.r), tutar: 4_990, rcm: rcm(&mut d.r) },
            Cikti { apk: apk(&sk), tutar: 0, rcm: rcm(&mut d.r) },
        ],
        ucret: 10,
        kok: d.agac.kok(),
        islem: oz(&mut d.r),
    };
    let b = d.k.kanitla(&t).unwrap();
    d.k.dogrula(&t.acik(), &b).unwrap();
}

#[test]
fn ciktidan_dogan_not_yeniden_harcanir() {
    let mut d = Dunya::new(3);
    let t1 = d.durust();
    let a1 = t1.acik();
    d.k.dogrula(&a1, &d.k.kanitla(&t1).unwrap()).unwrap();
    // Alıcı (çıktı 0) notunu ağaca eklenince harcar. Alıcının anahtarını biliyoruz diye
    // çıktıyı alıcı anahtarıyla yeniden kuruyoruz.
    let sk = oz(&mut d.r);
    let mut t1b = t1.clone();
    t1b.ciktilar[0].apk = apk(&sk);
    let a1b = t1b.acik();
    let konum = d.agac.ekle(a1b.cm[0]).unwrap();
    d.agac.ekle(a1b.cm[1]).unwrap();
    let not = Girdi {
        sk,
        tutar: t1b.ciktilar[0].tutar,
        rho: t1b.cikti_rho(0),
        rcm: t1b.ciktilar[0].rcm,
        konum,
        yol: d.agac.yol(konum).unwrap(),
        bos: false,
        kosul: None,
    };
    let bos = d.bos_girdi();
    let t2 = Tanik {
        girdiler: [not, bos],
        ciktilar: [
            Cikti { apk: oz(&mut d.r), tutar: 59_990, rcm: rcm(&mut d.r) },
            Cikti { apk: apk(&sk), tutar: 0, rcm: rcm(&mut d.r) },
        ],
        ucret: 10,
        kok: d.agac.kok(),
        islem: oz(&mut d.r),
    };
    let b = d.k.kanitla(&t2).unwrap();
    d.k.dogrula(&t2.acik(), &b).unwrap();
}

#[test]
fn odul_notu_harcanir() {
    let mut d = Dunya::new(4);
    let sk = oz(&mut d.r);
    let onceki = [7u8; 32];
    let on = odul_notu(&onceki);
    let ic = not_ic(&apk(&sk), &on.rho);
    let tutar = 429_153_442;
    let konum = d.agac.ekle(odul_cm(&ic, tutar, &onceki)).unwrap();
    let g = Girdi { sk, tutar, rho: on.rho, rcm: on.rcm, konum, yol: d.agac.yol(konum).unwrap(), bos: false, kosul: None };
    let bos = d.bos_girdi();
    let t = Tanik {
        girdiler: [g, bos],
        ciktilar: [
            Cikti { apk: oz(&mut d.r), tutar: tutar - 10, rcm: rcm(&mut d.r) },
            Cikti { apk: apk(&sk), tutar: 0, rcm: rcm(&mut d.r) },
        ],
        ucret: 10,
        kok: d.agac.kok(),
        islem: oz(&mut d.r),
    };
    d.k.dogrula(&t.acik(), &d.k.kanitla(&t).unwrap()).unwrap();
    // Aynı madencinin başka bloktaki ödülü farklı iç özet taşır: bloklar bağlanamaz.
    let ic2 = not_ic(&apk(&sk), &odul_notu(&[8u8; 32]).rho);
    assert_ne!(ic, ic2);
}

#[test]
fn en_buyuk_tutar_gecer() {
    let mut d = Dunya::new(5);
    let sk = oz(&mut d.r);
    let n = d.not_ekle(sk, AZAMI_TUTAR);
    let bos = d.bos_girdi();
    let t = Tanik {
        girdiler: [d.girdi(&n), bos],
        ciktilar: [
            Cikti { apk: oz(&mut d.r), tutar: AZAMI_TUTAR - 1, rcm: rcm(&mut d.r) },
            Cikti { apk: apk(&sk), tutar: 0, rcm: rcm(&mut d.r) },
        ],
        ucret: 1,
        kok: d.agac.kok(),
        islem: oz(&mut d.r),
    };
    d.k.dogrula(&t.acik(), &d.k.kanitla(&t).unwrap()).unwrap();
}

// ------------------------------------------------------------------ para basma

#[test]
fn para_basma_reddedilir() {
    let mut d = Dunya::new(10);
    let mut t = d.durust();
    t.ciktilar[0].tutar += 1;
    assert!(!d.kabul(&t, &t.acik(), &Hile::durust(&t)));
}

#[test]
fn ust_parcadan_para_basma_reddedilir() {
    // Alt parçalar dengede kalır, çıktı üst parçadan 2^28 parça fazla.
    let mut d = Dunya::new(16);
    let mut t = d.durust();
    t.ciktilar[0].tutar += 1 << PARCA_BIT;
    assert!(!d.kabul(&t, &t.acik(), &Hile::durust(&t)));
}

#[test]
fn cikti_taahhudu_dengedekinden_buyuk_tutar_tasiyamaz() {
    // Denge küçük tutarla kurulur ama zincire büyük tutarlı not taahhüdü yazılır.
    let mut d = Dunya::new(17);
    let t = d.durust();
    let mut a = t.acik();
    let c = &t.ciktilar[0];
    a.cm[0] = cm(&not_ic(&c.apk, &a.nf[0]), c.tutar + 1_000_000, &c.rcm);
    assert!(!d.kabul(&t, &a, &Hile::durust(&t)));
}

#[test]
fn ucreti_eksik_bildirip_para_basma_reddedilir() {
    let mut d = Dunya::new(11);
    let t = d.durust();
    let mut a = t.acik();
    a.ucret = 0; // gerçek fark 10; ücret 0 denirse 10 parça yoktan çıkar
    assert!(!d.kabul(&t, &a, &Hile::durust(&t)));
}

#[test]
fn alan_tasmasi_hilesi_reddedilir() {
    // Çıktı parçalarından biri "eksi" (alan modülüne sarılmış) olsun: alan aritmetiğinde
    // denge tutar ama gerçekte para basılır. Aralık denetimi yakalamalı.
    let mut d = Dunya::new(12);
    let t = d.durust();
    let mut v = parcalar(&t);
    let k = 1_000_000u32;
    v[4] += f(k);
    v[6] -= f(k);
    let a = acik_parcalarla(&t, &v);
    assert!(!d.kabul(&t, &a, &Hile { parcalar: v, ..Hile::durust(&t) }));
}

#[test]
fn ust_parca_tasmasi_hilesi_reddedilir() {
    let mut d = Dunya::new(13);
    let t = d.durust();
    let mut v = parcalar(&t);
    v[5] += F::ONE;
    v[7] -= F::ONE;
    let a = acik_parcalarla(&t, &v);
    assert!(!d.kabul(&t, &a, &Hile { parcalar: v, ..Hile::durust(&t) }));
}

#[test]
fn asiri_buyuk_tutar_reddedilir() {
    let mut d = Dunya::new(14);
    let mut t = d.durust();
    t.ciktilar[0].tutar = AZAMI_TUTAR + 1;
    assert_eq!(d.k.kanitla(&t), Err(Hata::TanikTutarsiz));
    // Parça 2^28 ya da büyük: aralık denetimi.
    let t = d.durust();
    let mut v = parcalar(&t);
    v[4] += f(1 << PARCA_BIT);
    v[5] -= F::ONE;
    let a = acik_parcalarla(&t, &v);
    assert!(!d.kabul(&t, &a, &Hile { parcalar: v, ..Hile::durust(&t) }));
}

#[test]
fn bos_girdiye_tutar_koymak_reddedilir() {
    let mut d = Dunya::new(15);
    let sk = oz(&mut d.r);
    let n = d.not_ekle(sk, 5_000);
    let mut bos = d.bos_girdi();
    bos.tutar = 1_000_000;
    let t = Tanik {
        girdiler: [d.girdi(&n), bos],
        ciktilar: [
            Cikti { apk: oz(&mut d.r), tutar: 1_004_990, rcm: rcm(&mut d.r) },
            Cikti { apk: apk(&sk), tutar: 0, rcm: rcm(&mut d.r) },
        ],
        ucret: 10,
        kok: d.agac.kok(),
        islem: oz(&mut d.r),
    };
    assert!(!d.kabul(&t, &t.acik(), &Hile::durust(&t)));
}

// ------------------------------------------------------------------ olmayan ya da başkasının notu

#[test]
fn agacta_olmayan_not_reddedilir() {
    let mut d = Dunya::new(20);
    let mut t = d.durust();
    t.girdiler[0].rho = oz(&mut d.r); // böyle bir not ağaçta yok
    assert!(!d.kabul(&t, &t.acik(), &Hile::durust(&t)));
}

#[test]
fn sahte_merkle_yolu_reddedilir() {
    let mut d = Dunya::new(21);
    let mut t = d.durust();
    t.girdiler[1].yol[7] = oz(&mut d.r);
    assert!(!d.kabul(&t, &t.acik(), &Hile::durust(&t)));
    let mut t = d.durust();
    t.girdiler[0].konum ^= 1; // yanlış konum biti
    assert!(!d.kabul(&t, &t.acik(), &Hile::durust(&t)));
}

#[test]
fn eski_ya_da_sahte_kok_reddedilir() {
    let mut d = Dunya::new(22);
    let t = d.durust();
    let mut a = t.acik();
    a.kok = oz(&mut d.r);
    assert!(!d.kabul(&t, &a, &Hile::durust(&t)));
}

#[test]
fn baskasinin_notunu_harcamak_reddedilir() {
    let mut d = Dunya::new(23);
    let mut t = d.durust();
    t.girdiler[0].sk = oz(&mut d.r); // notun sahibi başka
    assert!(!d.kabul(&t, &t.acik(), &Hile::durust(&t)));
}

// ------------------------------------------------------------------ nullifier ve rho

#[test]
fn sahte_nullifier_reddedilir() {
    let mut d = Dunya::new(30);
    let t = d.durust();
    // Saldırgan açık nullifier'ı değiştirir ve çıktıyı da ona göre tutarlı kurar;
    // yalnız "nf doğru türetildi" kuralı durdurabilir.
    let sahte = oz(&mut d.r);
    let mut a = t.acik();
    a.nf[0] = sahte;
    a.cm[0] = cm(&not_ic(&t.ciktilar[0].apk, &sahte), t.ciktilar[0].tutar, &t.ciktilar[0].rcm);
    let mut h = Hile::durust(&t);
    h.cikti_rho[0] = sahte;
    assert!(!d.kabul(&t, &a, &h));
}

#[test]
fn ayni_notu_iki_girdide_harcamak_reddedilir() {
    let mut d = Dunya::new(31);
    let mut t = d.durust();
    t.girdiler[1] = t.girdiler[0].clone();
    t.ciktilar[0].tutar = 130_000;
    t.ciktilar[1].tutar = 0;
    t.ucret = 10;
    assert_eq!(t.acik().denetle(), Err(Hata::AyniNullifier));
    assert_eq!(d.k.kanitla(&t), Err(Hata::AyniNullifier));
}

#[test]
fn ayni_notu_baska_nullifier_anahtariyla_ikinci_kez_harcamak_reddedilir() {
    // Not bir kez dürüstçe harcanır. Saldırgan aynı notu, nullifier'ı başka bir anahtardan
    // türeterek yeniden harcamak ister: yeni nullifier zincirde görülmemiş olurdu.
    let mut d = Dunya::new(33);
    let t = d.durust();
    d.k.dogrula(&t.acik(), &d.k.kanitla(&t).unwrap()).unwrap();
    let baska = oz(&mut d.r);
    let yeni_nf = nf(&nk(&baska), &t.girdiler[0].rho);
    let mut a = t.acik();
    assert_ne!(yeni_nf, a.nf[0]);
    a.nf[0] = yeni_nf;
    a.cm[0] = cm(&not_ic(&t.ciktilar[0].apk, &yeni_nf), t.ciktilar[0].tutar, &t.ciktilar[0].rcm);
    let mut h = Hile::durust(&t);
    h.nk_sk[0] = baska;
    h.cikti_rho[0] = yeni_nf;
    assert!(!d.kabul(&t, &a, &h));
}

#[test]
fn ciktiya_serbest_rho_koymak_reddedilir() {
    // rho girdinin nullifier'ı olmalı. Serbest rho, aynı nullifier'ı veren iki not
    // yaratıp birini harcanamaz kılmaya ("faerie gold") izin verirdi.
    let mut d = Dunya::new(32);
    let t = d.durust();
    let mut a = t.acik();
    let serbest_rho = oz(&mut d.r);
    a.cm[0] = cm(&not_ic(&t.ciktilar[0].apk, &serbest_rho), t.ciktilar[0].tutar, &t.ciktilar[0].rcm);
    let mut h = Hile::durust(&t);
    h.cikti_rho[0] = serbest_rho;
    assert!(!d.kabul(&t, &a, &h));
}

// ------------------------------------------------------------------ kanıtın bağlandığı şeyler

#[test]
fn kanit_baska_isleme_ya_da_ucrete_tasinamaz() {
    let mut d = Dunya::new(40);
    let t = d.durust();
    let b = d.k.kanitla(&t).unwrap();
    let mut a = t.acik();
    a.islem = oz(&mut d.r);
    assert_eq!(d.k.dogrula(&a, &b), Err(Hata::KanitGecersiz));
    let mut a = t.acik();
    a.ucret = 9;
    assert_eq!(d.k.dogrula(&a, &b), Err(Hata::KanitGecersiz));
    let mut a = t.acik();
    a.cm.swap(0, 1);
    assert_eq!(d.k.dogrula(&a, &b), Err(Hata::KanitGecersiz));
    let mut a = t.acik();
    a.nf.swap(0, 1);
    assert_eq!(d.k.dogrula(&a, &b), Err(Hata::KanitGecersiz));
}

#[test]
fn bozuk_kanit_cokertmeden_reddedilir() {
    let mut d = Dunya::new(41);
    let t = d.durust();
    let a = t.acik();
    let b = d.k.kanitla(&t).unwrap();
    assert!(d.k.dogrula(&a, &[]).is_err());
    assert!(d.k.dogrula(&a, &b[..b.len() / 2]).is_err());
    let mut fazla = b.clone();
    fazla.push(0);
    assert!(d.k.dogrula(&a, &fazla).is_err());
    for i in 0..60 {
        let mut c = b.clone();
        let yer = d.r.random_range(0..c.len());
        c[yer] ^= 1 << (i % 8);
        assert!(d.k.dogrula(&a, &c).is_err(), "bozulmuş bayt {yer} kabul edildi");
    }
    let rastgele: Vec<u8> = (0..b.len()).map(|_| d.r.random()).collect();
    assert!(d.k.dogrula(&a, &rastgele).is_err());
}

#[test]
fn ayni_tanigin_iki_kaniti_farklidir() {
    // Sıfır bilgi: kanıtlar rastgele örtülüdür, aynı tanık aynı baytları vermez.
    let mut d = Dunya::new(42);
    let t = d.durust();
    assert_ne!(d.k.kanitla(&t).unwrap(), d.k.kanitla(&t).unwrap());
}

#[test]
fn uzlasma_ayari_128_biti_saglar() {
    let k = Kanitci::new();
    assert!(ayar::guvenlik_biti(&k.air, k.ayar) >= 128);
}

// ------------------------------------------------------------------ yardımcılar

#[test]
fn agac_yollari_koke_ulasir() {
    let mut r = StdRng::seed_from_u64(50);
    let mut a = Agac::new();
    assert_eq!(a.kok(), bos_dallar()[DERINLIK]);
    let mut yapraklar = vec![];
    for _ in 0..37 {
        let y = oz(&mut r);
        a.ekle(y);
        yapraklar.push(y);
        for (i, y) in yapraklar.iter().enumerate() {
            assert_eq!(yoldan_kok(y, i as u32, &a.yol(i as u32).unwrap()), a.kok());
        }
    }
    assert!(a.yol(37).is_none());
}

#[test]
fn agac_geri_kesilince_eski_hali_aynen_doner() {
    let mut r = StdRng::seed_from_u64(53);
    let mut a = Agac::new();
    let mut kokler = vec![a.kok()];
    let mut yapraklar = vec![];
    for _ in 0..40 {
        let y = oz(&mut r);
        a.ekle(y);
        yapraklar.push(y);
        kokler.push(a.kok());
    }
    for boyut in [39u64, 33, 32, 17, 16, 5, 1, 0] {
        a.kes(boyut);
        assert_eq!(a.kok(), kokler[boyut as usize], "boyut {boyut}");
        assert_eq!(a.boyut(), boyut);
        for i in 0..boyut as u32 {
            assert_eq!(yoldan_kok(&yapraklar[i as usize], i, &a.yol(i).unwrap()), a.kok());
        }
    }
    // Kesildikten sonra yeniden eklemek aynı ağacı verir.
    for (i, y) in yapraklar.iter().enumerate() {
        a.ekle(*y);
        assert_eq!(a.kok(), kokler[i + 1]);
    }
}

#[test]
fn etiketler_kullanimlari_ayirir() {
    let mut r = StdRng::seed_from_u64(51);
    let (x, y) = (oz(&mut r), oz(&mut r));
    let hepsi = [ET_APK, ET_NK, ET_IC, ET_CM, ET_NF, ET_MERKLE, ET_MERKLE + 31];
    for (i, a) in hepsi.iter().enumerate() {
        for b in &hepsi[i + 1..] {
            assert_ne!(sikistir(&x, &y, *a), sikistir(&x, &y, *b));
        }
    }
    assert_ne!(apk(&x), nk(&x));
}

#[test]
fn ozet_kodlamasi_kanoniktir() {
    let mut r = StdRng::seed_from_u64(52);
    let o = oz(&mut r);
    assert_eq!(ozet_coz(&ozet_bayt(&o)), Some(o));
    let mut b = ozet_bayt(&o);
    b[0..4].copy_from_slice(&P.to_le_bytes()); // modül: kanonik değil
    assert_eq!(ozet_coz(&b), None);
}

// ------------------------------------------------------------------ bozuk kanıt (karıştırma)

/// Ağdan gelen kanıt baytları ne kadar bozuk olursa olsun doğrulayıcı yalnız "geçersiz" der:
/// kabul etmez, yakalanmamış panik çıkarmaz. Programlar her panikte kapanır; yakalanması
/// gereken kütüphane paniği `panik_yakalaniyor` ile ayırt edilir, yoksa bozuk kanıt düğümü
/// uzaktan kapatırdı.
#[test]
fn bozuk_kanitlar_cokertmeden_reddedilir() {
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
    static DISARIDA: AtomicU64 = AtomicU64::new(0);
    let eski = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |b| {
        if !wh_kanit::panik_yakalaniyor() {
            DISARIDA.fetch_add(1, SeqCst);
            eski(b);
        }
    }));

    let mut d = Dunya::new(77);
    let t = d.durust();
    let acik = t.acik();
    let iyi = d.k.kanitla(&t).unwrap();
    assert!(d.k.dogrula(&acik, &iyi).is_ok());
    let tur: usize = std::env::var("WH_KARISTIRMA").ok().and_then(|x| x.parse().ok()).unwrap_or(3000);
    let mut r = StdRng::seed_from_u64(0x0BAD_C0DE);
    let (mut reddedilen, once) = (0usize, wh_kanit::yakalanan_panik());
    for i in 0..tur {
        let mut b = iyi.clone();
        match i % 6 {
            0 => {
                for _ in 0..r.random_range(1..9) {
                    let k = r.random_range(0..b.len());
                    b[k] ^= 1 << r.random_range(0..8);
                }
            }
            1 => b.truncate(r.random_range(0..b.len())),
            2 => {
                let n = r.random_range(1..64);
                b.extend((0..n).map(|_| r.random::<u8>()));
            }
            3 => {
                let a = r.random_range(0..b.len());
                let s = (a + r.random_range(1..256)).min(b.len());
                b[a..s].fill(0);
            }
            4 => {
                let a = r.random_range(0..b.len());
                b[a] = r.random();
                let c = r.random_range(0..b.len());
                b.swap(a, c);
            }
            _ => b = (0..r.random_range(0..4096)).map(|_| r.random::<u8>()).collect(),
        }
        if b == iyi {
            continue;
        }
        assert!(d.k.dogrula(&acik, &b).is_err(), "bozuk kanıt kabul edildi (tur {i})");
        reddedilen += 1;
    }
    // Doğru kanıt yanlış açık değerlerle de geçmez.
    let mut a2 = acik;
    a2.ucret += 1;
    assert!(d.k.dogrula(&a2, &iyi).is_err());
    let _ = std::panic::take_hook();
    assert_eq!(DISARIDA.load(SeqCst), 0, "yakalanmamış panik");
    println!("{reddedilen} bozuk kanıt reddedildi; kütüphanede yakalanan panik: {}", wh_kanit::yakalanan_panik() - once);
}
