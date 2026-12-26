//! Takas kilidi (iki dallı koşul) için kanıt testleri. Dürüst alım ve iade geçmeli; yanlış
//! taraf, yanlış dal, değiştirilmiş şart ve gizlenmiş kilit düşmeli. Alım ve iade aynı
//! nullifier'ı vermeli: ikisi birden olamaz.

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use wh_kanit::agac::DERINLIK;
use wh_kanit::ozet::*;
use wh_kanit::{Acik, Agac, Cikti, Girdi, Hile, KosulAcik, KosulTanik, Kanitci, Tanik};

const P: u32 = 0x7f00_0001;
const KILIT: [u8; 32] = [7; 32];
const IADE: u64 = 1_000;

fn oz(r: &mut StdRng) -> Ozet {
    core::array::from_fn(|_| f(r.random_range(0..P)))
}
fn rcm(r: &mut StdRng) -> Rcm {
    oz(r)[..RCM_N].try_into().unwrap()
}

struct Takas {
    r: StdRng,
    agac: Agac,
    k: Kanitci,
    ali: Ozet,
    ayse: Ozet,
    /// Kilitli not: sahip alanı, tutar, rho, rcm, konum.
    sahip: Ozet,
    rho: Ozet,
    rcm: Rcm,
    konum: u32,
}

const TUTAR: u64 = 50_000;

impl Takas {
    fn new(tohum: u64) -> Self {
        let mut r = StdRng::seed_from_u64(tohum);
        let (ali, ayse) = (oz(&mut r), oz(&mut r));
        let sahip = kilitli_sahip(&apk(&ali), &apk(&ayse), &KILIT, IADE);
        let (rho, rc) = (oz(&mut r), rcm(&mut r));
        let mut agac = Agac::new();
        agac.ekle(oz(&mut r));
        let konum = agac.ekle(cm(&not_ic(&sahip, &rho), TUTAR, &rc)).unwrap();
        agac.ekle(oz(&mut r));
        Self { r, agac, k: Kanitci::new(), ali, ayse, sahip, rho, rcm: rc, konum }
    }

    fn alim_dali(&self) -> KosulTanik {
        KosulTanik { iade: false, sart: alim_sarti(&KILIT), kardes: kosul_dali(&apk(&self.ayse), &iade_sarti(IADE)) }
    }
    fn iade_dali(&self) -> KosulTanik {
        KosulTanik { iade: true, sart: iade_sarti(IADE), kardes: kosul_dali(&apk(&self.ali), &alim_sarti(&KILIT)) }
    }

    /// Kilitli notu `sk` ile ve verilen dalla harcayan işlem; tutar `sk`'nın sahibine gider.
    fn islem(&mut self, sk: Ozet, kosul: Option<KosulTanik>) -> Tanik {
        let g = Girdi {
            sk,
            tutar: TUTAR,
            rho: self.rho,
            rcm: self.rcm,
            konum: self.konum,
            yol: self.agac.yol(self.konum).unwrap(),
            bos: false,
            kosul,
        };
        let bos = Girdi {
            sk: oz(&mut self.r),
            tutar: 0,
            rho: oz(&mut self.r),
            rcm: rcm(&mut self.r),
            konum: 0,
            yol: [SIFIR; DERINLIK],
            bos: true,
            kosul: None,
        };
        Tanik {
            girdiler: [g, bos],
            ciktilar: [
                Cikti { apk: apk(&sk), tutar: TUTAR - 10, rcm: rcm(&mut self.r) },
                Cikti { apk: oz(&mut self.r), tutar: 0, rcm: rcm(&mut self.r) },
            ],
            ucret: 10,
            kok: self.agac.kok(),
            islem: oz(&mut self.r),
        }
    }

    fn kabul(&self, t: &Tanik, acik: &Acik) -> bool {
        match self.k.kanitla_ham(t, acik, &Hile::durust(t)) {
            Ok(b) => self.k.dogrula(acik, &b).is_ok(),
            Err(_) => false,
        }
    }
}

#[test]
fn alici_sirla_alir() {
    let mut d = Takas::new(1);
    let t = d.islem(d.ali, Some(d.alim_dali()));
    assert_eq!(t.girdiler[0].sahip(), d.sahip);
    let a = t.acik();
    assert_eq!(a.kosul[0], Some(KosulAcik { iade: false, sart: alim_sarti(&KILIT) }));
    assert_eq!(a.kosul[1], None);
    let b = d.k.kanitla(&t).unwrap();
    d.k.dogrula(&a, &b).unwrap();
}

#[test]
fn iade_eden_geri_alir() {
    let mut d = Takas::new(2);
    let t = d.islem(d.ayse, Some(d.iade_dali()));
    assert_eq!(t.girdiler[0].sahip(), d.sahip);
    let b = d.k.kanitla(&t).unwrap();
    d.k.dogrula(&t.acik(), &b).unwrap();
}

#[test]
fn alim_ve_iade_ayni_nullifieri_verir() {
    let mut d = Takas::new(3);
    let alim = d.islem(d.ali, Some(d.alim_dali()));
    let iade = d.islem(d.ayse, Some(d.iade_dali()));
    assert_eq!(alim.nf(0), iade.nf(0));
    assert_eq!(alim.nf(0), nf(&d.sahip, &d.rho));
}

#[test]
fn iade_eden_alim_dalini_kullanamaz() {
    let mut d = Takas::new(4);
    let t = d.islem(d.ayse, Some(d.alim_dali()));
    assert!(!d.kabul(&t, &t.acik()));
}

#[test]
fn alici_iade_dalini_kullanamaz() {
    let mut d = Takas::new(5);
    let t = d.islem(d.ali, Some(d.iade_dali()));
    assert!(!d.kabul(&t, &t.acik()));
}

#[test]
fn yabanci_hicbir_dali_kullanamaz() {
    let mut d = Takas::new(6);
    let yabanci = oz(&mut d.r);
    for dal in [d.alim_dali(), d.iade_dali()] {
        let t = d.islem(yabanci, Some(dal));
        assert!(!d.kabul(&t, &t.acik()));
    }
}

#[test]
fn acik_sart_degistirilemez() {
    let mut d = Takas::new(7);
    let t = d.islem(d.ali, Some(d.alim_dali()));
    let mut a = t.acik();
    a.kosul[0] = Some(KosulAcik { iade: false, sart: alim_sarti(&[8; 32]) });
    assert!(!d.kabul(&t, &a));
    // İade dalında daha erken bir yükseklik bildirmek de olmaz.
    let t = d.islem(d.ayse, Some(d.iade_dali()));
    let mut a = t.acik();
    a.kosul[0] = Some(KosulAcik { iade: true, sart: iade_sarti(IADE - 1) });
    assert!(!d.kabul(&t, &a));
}

#[test]
fn dal_yonu_degistirilemez() {
    let mut d = Takas::new(8);
    // Alım dalıyla harcayıp açıkta "iade" demek: düğüm şartı yanlış yorumlar diye ayrı düşmeli.
    let t = d.islem(d.ali, Some(d.alim_dali()));
    let mut a = t.acik();
    a.kosul[0] = Some(KosulAcik { iade: true, sart: alim_sarti(&KILIT) });
    assert!(!d.kabul(&t, &a));
}

#[test]
fn kilit_gizlenemez() {
    let mut d = Takas::new(9);
    let t = d.islem(d.ali, Some(d.alim_dali()));
    let mut a = t.acik();
    a.kosul[0] = None;
    assert!(!d.kabul(&t, &a));
}

#[test]
fn kilitli_not_normal_not_gibi_harcanamaz() {
    let mut d = Takas::new(10);
    for sk in [d.ali, d.ayse] {
        let t = d.islem(sk, None);
        assert!(!d.kabul(&t, &t.acik()));
    }
}

#[test]
fn normal_not_kilitli_gibi_harcanamaz() {
    // Ali'nin normal notu: sahibi apk(ali). Kilit dalıyla harcanmaya çalışılırsa ağaçta yok.
    let mut d = Takas::new(11);
    let rho = oz(&mut d.r);
    let rc = rcm(&mut d.r);
    let konum = d.agac.ekle(cm(&not_ic(&apk(&d.ali), &rho), TUTAR, &rc)).unwrap();
    d.rho = rho;
    d.rcm = rc;
    d.konum = konum;
    let t = d.islem(d.ali, Some(d.alim_dali()));
    assert!(!d.kabul(&t, &t.acik()));
}

#[test]
fn kilitli_not_ikinci_bir_nullifierla_harcanamaz() {
    // Alıcı kendi nk'siyle farklı bir nullifier bildirse, aynı not iade ile bir kez daha
    // harcanabilirdi. Devre kilitli notta nullifier'ı koşuldan türetmeye zorlar.
    let mut d = Takas::new(12);
    let t = d.islem(d.ali, Some(d.alim_dali()));
    let mut a = t.acik();
    a.nf[0] = nf(&nk(&d.ali), &d.rho);
    let ic = not_ic(&t.ciktilar[0].apk, &a.nf[0]);
    a.cm[0] = cm(&ic, t.ciktilar[0].tutar, &t.ciktilar[0].rcm);
    let mut h = Hile::durust(&t);
    h.cikti_rho[0] = a.nf[0];
    let kabul = match d.k.kanitla_ham(&t, &a, &h) {
        Ok(b) => d.k.dogrula(&a, &b).is_ok(),
        Err(_) => false,
    };
    assert!(!kabul);
}
