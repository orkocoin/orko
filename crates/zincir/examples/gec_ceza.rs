//! "Geç gelen dala ceza" kuralının ölçümü (yalnız benzetim; uzlaşma koduna bağlı değil).
//!
//! Kural adayı: düğüm her bloğu ilk gördüğü ana göre bir kez tartar ve ağırlık değişmez.
//!   gecikme = max(öteki dalın aynı işe vardığı andan beri geçen süre,
//!                 ebeveynin gecikmesi − ebeveynden beri geçen süre)
//!   ağırlık = 1 (gecikme ≤ hoşgörü), sonra 1/8'e kadar iner.
//! En çok ağırlıklı iş kazanır. Başlıktaki zaman kullanılmaz (saldırgan onu istediği gibi yazar).
//! Varsayım: zorluk sabit, blok işi eşit, yayılma anlık, bütün düğümler açık.

const BLOK: f64 = 30.0;

struct Rng(u64);
impl Rng {
    fn bir(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn us(&mut self, ort: f64) -> f64 {
        -ort * (1.0 - self.bir()).ln()
    }
}

#[derive(Clone, Copy)]
struct Kural {
    ad: &'static str,
    /// (hoşgörü dk, tam ceza dk); None: ceza yok.
    ceza: Option<(f64, f64)>,
    sinir: usize,
}
impl Kural {
    fn w(&self, l: f64) -> f64 {
        match self.ceza {
            None => 1.0,
            Some((g, t)) => 8f64.powf(-((l / 60.0 - g) / (t - g)).clamp(0.0, 1.0)),
        }
    }
}

/// Bir düğümün iki dalı görüşü.
#[derive(Default)]
struct Gorus {
    gelis: [Vec<f64>; 2],
    gec: [f64; 2],
    puan: [f64; 2],
    uc: usize,
}
impl Gorus {
    fn al(&mut self, k: &Kural, d: usize, t: f64) {
        let j = self.gelis[d].len();
        let kendi = self.gelis[1 - d].get(j).map_or(0.0, |x| t - x);
        let miras = self.gelis[d].last().map_or(0.0, |x| self.gec[d] - (t - x));
        self.gec[d] = kendi.max(miras).max(0.0);
        self.puan[d] += k.w(self.gec[d]);
        self.gelis[d].push(t);
    }
    /// Öteki dal öndeyse ve geri alma sınırı elveriyorsa geçer.
    fn sec(&mut self, k: &Kural) -> bool {
        let o = 1 - self.uc;
        if self.puan[o] > self.puan[self.uc] + 1e-9 && self.gelis[self.uc].len() <= k.sinir {
            self.uc = o;
            return true;
        }
        false
    }
}

/// Saldırgan ödemenin önünden gizli dal kazar, ödeme `onay` alınca en uygun anda yayınlar, sonra
/// açıkta kazmayı sürdürür. En iyi yayın anını bildiği varsayılır (üst sınır). Dönen: ödemeyi
/// geri aldığı en erken an (sn), 12 saat içinde alamazsa None.
fn saldiri(k: &Kural, r: &mut Rng, guc: f64, onay: usize) -> Option<f64> {
    const UFUK: f64 = 12.0 * 3600.0;
    let akis = |r: &mut Rng, ort: f64| {
        let (mut v, mut t) = (vec![], 0.0);
        while t < UFUK {
            t += r.us(ort);
            v.push(t);
        }
        v
    };
    let d = akis(r, BLOK);
    let s = akis(r, BLOK / guc);
    let mut en = None::<f64>;
    for adim in 0..24 {
        // Teslimden sonra 0, 2,5, 5 … dk.
        let yayin = d[onay - 1] + adim as f64 * 150.0;
        let mut g = Gorus::default();
        let (mut i, mut j) = (0, 0);
        while i < d.len() && d[i] <= yayin {
            g.al(k, 0, d[i]);
            i += 1;
        }
        while j < s.len() && s[j] <= yayin {
            g.al(k, 1, yayin);
            j += 1;
        }
        let mut t = yayin;
        loop {
            if g.sec(k) {
                en = Some(en.map_or(t, |e| e.min(t)));
                break;
            }
            if i >= d.len() || j >= s.len() || g.gelis[0].len() > k.sinir || en.is_some_and(|e| t > e) {
                break;
            }
            if d[i] < s[j] {
                t = d[i];
                g.al(k, 0, t);
                i += 1;
            } else {
                t = s[j];
                g.al(k, 1, t);
                j += 1;
            }
        }
    }
    en
}

/// Ağ `dk` dakika ikiye bölünür, sonra birleşir. Dönen: birleşmeden sonra iki tarafın aynı dala
/// geçmesi kaç sn sürdü; kalıcı bölündüyse None.
fn kesinti(k: &Kural, r: &mut Rng, pay: f64, dk: f64) -> Option<f64> {
    let son = dk * 60.0;
    let mut g = [Gorus::default(), Gorus { uc: 1, ..Default::default() }];
    let mut bekleyen = [vec![], vec![]];
    let mut t = 0.0;
    loop {
        t += r.us(BLOK);
        if t > son {
            break;
        }
        let d = if r.bir() < pay { 0 } else { 1 };
        g[d].al(k, d, t);
        bekleyen[d].push(t);
    }
    for d in 0..2 {
        for _ in &bekleyen[d] {
            g[1 - d].al(k, d, son);
        }
    }
    t = son;
    loop {
        for x in g.iter_mut() {
            x.sec(k);
        }
        if g[0].uc == g[1].uc {
            return Some(t - son);
        }
        if t > son + 48.0 * 3600.0 || g.iter().all(|x| x.gelis[x.uc].len() > k.sinir) {
            return None;
        }
        t += r.us(BLOK);
        let d = g[if r.bir() < pay { 0 } else { 1 }].uc;
        for x in g.iter_mut() {
            x.al(k, d, t);
        }
    }
}

fn dagit<T: Send>(n: usize, f: impl Fn(&mut Rng) -> T + Sync) -> Vec<T> {
    std::thread::scope(|s| {
        let v: Vec<_> = (0..8u64)
            .map(|c| {
                let f = &f;
                s.spawn(move || {
                    let mut r = Rng(1000 + c * 7_919_113);
                    (0..n / 8).map(|_| f(&mut r)).collect::<Vec<_>>()
                })
            })
            .collect();
        v.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}

fn ozet(v: Vec<Option<f64>>) -> String {
    let n = v.len();
    let mut b: Vec<f64> = v.into_iter().flatten().collect();
    b.sort_by(f64::total_cmp);
    let o = 100.0 * b.len() as f64 / n as f64;
    if b.is_empty() { format!("{o:>5.1}%    -  ") } else { format!("{o:>5.1}% {:>4.0}dk", b[b.len() / 2] / 60.0) }
}

fn main() {
    let kurallar = [
        Kural { ad: "bugünkü (sınır 120)", ceza: None, sinir: 120 },
        Kural { ad: "ceza 2→30dk, sınır 120", ceza: Some((2.0, 30.0)), sinir: 120 },
        Kural { ad: "ceza 10→60dk, sınır 120", ceza: Some((10.0, 60.0)), sinir: 120 },
        Kural { ad: "ceza 2→30dk, sınır 2880", ceza: Some((2.0, 30.0)), sinir: 2880 },
        Kural { ad: "ceza 10→60dk, sınır 2880", ceza: Some((10.0, 60.0)), sinir: 2880 },
    ];
    println!("SALDIRI: 12 saatte ödemeyi geri alma oranı ve ortanca süre. Sütun: saldırganın toplam güçteki payı");
    for onay in [10, 20, 60, 121] {
        println!("  {onay} onay sonrası{:>12}{}", "", ["%30", "%40", "%55", "%60", "%67", "%75"].map(|x| format!("{x:>16}")).concat());
        for k in &kurallar {
            print!("  {:<26}", k.ad);
            for p in [0.30, 0.40, 0.55, 0.60, 0.67, 0.75f64] {
                print!("{:>16}", ozet(dagit(800, |r| saldiri(k, r, p / (1.0 - p), onay))));
            }
            println!();
        }
    }
    println!("\nKESİNTİ (saldırı yok): kendiliğinden birleşme oranı ve ortanca süre. Sütun: kesinti süresi");
    for pay in [0.5, 0.6, 0.7] {
        println!("  güç {:.0}/{:.0}{:>18}{}", pay * 100.0, 100.0 - pay * 100.0, "", ["5dk", "10dk", "20dk", "30dk", "45dk", "90dk"].map(|x| format!("{x:>16}")).concat());
        for k in &kurallar {
            print!("  {:<26}", k.ad);
            for dk in [5.0, 10.0, 20.0, 30.0, 45.0, 90.0] {
                print!("{:>16}", ozet(dagit(800, |r| kesinti(k, r, pay, dk))));
            }
            println!();
        }
    }
}
