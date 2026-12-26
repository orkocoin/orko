//! Para transferi simülasyonu: Ayşe → Barış. Gerçek zincir, cüzdan ve kanıt kodu; ana ağ süreleri.
//! Yalnız saat sanaldır, kazım işi kolaylaştırılmıştır (RandomX yerine test işi), ağ gecikmesi varsayımdır.
//! Çalıştır: cargo run --release -p wh-cuzdan --example transfer

use std::sync::Arc;
use std::time::Instant;

use wh_cuzdan::{Cuzdan, Tohum};
use wh_kanit::Kanitci;
use wh_zincir::is::TestIsi;
use wh_zincir::kazici::{kaz, taslak};
use wh_zincir::tipler::Blok;
use wh_zincir::{Havuz, Kurallar, Sonuc, Zincir, COIN};

/// İşlemin madencilere ulaşması (Tor + Dandelion++): varsayım, sn.
const YAYILMA: f64 = 10.0;

struct Rng(u64);
impl Rng {
    fn bir(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn blok_arasi(&mut self) -> f64 {
        -30.0 * (1.0 - self.bir()).ln()
    }
}

fn kurallar() -> Kurallar {
    let y = Kurallar::yerel();
    Kurallar { ilk_hedef: y.ilk_hedef >> 4, hedef_siniri: y.hedef_siniri, ilk_damga: 4, asgari_damga: 1, ..Kurallar::ana() }
}

struct Ag {
    z: Zincir,
    havuz: Havuz,
    t: f64,
}

impl Ag {
    fn new(kn: &Arc<Kanitci>) -> Self {
        Self { z: Zincir::kanitciyla(kurallar(), Arc::new(TestIsi), kn.clone()), havuz: Havuz::new(), t: 0.0 }
    }
    fn saat(&self) -> u64 {
        self.z.k.genesis_zaman + self.t as u64
    }
    fn kaz(&mut self, m: &Cuzdan, sonra: f64) -> Blok {
        self.t += sonra;
        let on = self.z.uc();
        let s = self.saat();
        let mut b = taslak(&mut self.z, &self.havuz, m.odul_ic(&on), s).unwrap();
        assert!(kaz(self.z.pow(), &self.z.rx_anahtar(&on), &mut b, u64::MAX));
        self.ekle(b.clone());
        b
    }
    fn ekle(&mut self, b: Blok) -> Sonuc {
        let s = self.saat() + 60;
        let r = self.z.ekle(b, s).unwrap();
        if let Sonuc::UcDegisti { cikan, .. } = &r {
            self.havuz.uc_degisti(&mut self.z, cikan);
        }
        r
    }
}

fn c(x: u64) -> f64 {
    x as f64 / COIN as f64
}
fn yaz(t: f64, ad: &str, a: &Cuzdan, b: &Cuzdan) {
    let (x, y) = (a.bakiye(), b.bakiye());
    println!(
        "  {:>3} dk {:>2} sn | {ad:<44} | Ayşe harcanabilir {:>9.4} yolda {:>7.4} | Barış harcanabilir {:>7.4} yolda {:>7.4}",
        t as u64 / 60, t as u64 % 60, c(x.harcanabilir), c(x.gonderimde), c(y.harcanabilir), c(y.gonderimde)
    );
}

/// Ayşe'nin olgun ödülleri, Barış'ın kayıtlı adresi olan başlangıç. Madenci ayrı kişidir.
struct Sahne {
    ag: Ag,
    bloklar: Vec<Blok>,
    a: Cuzdan,
    b: Cuzdan,
    m: Cuzdan,
    ta: Tohum,
}
fn sahne(kn: &Arc<Kanitci>, r: &mut Rng) -> Sahne {
    let k = kurallar();
    let ta = Tohum::yeni();
    let (mut a, mut b, m) = (Cuzdan::new(&ta, k.clone()), Cuzdan::new(&Tohum::yeni(), k.clone()), Cuzdan::new(&Tohum::yeni(), k.clone()));
    let mut ag = Ag::new(kn);
    let mut bloklar = vec![];
    // Tek ödül Ayşe'nin: tek notu olsun, "yolda" kilidi açık görülsün.
    bloklar.push(ag.kaz(&a, r.blok_arasi()));
    for h in 2..=100 {
        bloklar.push(ag.kaz(&m, r.blok_arasi()));
        if h == 100 {
            a.esitle(&ag.z).unwrap();
            assert_eq!(a.bakiye().harcanabilir, 0, "ödül 100. bloktan önce harcanamaz");
        }
    }
    let rb = b.kayit(&ag.z).unwrap();
    let ra = a.kayit(&ag.z).unwrap();
    ag.havuz.kayit_ekle(&ag.z, rb).unwrap();
    ag.havuz.kayit_ekle(&ag.z, ra).unwrap();
    bloklar.push(ag.kaz(&m, r.blok_arasi()));
    a.esitle(&ag.z).unwrap();
    b.esitle(&ag.z).unwrap();
    assert!(a.bakiye().harcanabilir > 3 * COIN);
    Sahne { ag, bloklar, a, b, m, ta }
}

fn normal(kn: &Arc<Kanitci>) {
    println!("\n=== 1. Normal ödeme: Ayşe → Barış 3 ORKO ===");
    let mut r = Rng(7);
    let Sahne { mut ag, mut a, mut b, m, .. } = sahne(kn, &mut r);
    let t0 = ag.t;
    let mut sonraki = ag.t + r.blok_arasi();
    yaz(0.0, "Başlangıç", &a, &b);
    let s = Instant::now();
    let i = a.gonder(&ag.z, &b.adres(), 3 * COIN, "kira").unwrap();
    let sure = s.elapsed().as_secs_f64();
    ag.t += sure;
    println!("  (kanıt ve işlem kurma: gerçek ölçüm {sure:.2} sn, ücret {:.4})", c(i.ucret));
    yaz(ag.t - t0, "Ayşe 'gönder'e bastı, para kilitlendi", &a, &b);
    println!("  Ayşe aynı anda ikinci ödeme: {:?}", a.gonder(&ag.z, &b.adres(), COIN / 10, "").err());
    ag.t += YAYILMA;
    let hazir = ag.t;
    while sonraki < hazir {
        let geri = ag.t;
        ag.t = sonraki;
        ag.kaz(&m, 0.0);
        ag.t = geri;
        sonraki += r.blok_arasi();
    }
    ag.havuz.islem_ekle(&mut ag.z, i).unwrap();
    a.esitle(&ag.z).unwrap();
    b.esitle(&ag.z).unwrap();
    yaz(ag.t - t0, "Madencilere ulaştı (varsayım 10 sn)", &a, &b);
    println!("  Barış henüz harcayamaz: {:?}", b.gonder(&ag.z, &a.adres(), COIN, "").err());
    ag.t = sonraki;
    ag.kaz(&m, 0.0);
    a.esitle(&ag.z).unwrap();
    b.esitle(&ag.z).unwrap();
    let hb = b.notlar()[0].yukseklik;
    assert_eq!(hb, ag.z.yukseklik());
    yaz(ag.t - t0, "BLOĞA GİRDİ: 1 onay", &a, &b);
    // Barış hemen harcar.
    let i = b.gonder(&ag.z, &a.adres(), COIN, "").unwrap();
    println!("  Barış 1 onayla hemen 1 ORKO geri gönderebildi: işlem kuruldu");
    ag.havuz.islem_ekle(&mut ag.z, i).unwrap();
    for _ in 0..120 {
        ag.kaz(&m, r.blok_arasi());
        let onay = ag.z.yukseklik() - hb + 1;
        if [2, 10, 20, 120, 121].contains(&onay) {
            a.esitle(&ag.z).unwrap();
            b.esitle(&ag.z).unwrap();
            yaz(ag.t - t0, &format!("{onay} onay"), &a, &b);
        }
    }
}

fn cift_harcama(kn: &Arc<Kanitci>) {
    println!("\n=== 2. Ayşe aynı parayı iki kez harcamaya çalışır ===");
    let mut r = Rng(11);
    let Sahne { mut ag, mut a, b, m, ta, .. } = sahne(kn, &mut r);
    // Aynı 24 kelimeyle ikinci cihaz: kilidi bilmez.
    let mut a2 = Cuzdan::new(&ta, kurallar());
    a2.esitle(&ag.z).unwrap();
    let i1 = a.gonder(&ag.z, &b.adres(), 3 * COIN, "").unwrap();
    let i2 = a2.gonder(&ag.z, &a2.adres(), 3 * COIN, "").unwrap();
    ag.havuz.islem_ekle(&mut ag.z, i1).unwrap();
    println!("  bekleme havuzunda ikinci harcama: {:?}", ag.havuz.islem_ekle(&mut ag.z, i2.clone()).err());
    ag.kaz(&m, 30.0);
    println!("  ilk ödeme bloğa girdikten sonra:   {:?}", ag.havuz.islem_ekle(&mut ag.z, i2).err());
}

/// Ödeme `onay` onay almışken, ondan önceki bloktan ayrılan daha uzun gizli zincir yayınlanır.
fn geri_alma(kn: &Arc<Kanitci>, onay: u64) {
    let mut r = Rng(100 + onay);
    let Sahne { mut ag, bloklar, mut a, mut b, m, ta } = sahne(kn, &mut r);
    let mut g = Ag::new(kn);
    g.t = ag.t;
    for x in bloklar {
        g.ekle(x);
    }
    let i1 = a.gonder(&ag.z, &b.adres(), 3 * COIN, "").unwrap();
    ag.havuz.islem_ekle(&mut ag.z, i1).unwrap();
    for _ in 0..onay {
        ag.kaz(&m, 30.0);
    }
    b.esitle(&ag.z).unwrap();
    let once = b.bakiye().harcanabilir;
    // Gizli zincir: Ayşe parayı kendine yollar.
    let mut a2 = Cuzdan::new(&ta, kurallar());
    a2.esitle(&g.z).unwrap();
    let i2 = a2.gonder(&g.z, &a2.adres(), 3 * COIN, "").unwrap();
    g.havuz.islem_ekle(&mut g.z, i2).unwrap();
    let mut gizli = vec![];
    while g.z.toplam_is() <= ag.z.toplam_is() {
        gizli.push(g.kaz(&m, 30.0));
    }
    ag.t = ag.t.max(g.t);
    let n = gizli.len();
    let mut son = String::new();
    for x in gizli {
        son = match ag.ekle(x) {
            Sonuc::UcDegisti { cikan, .. } => format!("KABUL EDİLDİ, {} blok geri alındı", cikan.len()),
            Sonuc::DerinCatal => "REDDEDİLDİ (DerinCatal)".into(),
            s => format!("{s:?}"),
        };
    }
    b.esitle(&ag.z).unwrap();
    println!("  {onay:>3} onayda, {n} blokluk daha güçlü gizli zincir: {son}; Barış'ın parası {:.1} → {:.1}", c(once), c(b.bakiye().harcanabilir));
}

fn takilan(kn: &Arc<Kanitci>) {
    println!("\n=== 4. Ödeme hiçbir madenciye ulaşmazsa ===");
    let mut r = Rng(13);
    let Sahne { mut ag, mut a, b, m, .. } = sahne(kn, &mut r);
    let i = a.gonder(&ag.z, &b.adres(), 3 * COIN, "").unwrap();
    let mut n = 0;
    let yeniden = loop {
        ag.kaz(&m, 30.0);
        n += 1;
        a.esitle(&ag.z).unwrap();
        if let Some(x) = a.bakim(&ag.z).unwrap().pop() {
            break x;
        }
    };
    println!("  cüzdan {n}. blokta (ort. {} dk) kendiliğinden yeniden yayınladı; aynı işlem: {}", n / 2, yeniden == i);
    let p = a.iptal(&ag.z, 1).unwrap();
    println!("  Ayşe iptal istedi: {:?}", a.gonderim_durumu(&ag.z, 1).unwrap());
    ag.havuz.islem_ekle(&mut ag.z, p).unwrap();
    ag.kaz(&m, 30.0);
    a.esitle(&ag.z).unwrap();
    println!("  sonraki blokta: {:?}, harcanabilir {:.4}", a.gonderim_durumu(&ag.z, 1).unwrap(), c(a.bakiye().harcanabilir));
    println!("  eski ödeme şimdi yollanırsa: {:?}", ag.havuz.islem_ekle(&mut ag.z, i).err());
}

fn olasilik() {
    println!("\n=== 5. Bekleme süreleri (200.000 deneme, ortalama 30 sn blok) ===");
    let mut r = Rng(1);
    for n in [1usize, 2, 10, 20, 100, 121] {
        let d = if n < 50 { 200_000 } else { 50_000 };
        let mut v: Vec<f64> = (0..d).map(|_| (0..n).map(|_| r.blok_arasi()).sum::<f64>() / 60.0).collect();
        v.sort_by(f64::total_cmp);
        println!("  {n:>3} blok: yarısı {:.1} dk içinde, %95'i {:.1} dk içinde", v[d / 2], v[d * 95 / 100]);
    }
    println!("\n=== 6. Saldırganın ödemeyi geri alma olasılığı (Rosenfeld formülü) ===");
    for n in [1u32, 2, 6, 10, 20, 40, 60] {
        print!("  {n:>3} onay:");
        for q in [0.1f64, 0.2, 0.3, 0.4] {
            let p = 1.0 - q;
            let (mut s, mut ck) = (0.0, 1.0f64); // C(m+n-1, m)
            for m in 0..=n {
                if m > 0 {
                    ck *= (m + n - 1) as f64 / m as f64;
                }
                s += ck * (p.powi(n as i32) * q.powi(m as i32) - p.powi(m as i32) * q.powi(n as i32));
            }
            print!("  %{:.0} güç → %{:.4}", q * 100.0, (1.0 - s).max(0.0) * 100.0);
        }
        println!();
    }
}

fn main() {
    let kn = Arc::new(Kanitci::new());
    normal(&kn);
    cift_harcama(&kn);
    println!("\n=== 3. Geri alma saldırısı (saldırgan ağdan güçlü) ===");
    for onay in [1, 10, 119, 120, 121] {
        geri_alma(&kn, onay);
    }
    takilan(&kn);
    olasilik();
}
