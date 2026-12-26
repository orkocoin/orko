//! RandomX bağlantısı ve Orko iş kanıtı.
//!
//! - `HafifRandomX`: doğrulama ve kayıt damgası için. Anahtar başına 256 MB önbellek,
//!   karma başına ~15–30 ms (masaüstü). Telefonda da çalışır.
//! - `TamRandomX`: kazım için. Anahtar başına ~2 GB veri kümesi, karma başına çok daha hızlı.
//!
//! İkisi aynı karmayı verir (testle sınanır).

use std::collections::HashMap;
use std::ffi::{c_ulong, c_void};
use std::sync::{Arc, Mutex};

use wh_temel::Kimlik;
use wh_zincir::is::IsKaniti;

#[allow(non_camel_case_types)]
mod ffi {
    use super::*;
    #[repr(C)]
    pub struct randomx_cache {
        _p: [u8; 0],
    }
    #[repr(C)]
    pub struct randomx_dataset {
        _p: [u8; 0],
    }
    #[repr(C)]
    pub struct randomx_vm {
        _p: [u8; 0],
    }
    extern "C" {
        pub fn randomx_get_flags() -> u32;
        pub fn randomx_alloc_cache(flags: u32) -> *mut randomx_cache;
        pub fn randomx_init_cache(cache: *mut randomx_cache, key: *const c_void, key_size: usize);
        pub fn randomx_release_cache(cache: *mut randomx_cache);
        pub fn randomx_alloc_dataset(flags: u32) -> *mut randomx_dataset;
        pub fn randomx_dataset_item_count() -> c_ulong;
        pub fn randomx_init_dataset(dataset: *mut randomx_dataset, cache: *mut randomx_cache, start: c_ulong, count: c_ulong);
        pub fn randomx_release_dataset(dataset: *mut randomx_dataset);
        pub fn randomx_create_vm(flags: u32, cache: *mut randomx_cache, dataset: *mut randomx_dataset) -> *mut randomx_vm;
        pub fn randomx_destroy_vm(vm: *mut randomx_vm);
        pub fn randomx_calculate_hash(vm: *mut randomx_vm, input: *const c_void, size: usize, output: *mut c_void);
    }
}

const BAYRAK_TAM_BELLEK: u32 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RxHata {
    BellekYok,
    MakineKurulamadi,
}

/// İşlemcinin önerdiği bayraklar (JIT, donanım AES, Argon2 hızlandırması).
pub fn bayraklar() -> u32 {
    // SAFETY: argümansız, yalnız işlemci özelliklerini okur.
    unsafe { ffi::randomx_get_flags() }
}

/// Anahtar başına önbellek (256 MB).
pub struct Onbellek {
    p: *mut ffi::randomx_cache,
}
// SAFETY: önbellek kurulduktan sonra yalnız okunur; RandomX bunu iş parçacıkları arasında paylaşmaya izin verir.
unsafe impl Send for Onbellek {}
unsafe impl Sync for Onbellek {}

impl Onbellek {
    pub fn yeni(anahtar: &[u8]) -> Result<Self, RxHata> {
        // SAFETY: dönen işaretçi null değilse geçerli; anahtar dilimi çağrı boyunca yaşar.
        unsafe {
            let p = ffi::randomx_alloc_cache(bayraklar());
            if p.is_null() {
                return Err(RxHata::BellekYok);
            }
            ffi::randomx_init_cache(p, anahtar.as_ptr() as *const c_void, anahtar.len());
            Ok(Self { p })
        }
    }
}

impl Drop for Onbellek {
    fn drop(&mut self) {
        // SAFETY: p bu nesneye ait ve bir kez bırakılır.
        unsafe { ffi::randomx_release_cache(self.p) }
    }
}

/// Kazım için tam veri kümesi (~2 GB).
pub struct VeriKumesi {
    p: *mut ffi::randomx_dataset,
    _onbellek: Arc<Onbellek>,
}
// SAFETY: kurulduktan sonra salt okunur.
unsafe impl Send for VeriKumesi {}
unsafe impl Sync for VeriKumesi {}

impl VeriKumesi {
    /// Veri kümesini `is_parcacigi` iş parçacığıyla kurar.
    pub fn yeni(o: Arc<Onbellek>, is_parcacigi: usize) -> Result<Self, RxHata> {
        // SAFETY: işaretçiler null denetiminden geçer; her iş parçacığı ayrı aralığı yazar.
        unsafe {
            let p = ffi::randomx_alloc_dataset(bayraklar() | BAYRAK_TAM_BELLEK);
            if p.is_null() {
                return Err(RxHata::BellekYok);
            }
            let adet = ffi::randomx_dataset_item_count();
            let n = is_parcacigi.max(1) as c_ulong;
            let pay = adet / n;
            let kume = p as usize;
            let onb = o.p as usize;
            std::thread::scope(|s| {
                for i in 0..n {
                    let bas = i * pay;
                    let say = if i == n - 1 { adet - bas } else { pay };
                    s.spawn(move || {
                        ffi::randomx_init_dataset(kume as *mut _, onb as *mut _, bas, say);
                    });
                }
            });
            Ok(Self { p, _onbellek: o })
        }
    }
}

impl Drop for VeriKumesi {
    fn drop(&mut self) {
        // SAFETY: p bu nesneye ait.
        unsafe { ffi::randomx_release_dataset(self.p) }
    }
}

/// Karma hesaplayan sanal makine. Aynı anda tek iş parçacığında kullanılır.
pub struct Makine {
    p: *mut ffi::randomx_vm,
    _onbellek: Option<Arc<Onbellek>>,
    _kume: Option<Arc<VeriKumesi>>,
}
// SAFETY: makine bir iş parçacığından ötekine taşınabilir (aynı anda iki yerden kullanılmaz).
unsafe impl Send for Makine {}

impl Makine {
    pub fn hafif(o: Arc<Onbellek>) -> Result<Self, RxHata> {
        // SAFETY: önbellek makineden uzun yaşar (Arc tutulur).
        let p = unsafe { ffi::randomx_create_vm(bayraklar(), o.p, std::ptr::null_mut()) };
        if p.is_null() {
            return Err(RxHata::MakineKurulamadi);
        }
        Ok(Self { p, _onbellek: Some(o), _kume: None })
    }

    pub fn tam(v: Arc<VeriKumesi>) -> Result<Self, RxHata> {
        // SAFETY: veri kümesi makineden uzun yaşar.
        let p = unsafe { ffi::randomx_create_vm(bayraklar() | BAYRAK_TAM_BELLEK, std::ptr::null_mut(), v.p) };
        if p.is_null() {
            return Err(RxHata::MakineKurulamadi);
        }
        Ok(Self { p, _onbellek: None, _kume: Some(v) })
    }

    pub fn ozet(&mut self, girdi: &[u8]) -> [u8; 32] {
        let mut o = [0u8; 32];
        // SAFETY: makine geçerli, girdi ve çıktı dilimleri çağrı boyunca yaşar.
        unsafe { ffi::randomx_calculate_hash(self.p, girdi.as_ptr() as *const c_void, girdi.len(), o.as_mut_ptr() as *mut c_void) };
        o
    }
}

impl Drop for Makine {
    fn drop(&mut self) {
        // SAFETY: p bu nesneye ait.
        unsafe { ffi::randomx_destroy_vm(self.p) }
    }
}

/// Son kullanılan birkaç anahtarın önbelleği ve boşta duran makineler.
struct Havuz<T> {
    kaynak: HashMap<Kimlik, Arc<T>>,
    /// Her anahtarın son kullanıldığı an.
    son: HashMap<Kimlik, std::time::Instant>,
    sira: Vec<Kimlik>,
    makineler: HashMap<Kimlik, Vec<Makine>>,
    azami: usize,
    birak: std::time::Duration,
}

impl<T> Havuz<T> {
    fn new(azami: usize) -> Self {
        Self { kaynak: HashMap::new(), son: HashMap::new(), sira: vec![], makineler: HashMap::new(), azami, birak: BOSTA_BIRAK }
    }
    fn koy(&mut self, k: Kimlik, v: Arc<T>) {
        self.kaynak.insert(k, v);
        self.sira.retain(|x| x != &k);
        self.sira.push(k);
        while self.sira.len() > self.azami {
            let eski = self.sira.remove(0);
            self.sil(&eski);
        }
    }
    fn sil(&mut self, k: &Kimlik) {
        self.kaynak.remove(k);
        self.son.remove(k);
        self.makineler.remove(k);
        self.sira.retain(|x| x != k);
    }
    /// `k` kullanıldı. Uzun süredir kullanılmayan öteki anahtarlar bırakılır: anahtar değişince
    /// eskisi bellekte boşuna durmaz (yine gerekirse yeniden kurulur).
    fn kullanildi(&mut self, k: &Kimlik) {
        let simdi = std::time::Instant::now();
        self.son.insert(*k, simdi);
        let bayat: Vec<Kimlik> =
            self.son.iter().filter(|(a, t)| *a != k && simdi.duration_since(**t) > self.birak).map(|(a, _)| *a).collect();
        for a in bayat {
            self.sil(&a);
        }
    }
}

/// Bu kadar süre kullanılmayan RandomX önbelleği bırakılır.
const BOSTA_BIRAK: std::time::Duration = std::time::Duration::from_secs(600);

/// Doğrulayıcı iş kanıtı: hafif kip. Son 2 anahtarın önbelleğini tutar (anahtar değişiminde
/// eskisi ve yenisi birlikte gerekir). Daha eskisi gerekirse ~0,5 sn'de yeniden kurulur.
pub struct HafifRandomX {
    h: Mutex<Havuz<Onbellek>>,
}

impl Default for HafifRandomX {
    fn default() -> Self {
        Self { h: Mutex::new(Havuz::new(2)) }
    }
}

impl HafifRandomX {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bellekte duran önbellek sayısı.
    pub fn onbellek_sayisi(&self) -> usize {
        self.h.lock().unwrap().kaynak.len()
    }

    #[doc(hidden)]
    pub fn bosta_birak(self, d: std::time::Duration) -> Self {
        self.h.lock().unwrap().birak = d;
        self
    }

    /// Bu anahtarın önbelleği; yoksa kurulup havuza konur. Kazıcı da bunu kullanır: aynı
    /// anahtarın 256 MB'lık önbelleği bellekte iki kez durmaz.
    pub fn onbellek(&self, k: &Kimlik) -> Result<Arc<Onbellek>, RxHata> {
        {
            let mut h = self.h.lock().unwrap();
            if let Some(o) = h.kaynak.get(k).cloned() {
                h.kullanildi(k);
                return Ok(o);
            }
        }
        // Kurulum uzun sürer (~0,5 sn): kilit tutulmaz. Bu arada başkası kurduysa o kullanılır.
        let o = Arc::new(Onbellek::yeni(k)?);
        let mut h = self.h.lock().unwrap();
        if let Some(var) = h.kaynak.get(k).cloned() {
            h.kullanildi(k);
            return Ok(var);
        }
        h.koy(*k, o.clone());
        h.kullanildi(k);
        Ok(o)
    }

    fn makine_al(&self, k: &Kimlik) -> Makine {
        {
            let mut h = self.h.lock().unwrap();
            if let Some(m) = h.makineler.get_mut(k).and_then(|v| v.pop()) {
                h.kullanildi(k);
                return m;
            }
        }
        let o = self.onbellek(k).expect("RandomX önbelleği için bellek yok");
        Makine::hafif(o).expect("RandomX makinesi kurulamadı")
    }
}

impl IsKaniti for HafifRandomX {
    fn ozet(&self, anahtar: &Kimlik, veri: &[u8]) -> Kimlik {
        let mut m = self.makine_al(anahtar);
        let o = m.ozet(veri);
        let mut h = self.h.lock().unwrap();
        if h.kaynak.contains_key(anahtar) {
            h.makineler.entry(*anahtar).or_default().push(m);
        }
        o
    }
}

/// Kazıcı iş kanıtı: tam kip. Anahtar başına ~2 GB; yalnız son anahtarı tutar.
pub struct TamRandomX {
    h: Mutex<Havuz<VeriKumesi>>,
    is_parcacigi: usize,
}

impl TamRandomX {
    pub fn new(is_parcacigi: usize) -> Self {
        Self { h: Mutex::new(Havuz::new(1)), is_parcacigi }
    }

    fn makine_al(&self, k: &Kimlik) -> Makine {
        let mut h = self.h.lock().unwrap();
        if let Some(m) = h.makineler.get_mut(k).and_then(|v| v.pop()) {
            return m;
        }
        let v = match h.kaynak.get(k) {
            Some(v) => v.clone(),
            None => {
                let o = Arc::new(Onbellek::yeni(k).expect("RandomX önbelleği için bellek yok"));
                let v = Arc::new(VeriKumesi::yeni(o, self.is_parcacigi).expect("RandomX veri kümesi için bellek yok"));
                h.koy(*k, v.clone());
                v
            }
        };
        drop(h);
        Makine::tam(v).expect("RandomX makinesi kurulamadı")
    }
}

impl IsKaniti for TamRandomX {
    fn ozet(&self, anahtar: &Kimlik, veri: &[u8]) -> Kimlik {
        let mut m = self.makine_al(anahtar);
        let o = m.ozet(veri);
        let mut h = self.h.lock().unwrap();
        if h.kaynak.contains_key(anahtar) {
            h.makineler.entry(*anahtar).or_default().push(m);
        }
        o
    }
}
