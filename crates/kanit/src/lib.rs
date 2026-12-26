//! Orko · harcama kanıtı.
//!
//! Tek bir STARK kanıtı şunu söyler: "2 not harcıyorum, 2 not yaratıyorum" ve
//! 1. girdi notları çapa kökündeki ağaçta var (boş girdi hariç),
//! 2. girdi notlarının gizli anahtarını biliyorum,
//! 3. nullifier'lar doğru türetildi,
//! 4. çıktı notlarının taahhütleri doğru kuruldu; her çıktının `rho`'su aynı sıradaki
//!    girdinin nullifier'ı (böylece her notun `rho`'su tektir),
//! 5. her tutar < 2^56 ve girdiler = çıktılar + ücret (tam sayı olarak),
//! 6. boş girdinin tutarı sıfır,
//! 7. kilitli (takas) bir girdide: harcayan, kilidin açık şartlı dalındaki taraftır
//!    (alım: sol dal, iade: sağ dal); nullifier taraftan değil kilidin kendisinden türer,
//!    böylece alım ve iade aynı nullifier'ı üretir ve ikisi birden olamaz.
//!
//! Gizli her şey (anahtar, tutarlar, yol, rastgelelikler) yalnız izde durur ve iz
//! sıfır bilgi kipinde (gizleyen FRI) kanıtlanır.
//!
//! Düğümün ayrıca denetlemesi gerekenler (`Acik::denetle` ve zincir):
//! - iki nullifier birbirinden ve daha önce görülenlerden farklı,
//! - çapa kökü son 360 blok içinde gerçekten var olmuş,
//! - ücret dönemin ücretine eşit.
//!
//! UYARI: Bu devre denetlenmemiştir. Ana ağdan önce dış denetim şarttır.

#![allow(clippy::needless_range_loop)]

pub mod agac;
pub mod ayar;
pub mod devre;
pub mod ozet;

use agac::Yol;
use ayar::{ayarlar, Ayar, UZLASMA_AYARI};
use devre::*;
use ozet::*;
use p3_field::PrimeCharacteristicRing;

pub use agac::Agac;

// ------------------------------------------------------------------ tanık

/// Harcanan not ve onu harcamak için gereken gizli bilgiler.
#[derive(Clone, Debug)]
pub struct Girdi {
    pub sk: Ozet,
    pub tutar: u64,
    pub rho: Ozet,
    pub rcm: Rcm,
    pub konum: u32,
    pub yol: Yol,
    /// Boş girdi: tutarı sıfır olmalı, ağaçta olması gerekmez.
    pub bos: bool,
    /// Takas kilidi: not normal bir adrese değil, iki dallı bir koşula ait.
    pub kosul: Option<KosulTanik>,
}

/// Kilitli notu harcarken kullanılan dal.
#[derive(Clone, Debug)]
pub struct KosulTanik {
    /// false: alım dalı (sol), true: iade dalı (sağ).
    pub iade: bool,
    /// Kullanılan dalın şartı (`alim_sarti` ya da `iade_sarti`); açık değerdir.
    pub sart: Ozet,
    /// Öbür dalın özeti.
    pub kardes: Ozet,
}

impl Girdi {
    /// Notun IC'sine giren sahip alanı: normal notta adres değeri, kilitli notta koşul.
    pub fn sahip(&self) -> Ozet {
        let a = apk(&self.sk);
        match &self.kosul {
            None => a,
            Some(k) => {
                let dal = kosul_dali(&a, &k.sart);
                if k.iade {
                    kosul_sahibi(&k.kardes, &dal)
                } else {
                    kosul_sahibi(&dal, &k.kardes)
                }
            }
        }
    }

    /// Nullifier anahtarı: normal notta sahibin nk'si, kilitli notta koşulun kendisi.
    pub fn nf_anahtari(&self) -> Ozet {
        if self.kosul.is_some() {
            self.sahip()
        } else {
            nk(&self.sk)
        }
    }
}

/// Yaratılan not.
#[derive(Clone, Debug)]
pub struct Cikti {
    pub apk: Ozet,
    pub tutar: u64,
    pub rcm: Rcm,
}

#[derive(Clone, Debug)]
pub struct Tanik {
    pub girdiler: [Girdi; 2],
    pub ciktilar: [Cikti; 2],
    pub ucret: u64,
    pub kok: Ozet,
    /// İşlemin kanıt dışındaki kısmının (zarflar vb.) özeti. Kanıt buna bağlanır;
    /// kanıt başka bir işleme taşınamaz.
    pub islem: Ozet,
}

impl Tanik {
    pub fn nf(&self, i: usize) -> Ozet {
        let g = &self.girdiler[i];
        nf(&g.nf_anahtari(), &g.rho)
    }

    /// Çıktı notunun `rho`'su: aynı sıradaki girdinin nullifier'ı.
    pub fn cikti_rho(&self, j: usize) -> Ozet {
        self.nf(j)
    }

    pub fn cikti_cm(&self, j: usize) -> Ozet {
        let c = &self.ciktilar[j];
        cm(&not_ic(&c.apk, &self.cikti_rho(j)), c.tutar, &c.rcm)
    }

    /// Dürüst açık değerler: düğümün gördüğü her şey.
    pub fn acik(&self) -> Acik {
        Acik {
            kok: self.kok,
            nf: [self.nf(0), self.nf(1)],
            cm: [self.cikti_cm(0), self.cikti_cm(1)],
            ucret: self.ucret,
            islem: self.islem,
            kosul: core::array::from_fn(|i| {
                self.girdiler[i].kosul.as_ref().map(|k| KosulAcik { iade: k.iade, sart: k.sart })
            }),
        }
    }
}

// ------------------------------------------------------------------ açık değerler

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acik {
    pub kok: Ozet,
    pub nf: [Ozet; 2],
    pub cm: [Ozet; 2],
    pub ucret: u64,
    pub islem: Ozet,
    /// Kilitli girdilerin açık dalı ve şartı (normal girdide `None`).
    pub kosul: [Option<KosulAcik>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KosulAcik {
    pub iade: bool,
    pub sart: Ozet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hata {
    /// İki nullifier aynı: aynı not iki kez harcanıyor.
    AyniNullifier,
    /// Ücret 2^56'yı aşıyor.
    UcretBuyuk,
    /// Kanıt çözülemedi ya da doğrulanmadı.
    KanitGecersiz,
    /// Tanık tutarsız (kanıt üretilemedi).
    TanikTutarsiz,
}

impl Acik {
    /// Kanıt dışında, işlemin kendi içinde denetlenebilen kurallar.
    pub fn denetle(&self) -> Result<(), Hata> {
        if self.nf[0] == self.nf[1] {
            return Err(Hata::AyniNullifier);
        }
        if self.ucret > AZAMI_TUTAR {
            return Err(Hata::UcretBuyuk);
        }
        Ok(())
    }

    pub fn alan_elemanlari(&self) -> Vec<F> {
        let mut a = vec![F::ZERO; AD_SAYI];
        a[AD_KOK..AD_KOK + N].copy_from_slice(&self.kok);
        for k in 0..2 {
            a[AD_NF[k]..AD_NF[k] + N].copy_from_slice(&self.nf[k]);
            a[AD_CM[k]..AD_CM[k] + N].copy_from_slice(&self.cm[k]);
        }
        let (alt, ust) = parcalara_ayir(self.ucret);
        a[AD_UCRET_ALT] = f(alt);
        a[AD_UCRET_UST] = f(ust);
        a[AD_ISLEM..AD_ISLEM + N].copy_from_slice(&self.islem);
        for k in 0..2 {
            if let Some(c) = &self.kosul[k] {
                a[AD_KOSULLU[k]] = F::ONE;
                a[AD_YOL[k]] = F::from_bool(c.iade);
                a[AD_SART[k]..AD_SART[k] + N].copy_from_slice(&c.sart);
            }
        }
        a
    }
}

// ------------------------------------------------------------------ kanıtlama

/// İzin, tanıktan başka yerden gelebilecek parçaları. Dürüst kanıtta hepsi tanıktan türer;
/// saldırı testleri bunları değiştirip devrenin her kuralını ayrı ayrı sınar.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct Hile {
    /// Dört notun tutar parçaları.
    pub parcalar: [F; 8],
    /// Çıktıların `rho`'su (dürüstte: aynı sıradaki girdinin nullifier'ı).
    pub cikti_rho: [Ozet; 2],
    /// Nullifier anahtarının türetildiği gizli anahtar (dürüstte: girdinin kendi anahtarı).
    pub nk_sk: [Ozet; 2],
}

impl Hile {
    pub fn durust(t: &Tanik) -> Self {
        Self {
            parcalar: tutar_parcalari(t),
            cikti_rho: [t.nf(0), t.nf(1)],
            nk_sk: [t.girdiler[0].sk, t.girdiler[1].sk],
        }
    }
}

pub type Kanit = p3_uni_stark::Proof<ayar::Ayarlar>;

/// Kanıtlayıcı ve doğrulayıcı. Devre sabitlerini bir kez kurar.
pub struct Kanitci {
    pub air: HarcamaAir,
    pub ayar: Ayar,
}

impl Default for Kanitci {
    fn default() -> Self {
        Self::new()
    }
}

impl Kanitci {
    pub fn new() -> Self {
        Self { air: HarcamaAir::new(), ayar: UZLASMA_AYARI }
    }

    /// Kanıt üretir ve bayt olarak döndürür.
    pub fn kanitla(&self, t: &Tanik) -> Result<Vec<u8>, Hata> {
        let acik = t.acik();
        acik.denetle()?;
        for x in [t.girdiler[0].tutar, t.girdiler[1].tutar, t.ciktilar[0].tutar, t.ciktilar[1].tutar] {
            if x > AZAMI_TUTAR {
                return Err(Hata::TanikTutarsiz);
            }
        }
        self.kanitla_ham(t, &acik, &Hile::durust(t))
    }

    /// Denetimsiz kanıt üretimi: saldırı testleri dürüst olmayan tanık ve açık değerlerle
    /// kanıt denemek için kullanır. Kütüphane tutarsız izde panik yapabilir; yakalanır.
    #[doc(hidden)]
    pub fn kanitla_ham(&self, t: &Tanik, acik: &Acik, h: &Hile) -> Result<Vec<u8>, Hata> {
        let r = yakala(|| {
            let iz = iz_uret(&self.air, t, acik, h);
            p3_uni_stark::prove(&ayarlar(self.ayar), &self.air, iz, &acik.alan_elemanlari())
        });
        match r {
            Ok(Ok(k)) => Ok(kanit_kodla(&k)),
            _ => Err(Hata::TanikTutarsiz),
        }
    }

    /// Açık değerler ve kanıt baytları geçerli mi. Dışarıdan gelen bozuk bir kanıt
    /// kütüphanede panik yaratırsa düğüm çökmesin diye panik yakalanır.
    pub fn dogrula(&self, acik: &Acik, kanit: &[u8]) -> Result<(), Hata> {
        acik.denetle()?;
        let k = kanit_coz(kanit).ok_or(Hata::KanitGecersiz)?;
        let pv = acik.alan_elemanlari();
        let ok = yakala(|| p3_uni_stark::verify(&ayarlar(self.ayar), &self.air, &k, &pv).is_ok()).unwrap_or(false);
        if ok {
            Ok(())
        } else {
            Err(Hata::KanitGecersiz)
        }
    }
}

thread_local! {
    static YAKALANIYOR: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
static YAKALANAN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Kütüphanede beklenen bir panik bu iş parçacığında şu an yakalanıyor mu. Programların
/// "her panikte kapan" kancası bunu sormalı: yoksa dışarıdan gelen bozuk bir kanıt
/// yakalanmadan önce bütün düğümü kapatır (uzaktan çökertme).
pub fn panik_yakalaniyor() -> bool {
    YAKALANIYOR.with(|c| c.get() > 0)
}

/// Program açıldığından beri yakalanan kütüphane paniği sayısı (testler ve izleme için).
pub fn yakalanan_panik() -> u64 {
    YAKALANAN.load(std::sync::atomic::Ordering::Relaxed)
}

fn yakala<R>(f: impl FnOnce() -> R) -> std::thread::Result<R> {
    YAKALANIYOR.with(|c| c.set(c.get() + 1));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    YAKALANIYOR.with(|c| c.set(c.get() - 1));
    if r.is_err() {
        YAKALANAN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    r
}

pub fn kanit_kodla(k: &Kanit) -> Vec<u8> {
    postcard::to_allocvec(k).expect("kanıt kodlanamadı")
}

/// Yalnız kanonik kodlamayı kabul eder: çözülen kanıt yeniden kodlanınca baytı baytına
/// aynı olmalı. Böylece aynı kanıtın ikinci bir bayt dizisi (fazla bayt, uzatılmış sayı
/// kodlaması) olamaz ve işlem kimliği tektir.
pub fn kanit_coz(b: &[u8]) -> Option<Kanit> {
    let k: Kanit = postcard::from_bytes(b).ok()?;
    (postcard::to_allocvec(&k).ok()?.as_slice() == b).then_some(k)
}

// ------------------------------------------------------------------ ödül notu

/// Ödül (coinbase) notu. Blokta yalnız `ic` (36 B) yazılır; tutarı kural belirler,
/// `rho` ve `rcm` önceki blok kimliğinden türetilir. Böylece herkes taahhüdü kanıtsız
/// hesaplar. `rho` her blokta farklı olduğu için madenci aynı adresi kullansa da
/// ödülleri birbirine bağlanamaz.
pub struct OdulNotu {
    pub rho: Ozet,
    pub rcm: Rcm,
}

pub fn odul_notu(onceki_blok: &[u8; 32]) -> OdulNotu {
    OdulNotu {
        rho: ozet_turet("wh3/odul-rho", onceki_blok),
        rcm: rcm_turet("wh3/odul-rcm", onceki_blok),
    }
}

/// Düğümün hesapladığı ödül taahhüdü.
pub fn odul_cm(ic: &Ozet, tutar: u64, onceki_blok: &[u8; 32]) -> Ozet {
    cm(ic, tutar, &odul_notu(onceki_blok).rcm)
}
