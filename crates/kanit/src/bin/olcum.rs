//! Kanıt ölçümü: boyut, üretim ve doğrulama süresi, güvenlik biti.
//! Çalıştır: cargo run --release -p wh-kanit --bin kanit-olcum

use std::time::Instant;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use wh_kanit::ozet::*;
use wh_kanit::{ayar, Agac, Cikti, Girdi, Kanitci, Tanik};

fn oz(r: &mut StdRng) -> Ozet {
    core::array::from_fn(|_| f(r.random_range(0..F_ORDER)))
}
const F_ORDER: u32 = 0x7f00_0001;

fn main() {
    let mut r = StdRng::seed_from_u64(1);
    let k = Kanitci::new();
    let sk = oz(&mut r);
    let mut agac = Agac::new();
    let mut notlar = vec![];
    for i in 0..2u64 {
        let rho = oz(&mut r);
        let rcm: Rcm = oz(&mut r)[..RCM_N].try_into().unwrap();
        let tutar = 1_000 + i;
        let c = cm(&not_ic(&apk(&sk), &rho), tutar, &rcm);
        let konum = agac.ekle(c).unwrap();
        notlar.push((rho, rcm, tutar, konum));
    }
    let girdi = |i: usize| Girdi {
        sk,
        tutar: notlar[i].2,
        rho: notlar[i].0,
        rcm: notlar[i].1,
        konum: notlar[i].3,
        yol: agac.yol(notlar[i].3).unwrap(),
        bos: false,
            kosul: None,
    };
    let t = Tanik {
        girdiler: [girdi(0), girdi(1)],
        ciktilar: [
            Cikti { apk: oz(&mut r), tutar: 1500, rcm: oz(&mut r)[..RCM_N].try_into().unwrap() },
            Cikti { apk: apk(&sk), tutar: 491, rcm: oz(&mut r)[..RCM_N].try_into().unwrap() },
        ],
        ucret: 10,
        kok: agac.kok(),
        islem: oz(&mut r),
    };
    println!("güvenlik: {} bit", ayar::guvenlik_biti(&k.air, k.ayar));
    if std::env::args().any(|a| a == "tara") {
        for lb in 8..=10 {
            for la in 2..=4 {
                for son in [4, 5, 6, 7] {
                    for pow in [20, 22] {
                        let mut a = ayar::Ayar { log_blowup: lb, log_arity: la, cap: 0, sorgu: 1, son, pow };
                        let Some(q) = (1..=54).find(|&q| { a.sorgu = q; ayar::guvenlik_biti(&k.air, a) >= 128 }) else { continue };
                        a.sorgu = q;
                        let kk = Kanitci { air: wh_kanit::devre::HarcamaAir::new(), ayar: a };
                        let t0 = Instant::now();
                        let b = kk.kanitla(&t).unwrap();
                        let s = t0.elapsed().as_secs_f64();
                        kk.dogrula(&t.acik(), &b).unwrap();
                        println!("blowup 2^{lb} arity 2^{la} son {son} pow {pow} sorgu {q}: {} B, {:.2} sn", b.len(), s);
                    }
                }
            }
        }
        return;
    }
    let _ = k.kanitla(&t).unwrap();
    let mut sureler = vec![];
    let mut kanit = vec![];
    for _ in 0..5 {
        let a = Instant::now();
        kanit = k.kanitla(&t).unwrap();
        sureler.push(a.elapsed().as_secs_f64());
    }
    sureler.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let a = Instant::now();
    for _ in 0..20 {
        k.dogrula(&t.acik(), &kanit).unwrap();
    }
    let dog = a.elapsed().as_secs_f64() / 20.0;
    println!(
        "kanıt {} bayt ({:.1} KB), üretim ortanca {:.2} sn, doğrulama {:.1} ms",
        kanit.len(),
        kanit.len() as f64 / 1024.0,
        sureler[2],
        dog * 1000.0
    );
}
