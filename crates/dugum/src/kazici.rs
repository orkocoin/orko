//! Kazıcı: işi (blok taslağını) birkaç iş parçacığına dağıtır.
//!
//! Tam kip ~2 GB bellek ister ve çok daha hızlıdır. Bellek yetmezse kazım durmaz, hafif kipe
//! düşer. RandomX anahtarı değişince eski veri kümesi **önce** bırakılır; ikisi aynı anda
//! bellekte durmaz.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use wh_randomx::{HafifRandomX, Makine, Onbellek, VeriKumesi};
use wh_temel::Kimlik;
use wh_zincir::is::{hedef_ac, hedefi_tutar, IsKaniti, TestIsi};
use wh_zincir::tipler::Blok;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kip {
    Test,
    Hafif,
    Tam,
}

#[derive(Clone)]
struct Is {
    blok: Arc<Blok>,
    anahtar: Kimlik,
}

enum Kaynak {
    Test,
    Hafif(Arc<Onbellek>),
    Tam(Arc<VeriKumesi>),
}

struct Ortak {
    /// Her yeni işte artar; işçiler eski işi hemen bırakır. Yalnız `is` kilidi altında değişir.
    surum: AtomicU64,
    is: Mutex<Option<Is>>,
    uyan: Condvar,
    dur: AtomicBool,
    sayac: AtomicU64,
    kaynak: Mutex<Option<(Kimlik, Kaynak)>>,
    kip: Mutex<Kip>,
    hata: Mutex<Option<String>>,
    isci: usize,
    /// Doğrulayıcının önbellek havuzu: varsa önbellek ondan alınır.
    paylasim: Option<Arc<HafifRandomX>>,
}

pub struct Kazici {
    o: Arc<Ortak>,
    isciler: Vec<JoinHandle<()>>,
    olcum: Mutex<(Instant, u64, f64)>,
}

enum Motor {
    Test,
    Rx(Makine),
}

impl Motor {
    fn ozet(&mut self, k: &Kimlik, v: &[u8]) -> Kimlik {
        match self {
            Motor::Test => TestIsi.ozet(k, v),
            Motor::Rx(m) => m.ozet(v),
        }
    }
}

impl Ortak {
    /// Bu anahtarın makinesini verir; gerekirse kaynağını kurar (öteki işçiler bekler).
    fn motor(&self, anahtar: &Kimlik) -> Result<Motor, String> {
        let mut k = self.kaynak.lock().map_err(|_| "kilit")?;
        if k.as_ref().is_none_or(|(a, _)| a != anahtar) {
            if let Some((_, Kaynak::Tam(v))) = k.take() {
                // Öteki işçiler eski makinelerini bırakana kadar kısa bir bekleme.
                let bas = Instant::now();
                while Arc::strong_count(&v) > 1 && bas.elapsed() < Duration::from_secs(2) {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            *k = Some((*anahtar, self.kaynak_kur(anahtar)?));
        }
        let hata = |e| format!("RandomX makinesi kurulamadı ({e:?})");
        match &k.as_ref().expect("kuruldu").1 {
            Kaynak::Test => Ok(Motor::Test),
            Kaynak::Hafif(o) => Makine::hafif(o.clone()).map(Motor::Rx).map_err(hata),
            Kaynak::Tam(v) => Makine::tam(v.clone()).map(Motor::Rx).map_err(hata),
        }
    }

    fn kaynak_kur(&self, anahtar: &Kimlik) -> Result<Kaynak, String> {
        let kip = *self.kip.lock().map_err(|_| "kilit")?;
        if kip == Kip::Test {
            return Ok(Kaynak::Test);
        }
        let yok = |_| "Kazım için bellek yetmiyor (256 MB gerekir).".to_string();
        let o = match &self.paylasim {
            Some(h) => h.onbellek(anahtar).map_err(yok)?,
            None => Arc::new(Onbellek::yeni(anahtar).map_err(yok)?),
        };
        if kip == Kip::Tam {
            if let Ok(v) = VeriKumesi::yeni(o.clone(), self.isci) {
                return Ok(Kaynak::Tam(Arc::new(v)));
            }
            *self.kip.lock().map_err(|_| "kilit")? = Kip::Hafif;
        }
        Ok(Kaynak::Hafif(o))
    }

    /// Sıradaki işi bekler. `None`: dur.
    fn is_al(&self, son: &mut u64) -> Option<Is> {
        let mut g = self.is.lock().expect("iş kilidi");
        loop {
            if self.dur.load(SeqCst) {
                return None;
            }
            let surum = self.surum.load(SeqCst);
            match &*g {
                Some(i) if surum != *son => {
                    *son = surum;
                    return Some(i.clone());
                }
                _ => g = self.uyan.wait(g).expect("iş kilidi"),
            }
        }
    }

    fn calis(&self, bulundu: &(dyn Fn(Blok) + Send + Sync)) {
        let mut motor: Option<(Kimlik, Motor)> = None;
        let mut son = 0;
        while let Some(is) = self.is_al(&mut son) {
            if motor.as_ref().is_none_or(|(k, _)| *k != is.anahtar) {
                // Eski makine önce bırakılır ki eski veri kümesi boşalabilsin.
                drop(motor.take());
                match self.motor(&is.anahtar) {
                    Ok(m) => motor = Some((is.anahtar, m)),
                    Err(e) => {
                        *self.hata.lock().expect("hata kilidi") = Some(e);
                        return;
                    }
                }
            }
            let (_, m) = motor.as_mut().expect("kuruldu");
            let mut b = is.blok.baslik.clone();
            let hedef = hedef_ac(b.hedef);
            b.nonce = rand::random();
            while self.surum.load(SeqCst) == son && !self.dur.load(SeqCst) {
                let oz = m.ozet(&is.anahtar, &b.kodla());
                self.sayac.fetch_add(1, SeqCst);
                if hedefi_tutar(&oz, &hedef) {
                    // İş kapanır: öteki işçiler aynı yüksekliğe ikinci bir blok aramaz.
                    let ilk = {
                        let mut g = self.is.lock().expect("iş kilidi");
                        let ilk = self.surum.load(SeqCst) == son;
                        if ilk {
                            *g = None;
                            self.surum.fetch_add(1, SeqCst);
                        }
                        ilk
                    };
                    if ilk {
                        let mut blok = (*is.blok).clone();
                        blok.baslik = b;
                        bulundu(blok);
                    }
                    break;
                }
                b.nonce = b.nonce.wrapping_add(1);
            }
        }
    }
}

impl Kazici {
    pub fn baslat(isci: usize, kip: Kip, paylasim: Option<Arc<HafifRandomX>>, bulundu: Arc<dyn Fn(Blok) + Send + Sync>) -> Self {
        let isci = isci.max(1);
        let o = Arc::new(Ortak {
            surum: AtomicU64::new(0),
            is: Mutex::new(None),
            uyan: Condvar::new(),
            dur: AtomicBool::new(false),
            sayac: AtomicU64::new(0),
            kaynak: Mutex::new(None),
            kip: Mutex::new(kip),
            hata: Mutex::new(None),
            isci,
            paylasim,
        });
        let isciler = (0..isci)
            .map(|_| {
                let (o, b) = (o.clone(), bulundu.clone());
                thread::spawn(move || o.calis(&*b))
            })
            .collect();
        Self { o, isciler, olcum: Mutex::new((Instant::now(), 0, 0.0)) }
    }

    /// Yeni taslak. `None`: iş yok, bekle.
    pub fn is_ver(&self, is: Option<(Blok, Kimlik)>) {
        let mut g = self.o.is.lock().expect("iş kilidi");
        *g = is.map(|(b, anahtar)| Is { blok: Arc::new(b), anahtar });
        self.o.surum.fetch_add(1, SeqCst);
        self.o.uyan.notify_all();
    }

    pub fn bos_mu(&self) -> bool {
        self.o.is.lock().expect("iş kilidi").is_none()
    }

    /// Son ölçümden beri saniyedeki deneme sayısı.
    pub fn hiz(&self) -> f64 {
        let mut m = self.olcum.lock().expect("ölçüm kilidi");
        let (n, sn) = (self.o.sayac.load(SeqCst), m.0.elapsed().as_secs_f64());
        if sn >= 1.0 {
            *m = (Instant::now(), n, (n - m.1) as f64 / sn);
        }
        m.2
    }

    pub fn isci(&self) -> usize {
        self.o.isci
    }
    pub fn kip(&self) -> Kip {
        *self.o.kip.lock().expect("kip kilidi")
    }
    pub fn hata(&self) -> Option<String> {
        self.o.hata.lock().expect("hata kilidi").clone()
    }

    /// Durdurur ve işçilerin bitmesini bekler. `bulundu` içinden çağrılmamalı.
    pub fn dur(mut self) {
        {
            let _g = self.o.is.lock().expect("iş kilidi");
            self.o.dur.store(true, SeqCst);
            self.o.uyan.notify_all();
        }
        for i in self.isciler.drain(..) {
            let _ = i.join();
        }
    }
}
