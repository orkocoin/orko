//! Arayüz ile düğüm programı (`wh-dugum`) arasındaki katman: düğümü arka planda açar (pencere
//! Tor beklenirken de açık durur), arayüzün gösterdiği özeti kurar, boştayken kazımı yönetir.
//!
//! Para kuralları burada değil çekirdektedir. Buradaki hiçbir hata para kaybettirmez.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use wh_ag::mesaj::{adres_gecerli, adres_genel};
use wh_ag::tor::Acilis;
use wh_cuzdan::kasa::Zorluk;
use wh_cuzdan::Hata as C;
use wh_dugum::kazici::Kip;
use wh_dugum::{dosya, tor_bul, yerel_kurallar, Ayar, BlokOzeti, Hareket, Hata, Pow, Program, Tasima, TEST_TOHUMLARI};
use wh_zincir::Kurallar as AgKurallari;

/// Ortak test ağının klasörü (deneme ağları `yerel…` adını taşır).
const TEST_KLASORU: &str = "test";

fn simdi_sn() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// "The Orko test network opens on 27 December 2026." (UTC tarih, takvim hesabı elle.)
fn test_henuz_yok(k: &AgKurallari) -> String {
    let gun = (k.genesis_zaman / 86_400) as i64 + 719_468;
    let era = gun.div_euclid(146_097);
    let doe = gun - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    const AY: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    format!("The Orko test network opens on {d} {} {y}. Until then, use a test network of your own or a join code.", AY[(m - 1) as usize])
}

/// Bu kadar saniye klavye ve fare kullanılmazsa cihaz boşta sayılır.
const BOS_SURE: u64 = 120;
/// Özetteki hareket sayısı.
const HAREKET: usize = 60;
pub const ASGARI_PAROLA: usize = 8;

/// Yalnız testlerin değiştirdiği seçimler.
#[derive(Clone, Copy)]
pub struct Kurulum {
    pub pow: Pow,
    pub kasa: Zorluk,
    pub tor: bool,
}

impl Kurulum {
    pub const GERCEK: Self = Self { pow: Pow::RandomX, kasa: Zorluk::VARSAYILAN, tor: true };
}

/// Cihaz ayarları (`ayar.json`).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct CihazAyari {
    /// Açık ağın klasörü.
    ag: Option<String>,
    /// Yeni deneme ağı açılmadan önceki ağın klasörü: oraya tek tıkla dönülür.
    onceki_ag: Option<String>,
    /// "Boştayken kaz" yanıtı; sorulmadıysa `None`.
    oto_kaz: Option<bool>,
    cekirdek: Option<usize>,
}

/// Bir ağın ayarları (`<ağ klasörü>/baglanti.json`).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Baglanti {
    /// Başkasının deneme ağına katıldık: eş olmadan kazılmaz, ödenmez.
    katildi: bool,
    esler: Vec<String>,
}

enum Hal {
    Aciliyor(Arc<Acilis>),
    Acik(Arc<Program>),
    Hata(String),
}

struct DugumHali {
    hal: Hal,
    cevrimdisi: bool,
}

#[derive(Default)]
struct Kaz {
    /// Kazım "boştayken kaz" ile mi başladı.
    oto: bool,
}

pub struct Motor {
    kok: PathBuf,
    kurulum: Kurulum,
    ayar: Mutex<CihazAyari>,
    dugum: Mutex<DugumHali>,
    /// Açılışlar sıraya girer: klasör aynı anda iki programda açılamaz.
    acilis: Mutex<()>,
    nesil: AtomicU64,
    kaz: Mutex<Kaz>,
    son_uc: Mutex<Option<[u8; 32]>>,
    azami_cekirdek: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DugumOzeti {
    /// "aciliyor", "acik", "hata".
    pub hal: &'static str,
    pub hata: Option<String>,
    /// Tor'un bağlanma ilerlemesi (açılırken).
    pub yuzde: u8,
    pub cevrimdisi: bool,
    /// Ağın ilk düğümü: eş olmadan da kazar ve öder.
    pub ilk: bool,
    pub hazir: bool,
    pub giden: usize,
    pub gelen: usize,
    pub son_blok_yasi: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Uyarilar {
    /// Güçlü rakip zincirin ayrıldığı blok.
    pub catal: Option<u64>,
    pub bolunme: bool,
    pub yavas: bool,
    pub disk: Option<String>,
    pub tor: Option<String>,
    pub cuzdan: Option<String>,
    pub geri_alinan: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct KazimOzeti {
    pub hiz: f64,
    pub tam_kip: bool,
    pub bekliyor: bool,
    pub oto: bool,
    pub hata: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlanOzeti {
    pub adres: String,
    pub tutar: u64,
    pub not_metni: String,
    pub tur: u32,
    pub toplam: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Ozet {
    /// Cüzdan açık mı.
    pub acik: bool,
    pub dugum: DugumOzeti,
    pub uyari: Uyarilar,
    pub harcanabilir: u64,
    pub olgunlasan: u64,
    pub kilitli: u64,
    pub azami_gonderim: u64,
    pub birlesmeden: u64,
    pub ucret: u64,
    pub yukseklik: u64,
    /// Cüzdanın taradığı yükseklik.
    pub taranan: u64,
    pub kayitli: bool,
    pub kayit_suruyor: bool,
    pub madencilik: bool,
    pub kazim: Option<KazimOzeti>,
    pub bulunan: u64,
    pub havuz: usize,
    pub plan: Option<PlanOzeti>,
    pub hareketler: Vec<Hareket>,
    pub blok_sn: u64,
    pub olgunluk: u64,
    pub kesin: u64,
    pub cekirdek: usize,
    pub azami_cekirdek: usize,
    pub oto_kaz: bool,
    pub oto_soruldu: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Olay {
    /// "blok", "kazim_bosta", "kazim_dondun", "plan_hata".
    pub tur: &'static str,
    pub blok: Option<BlokOzeti>,
    pub metin: Option<String>,
}

fn olay(tur: &'static str) -> Olay {
    Olay { tur, blok: None, metin: None }
}

/// Çekirdeğin hataları, arayüzün dilinde.
pub fn ingilizce(e: &Hata) -> String {
    let s = match e {
        Hata::Io(e) => return format!("Could not read or write a file, or open a connection. ({e})"),
        Hata::Depo(wh_depo::Hata::Kilitli) => "Orko is already open in another window.",
        Hata::Depo(e) => return format!("The saved chain could not be opened. ({e:?})"),
        Hata::BaskaAg => "This folder belongs to a different network.",
        Hata::CuzdanVar => "There is already a wallet on this device.",
        Hata::CuzdanYok => "There is no wallet on this device yet.",
        Hata::CuzdanKapali => "The wallet is locked.",
        Hata::CuzdanAcik => "The wallet is already open.",
        Hata::DefterYok => "The record of your pending payments can't be read, so the wallet was not opened: a payment could go out twice. Restore with your 24 words to continue.",
        Hata::Esitlenmedi => "Still catching up with the network. Try again in a moment.",
        Hata::Yazilamadi(e) => return format!("The payment could not be saved to disk, so nothing was sent and your coins are still here. ({e})"),
        Hata::KayitVar => "This address is already registered, or its registration is under way.",
        Hata::PlanVar => "Another payment is still being prepared. Send this one after it goes out.",
        Hata::Durdu => "The node has stopped. Close Orko and open it again.",
        Hata::Cuzdan(c) => match c {
            C::AdresGecersiz => "This address is not valid. Copy it again.",
            C::AdresKayitsiz => "This address can't receive yet. Ask the recipient to turn on receiving in their wallet first.",
            C::PaketBozuk => "The keys registered for this address are not valid, so nothing was sent.",
            C::KelimeSayisi => "Enter all 24 words.",
            C::KelimeGecersiz => "One of the words is misspelled or out of order.",
            C::ParolaYanlis => "Wrong password.",
            C::KasaBozuk => "The wallet file is damaged. Restore with your 24 words.",
            C::TutarSifir => "Enter an amount.",
            C::NotUzun => "The note is too long.",
            C::Yetersiz { .. } => "Not enough spendable balance.",
            C::BirlestirmeGerekli => "Your balance is in too many small pieces for this amount.",
            C::EsitlenmemisCuzdan => "The wallet is still reading the chain. Try again in a moment.",
            C::ZatenZincirde => "This payment is already in a block, so it can't be cancelled.",
            C::GonderimYok => "There is no such payment.",
            C::KaynakYok => "The coins for this payment are not on the chain right now.",
            C::AgBolunmus => "The network looks split in two. New payments are paused to keep your coins safe.",
            C::ZarfBudanmis => "Old payment data was deleted on this node, so the wallet can't be scanned here.",
            C::KilitYok => "No swap lock in this wallet matches that secret.",
            C::SirYanlis => "That secret does not open this lock.",
            C::IadeGecersiz => "The lock's refund time must be in the future and at most two weeks away.",
            e => return format!("Wallet error. ({e:?})"),
        },
    };
    s.into()
}

type Sonuc<T> = Result<T, String>;

fn cevir<T>(r: Result<T, Hata>) -> Sonuc<T> {
    r.map_err(|e| ingilizce(&e))
}

fn al<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn json_oku<T: Default + for<'a> Deserialize<'a>>(p: &Path) -> T {
    dosya::oku(p).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn json_yaz(p: &Path, v: &impl Serialize) -> Sonuc<()> {
    let b = serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?;
    dosya::yaz(p, &b).map_err(|e| format!("Could not save the settings. ({e})"))
}

/// Yalnız Tor adresleri: alan adı ya da IP kabul edilmez.
fn onion_mu(a: &str) -> bool {
    adres_gecerli(a) && adres_genel(a) && a.contains(".onion:")
}

/// Katılma kodu: `orko:<başlangıç zamanı>@<onion adresi>:<port>` (eski `whitehush:` ön eki de okunur).
fn kod_coz(kod: &str) -> Option<(u64, String)> {
    let k = kod.trim();
    let (z, a) = k.strip_prefix("orko:").or_else(|| k.strip_prefix("whitehush:")).unwrap_or(k).split_once('@')?;
    let z: u64 = z.parse().ok()?;
    (z > 1_700_000_000 && z < 10_000_000_000 && onion_mu(a)).then(|| (z, a.to_string()))
}

impl Motor {
    /// Ayarları okur ve düğümü arka planda açmaya başlar.
    pub fn ac(kok: PathBuf, kurulum: Kurulum) -> Arc<Self> {
        let _ = std::fs::create_dir_all(&kok);
        let m = Arc::new(Self {
            ayar: Mutex::new(json_oku(&kok.join("ayar.json"))),
            kok,
            kurulum,
            dugum: Mutex::new(DugumHali { hal: Hal::Aciliyor(Arc::default()), cevrimdisi: false }),
            acilis: Mutex::new(()),
            nesil: AtomicU64::new(0),
            kaz: Mutex::default(),
            son_uc: Mutex::new(None),
            azami_cekirdek: std::thread::available_parallelism().map_or(1, |n| n.get()),
        });
        m.dugumu_ac(false);
        m
    }

    /// Açık ağın klasörü. Ad ayar dosyasından gelir; yalnız düz bir klasör adı kabul edilir.
    /// Ayar yoksa: eski kurulumda yerel deneme ağı sürer, yeni kurulum Orko test ağında açılır.
    pub fn ag_klasoru(&self) -> PathBuf {
        let ad = al(&self.ayar).ag.clone();
        let ad = ad.filter(|a| !a.is_empty() && a.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        self.kok.join(ad.unwrap_or_else(|| {
            let test_hazir = !TEST_TOHUMLARI.is_empty() && AgKurallari::test().genesis_zaman <= simdi_sn();
            if test_hazir && !self.kok.join("yerel").exists() { TEST_KLASORU } else { "yerel" }.into()
        }))
    }

    fn ayar_degistir(&self, f: impl FnOnce(&mut CihazAyari)) -> Sonuc<()> {
        let mut a = al(&self.ayar);
        f(&mut a);
        json_yaz(&self.kok.join("ayar.json"), &*a)
    }

    // ------------------------------------------------------------------ düğüm

    /// Düğümü (yeniden) açar. Süren açılıştan vazgeçilir, açık olan düzgünce kapatılır.
    pub fn dugumu_ac(self: &Arc<Self>, cevrimdisi: bool) {
        let izle = Arc::new(Acilis::default());
        let (nesil, eski) = {
            let mut d = al(&self.dugum);
            let nesil = self.nesil.fetch_add(1, SeqCst) + 1;
            let yeni = DugumHali { hal: Hal::Aciliyor(izle.clone()), cevrimdisi };
            (nesil, std::mem::replace(&mut *d, yeni).hal)
        };
        if let Hal::Aciliyor(a) = &eski {
            a.iptal.store(true, SeqCst);
        }
        let m = self.clone();
        std::thread::spawn(move || {
            let _sira = al(&m.acilis);
            if let Hal::Acik(p) = eski {
                let _ = p.kapat();
            }
            if m.nesil.load(SeqCst) != nesil {
                return;
            }
            let r = m.program_ac(cevrimdisi, izle);
            let mut d = al(&m.dugum);
            if m.nesil.load(SeqCst) != nesil {
                drop(d);
                if let Ok(p) = r {
                    let _ = p.kapat();
                }
                return;
            }
            *al(&m.son_uc) = None;
            d.hal = match r {
                Ok(p) => Hal::Acik(Arc::new(p)),
                Err(e) => Hal::Hata(e),
            };
        });
    }

    fn program_ac(&self, cevrimdisi: bool, acilis: Arc<Acilis>) -> Sonuc<Program> {
        let klasor = self.ag_klasoru();
        let b: Baglanti = json_oku(&klasor.join("baglanti.json"));
        let test = klasor.file_name().is_some_and(|a| a == TEST_KLASORU);
        let kurallar = if test {
            let k = AgKurallari::test();
            if k.genesis_zaman > simdi_sn() {
                return Err(test_henuz_yok(&k));
            }
            k
        } else {
            cevir(yerel_kurallar(&klasor, None))?
        };
        let tor = !cevrimdisi && self.kurulum.tor;
        let tasima = if tor { Tasima::Tor { program: tor_bul(), acilis } } else { Tasima::Kapali };
        let r = Program::ac(Ayar {
            kurallar,
            klasor,
            tasima,
            esler: b.esler,
            arsiv: true,
            // Çevrimdışıyken ağı başlatan düğüm de "eşit" sayılmaz: ödeme, kayıt ve kazım ağdan
            // ayrı bir dal açar, bağlanınca silinirdi.
            yalniz: !test && !b.katildi && !cevrimdisi,
            pow: self.kurulum.pow,
            tam_kazim: false,
            oturma: 10,
            kasa_zorluk: self.kurulum.kasa,
        });
        match r {
            Err(Hata::Io(_)) if tor => {
                Err("Could not connect through Tor. Check your internet connection. Orko never falls back to an open connection.".into())
            }
            r => cevir(r),
        }
    }

    pub fn program(&self) -> Sonuc<Arc<Program>> {
        match &al(&self.dugum).hal {
            Hal::Acik(p) => Ok(p.clone()),
            Hal::Aciliyor(_) => Err("Orko is still starting. Wait a moment.".into()),
            Hal::Hata(e) => Err(e.clone()),
        }
    }

    /// Düğüm açılana kadar bekler (parola girildi, Tor henüz bağlanıyor olabilir).
    fn program_bekle(&self) -> Sonuc<Arc<Program>> {
        loop {
            if !matches!(al(&self.dugum).hal, Hal::Aciliyor(_)) {
                return self.program();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Program kapanırken: cüzdan ve adres defteri diske yazılır, Tor durur.
    pub fn kapat(&self) {
        let eski = {
            let mut d = al(&self.dugum);
            self.nesil.fetch_add(1, SeqCst);
            std::mem::replace(&mut d.hal, Hal::Hata("Closing.".into()))
        };
        match eski {
            Hal::Acik(p) => {
                let _ = p.kapat();
            }
            Hal::Aciliyor(a) => a.iptal.store(true, SeqCst),
            Hal::Hata(_) => {}
        }
    }

    /// Başkasının deneme ağına katılır (kod, onun Node sayfasındadır). Eski ağın klasörü
    /// olduğu gibi durur; o ağın koduyla geri dönülür.
    pub fn aga_katil(self: &Arc<Self>, kod: &str) -> Sonuc<()> {
        let (zaman, es) = kod_coz(kod).ok_or("This is not a valid join code. Copy it again from the other computer.")?;
        if self.program().is_ok_and(|p| p.durum().is_ok_and(|d| d.cuzdan.is_some())) {
            return Err("Lock the wallet first.".into());
        }
        let klasorler = std::fs::read_dir(&self.kok).map_err(|e| e.to_string())?;
        let ayni = |p: &Path| {
            dosya::oku(&p.join("baslangic.txt")).ok().flatten().is_some_and(|b| String::from_utf8_lossy(&b).trim() == zaman.to_string())
        };
        let var = klasorler.flatten().find(|e| ayni(&e.path())).and_then(|e| e.file_name().into_string().ok());
        let ad = match var {
            Some(ad) => ad,
            None => {
                let ad = format!("yerel-{zaman}");
                let k = self.kok.join(&ad);
                cevir(yerel_kurallar(&k, Some(zaman)))?;
                json_yaz(&k.join("baglanti.json"), &Baglanti { katildi: true, esler: vec![] })?;
                ad
            }
        };
        let yol = self.kok.join(&ad).join("baglanti.json");
        let mut b: Baglanti = json_oku(&yol);
        if !b.esler.contains(&es) {
            b.esler.push(es);
            json_yaz(&yol, &b)?;
        }
        self.ayar_degistir(|a| a.ag = Some(ad))?;
        self.dugumu_ac(false);
        Ok(())
    }

    /// Yeni bir deneme ağı açar (başlangıcı şimdi, yeni kurallarla) ve ona geçer; cüzdan orada
    /// yeniden kurulur. Eski ağın klasörü ve cüzdanı olduğu gibi durur, `onceki_aga_don` ile dönülür.
    pub fn yeni_ag(self: &Arc<Self>) -> Sonuc<()> {
        if self.program().is_ok_and(|p| p.durum().is_ok_and(|d| d.cuzdan.is_some())) {
            return Err("Lock the wallet first.".into());
        }
        let zaman = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
        let ad = format!("yerel-{zaman}");
        let k = self.kok.join(&ad);
        if k.exists() {
            return Err("Wait a second and try again.".into());
        }
        cevir(yerel_kurallar(&k, Some(zaman)))?;
        json_yaz(&k.join("baglanti.json"), &Baglanti { katildi: false, esler: vec![] })?;
        let simdiki = self.ag_klasoru().file_name().and_then(|a| a.to_str()).map(String::from);
        self.ayar_degistir(|a| {
            a.onceki_ag = simdiki;
            a.ag = Some(ad);
        })?;
        self.dugumu_ac(false);
        Ok(())
    }

    /// Yeni ağı açmadan önceki ağa döner (ve yeni ağ "önceki" olur).
    pub fn onceki_aga_don(self: &Arc<Self>) -> Sonuc<()> {
        if self.program().is_ok_and(|p| p.durum().is_ok_and(|d| d.cuzdan.is_some())) {
            return Err("Lock the wallet first.".into());
        }
        let onceki = al(&self.ayar).onceki_ag.clone().ok_or("There is no earlier network on this computer.")?;
        if !self.kok.join(&onceki).join("baslangic.txt").exists() {
            return Err("The earlier network's folder is gone.".into());
        }
        let simdiki = self.ag_klasoru().file_name().and_then(|a| a.to_str()).map(String::from);
        self.ayar_degistir(|a| {
            a.onceki_ag = simdiki;
            a.ag = Some(onceki);
        })?;
        self.dugumu_ac(false);
        Ok(())
    }

    pub fn test_aginda(&self) -> bool {
        self.ag_klasoru().file_name().is_some_and(|a| a == TEST_KLASORU)
    }

    pub fn onceki_var(&self) -> bool {
        al(&self.ayar).onceki_ag.as_ref().is_some_and(|o| self.kok.join(o).join("baslangic.txt").exists())
    }

    /// Orko'nun ortak test ağına geçer (kod gerekmez: program sunucu düğümlerini tanır). Önceki ağ
    /// olduğu gibi durur ve "önceki ağ" olur.
    pub fn test_agina_gec(self: &Arc<Self>) -> Sonuc<()> {
        if self.program().is_ok_and(|p| p.durum().is_ok_and(|d| d.cuzdan.is_some())) {
            return Err("Lock the wallet first.".into());
        }
        let k = AgKurallari::test();
        if k.genesis_zaman > simdi_sn() {
            return Err(test_henuz_yok(&k));
        }
        if TEST_TOHUMLARI.is_empty() {
            return Err("The Orko test network has no meeting nodes yet. Use a join code for now.".into());
        }
        std::fs::create_dir_all(self.kok.join(TEST_KLASORU)).map_err(|e| e.to_string())?;
        let simdiki = self.ag_klasoru().file_name().and_then(|a| a.to_str()).map(String::from);
        if simdiki.as_deref() == Some(TEST_KLASORU) {
            return Ok(());
        }
        self.ayar_degistir(|a| {
            a.onceki_ag = simdiki;
            a.ag = Some(TEST_KLASORU.into());
        })?;
        self.dugumu_ac(false);
        Ok(())
    }

    /// Bu ağın katılma kodu (Tor adresi varsa).
    pub fn katilma_kodu(&self) -> Sonuc<Option<String>> {
        let d = cevir(self.program()?.durum())?;
        if self.test_aginda() {
            // Test ağına herkes kodsuz katılır; adres yalnız "eş ekle" için işe yarar.
            return Ok(d.adres);
        }
        let z = dosya::oku(&self.ag_klasoru().join("baslangic.txt")).ok().flatten().unwrap_or_default();
        Ok(d.adres.map(|a| format!("orko:{}@{a}", String::from_utf8_lossy(&z).trim())))
    }

    /// Eş ekler: katılma kodu ya da onion adresi.
    pub fn es_ekle(&self, metin: &str) -> Sonuc<()> {
        let a = metin.trim();
        let a = a.split_once('@').map_or(a, |x| x.1);
        if !onion_mu(a) {
            return Err("Enter a Tor address like abc….onion:9333.".into());
        }
        cevir(self.program()?.es_ekle(a))
    }

    // ------------------------------------------------------------------ cüzdan

    /// Dosyadan bakar: düğüm açılmadan da bilinir.
    pub fn kasa_var(&self) -> bool {
        self.ag_klasoru().join("cuzdan").join("kasa.wh").exists()
    }

    pub fn acik(&self) -> bool {
        self.program().is_ok_and(|p| p.durum().is_ok_and(|d| d.cuzdan.is_some()))
    }

    /// Kurar ya da kelimelerden geri getirir (parola unutulduysa var olanı yeniler).
    pub fn kur(&self, kelimeler: &str, parola: &str) -> Sonuc<()> {
        if parola.chars().count() < ASGARI_PAROLA {
            return Err("Password must be at least 8 characters.".into());
        }
        cevir(self.program_bekle()?.cuzdan_yenile(kelimeler, parola))
    }

    pub fn ac_parola(&self, parola: &str) -> Sonuc<()> {
        match self.program_bekle()?.cuzdan_ac(parola) {
            Err(Hata::CuzdanAcik) => Ok(()),
            r => cevir(r),
        }
    }

    pub fn kilitle(&self) -> Sonuc<()> {
        let mut k = al(&self.kaz);
        k.oto = false;
        cevir(self.program()?.cuzdan_kapat())
    }

    /// (durum, kısa yazılış). "gecerli", "kendin", "kayitsiz", "saglama", "bicim".
    pub fn adres_denetle(&self, adres: &str) -> Sonuc<(&'static str, String)> {
        let a = adres.trim();
        if wh_cuzdan::adres::coz(a).is_err() {
            return Ok((if a.to_lowercase().starts_with("orko1") { "saglama" } else { "bicim" }, String::new()));
        }
        let a = a.to_lowercase();
        let p = self.program()?;
        let kisa = format!("{}…{}", &a[..10], &a[a.len() - 8..]);
        if cevir(p.durum())?.cuzdan.is_some_and(|c| c.adres == a) && cevir(p.adres_kayitli(&a))? {
            return Ok(("kendin", kisa));
        }
        Ok((if cevir(p.adres_kayitli(&a))? { "gecerli" } else { "kayitsiz" }, kisa))
    }

    /// İşlem kimliği; para önce birleştirilecekse "plan".
    pub fn gonder(&self, adres: &str, tutar: u64, not: &str) -> Sonuc<String> {
        let p = self.program()?;
        let Some(no) = cevir(p.gonder_planli(adres.trim(), tutar, not.trim()))? else { return Ok("plan".into()) };
        // Ödeme gitti: kimliği bulunamasa da hata gösterilmez, yoksa kullanıcı yeniden öderdi.
        let h = p.hareketler(HAREKET).unwrap_or_default();
        Ok(h.into_iter().find(|h| h.no == Some(no)).map(|h| h.id).unwrap_or_default())
    }

    // ------------------------------------------------------------------ kazım

    fn cekirdek(&self) -> usize {
        al(&self.ayar).cekirdek.unwrap_or(self.azami_cekirdek / 2).clamp(1, self.azami_cekirdek)
    }

    pub fn madencilik(&self, acik: bool) -> Sonuc<()> {
        let mut k = al(&self.kaz);
        k.oto = false;
        cevir(self.program()?.kazim(acik.then(|| self.cekirdek())))
    }

    pub fn cekirdek_ayarla(&self, n: usize) -> Sonuc<usize> {
        let n = n.clamp(1, self.azami_cekirdek);
        self.ayar_degistir(|a| a.cekirdek = Some(n))?;
        let _k = al(&self.kaz);
        if let Ok(p) = self.program() {
            if cevir(p.durum())?.kazim.is_some_and(|x| x.isci != n) {
                cevir(p.kazim(Some(n)))?;
            }
        }
        Ok(n)
    }

    pub fn oto_kaz_ayarla(&self, acik: bool) -> Sonuc<()> {
        self.ayar_degistir(|a| a.oto_kaz = Some(acik))?;
        if !acik && std::mem::take(&mut al(&self.kaz).oto) {
            cevir(self.program()?.kazim(None))?;
        }
        Ok(())
    }

    /// Boştayken kaz: cihaz boşta ve prizdeyse başlatır, kullanıcı dönünce durdurur.
    fn bosta_kaz(&self, p: &Program, kaziyor: bool, bos_sn: Option<u64>, prizde: Option<bool>) -> Option<Olay> {
        let mut k = al(&self.kaz);
        let bosta = bos_sn.is_some_and(|s| s >= BOS_SURE) && prizde == Some(true);
        if k.oto && !bosta {
            k.oto = false;
            p.kazim(None).ok()?;
            return Some(olay("kazim_dondun"));
        }
        if !kaziyor && bosta && al(&self.ayar).oto_kaz == Some(true) {
            p.kazim(Some(self.cekirdek())).ok()?;
            k.oto = true;
            return Some(olay("kazim_bosta"));
        }
        None
    }

    // ------------------------------------------------------------------ özet

    pub fn ozet(&self) -> Ozet {
        let (p, dugum) = {
            let d = al(&self.dugum);
            let mut o = DugumOzeti { cevrimdisi: d.cevrimdisi, ..Default::default() };
            let p = match &d.hal {
                Hal::Aciliyor(a) => {
                    o.hal = "aciliyor";
                    o.yuzde = a.yuzde.load(SeqCst);
                    None
                }
                Hal::Hata(e) => {
                    o.hal = "hata";
                    o.hata = Some(e.clone());
                    None
                }
                Hal::Acik(p) => {
                    o.hal = "acik";
                    Some(p.clone())
                }
            };
            (p, o)
        };
        let ayar = al(&self.ayar).clone();
        let mut o = Ozet {
            dugum,
            cekirdek: self.cekirdek(),
            azami_cekirdek: self.azami_cekirdek,
            oto_kaz: ayar.oto_kaz == Some(true),
            oto_soruldu: ayar.oto_kaz.is_some(),
            ..Default::default()
        };
        let Some(p) = p else { return o };
        let (d, ag) = match (p.durum(), p.ag_bilgisi()) {
            (Ok(d), Ok(a)) => (d, a),
            (Err(e), _) | (_, Err(e)) => {
                o.dugum.hal = "hata";
                o.dugum.hata = Some(ingilizce(&e));
                return o;
            }
        };
        o.dugum.ilk = !json_oku::<Baglanti>(&self.ag_klasoru().join("baglanti.json")).katildi;
        o.dugum.hazir = d.hazir;
        o.dugum.giden = d.giden;
        o.dugum.gelen = d.gelen;
        o.dugum.son_blok_yasi = d.son_blok_yasi;
        o.uyari = Uyarilar {
            catal: d.catal.map(|c| c.catal),
            bolunme: d.catal.is_some_and(|c| c.derin),
            // Tek başına ağda kazmadan durmak uyarı değildir.
            yavas: d.yavas && d.giden + d.gelen > 0,
            disk: d.disk_hatasi,
            tor: d.tor_hatasi,
            cuzdan: d.cuzdan.as_ref().and_then(|c| c.hata.clone()),
            geri_alinan: d.cuzdan.as_ref().map_or(0, |c| c.geri_alinan),
        };
        o.ucret = d.ucret;
        o.yukseklik = d.yukseklik;
        o.havuz = ag.havuz;
        o.blok_sn = ag.blok_sn;
        o.olgunluk = ag.olgunluk;
        o.kesin = ag.kesin;
        o.madencilik = d.kazim.is_some();
        let oto = al(&self.kaz).oto;
        o.bulunan = d.kazim.as_ref().map_or(0, |k| k.bulunan);
        o.kazim = d.kazim.map(|k| KazimOzeti { hiz: k.hiz, tam_kip: k.kip == Kip::Tam, bekliyor: k.bekliyor, oto, hata: k.hata });
        if let Some(c) = d.cuzdan {
            o.acik = true;
            o.harcanabilir = c.bakiye.harcanabilir;
            o.olgunlasan = c.bakiye.olgunlasmamis;
            o.kilitli = c.bakiye.gonderimde;
            o.azami_gonderim = c.azami_gonderim;
            o.birlesmeden = c.birlesmeden;
            o.taranan = c.yukseklik;
            o.kayitli = c.kayitli;
            o.kayit_suruyor = c.kayit_suruyor;
            o.plan = c.plan.map(|p| PlanOzeti { adres: p.adres, tutar: p.tutar, not_metni: p.not_metni, tur: p.tur, toplam: p.toplam });
            // Özet ile geçmiş arasında cüzdan kilitlenmiş olabilir.
            o.hareketler = p.hareketler(HAREKET).unwrap_or_default();
        }
        o
    }

    /// Saniyede bir: boştayken kazım, yeni özet ve olaylar.
    pub fn tik(&self, bos_sn: Option<u64>, prizde: Option<bool>) -> (Ozet, Vec<Olay>) {
        let o = self.ozet();
        let mut v = vec![];
        if let Ok(p) = self.program() {
            if o.acik {
                v.extend(self.bosta_kaz(&p, o.madencilik, bos_sn, prizde));
            }
            if let Some(e) = p.plan_hatasi_al() {
                v.push(Olay { metin: Some(ingilizce(&e)), ..olay("plan_hata") });
            }
            if let Ok(d) = p.durum() {
                let eski = al(&self.son_uc).replace(d.uc);
                if eski.is_some_and(|e| e != d.uc) {
                    if let Some(b) = p.bloklar(None, 1).ok().and_then(|b| b.into_iter().next()) {
                        v.push(Olay { blok: Some(b), ..olay("blok") });
                    }
                }
            }
        }
        (o, v)
    }
}

#[cfg(test)]
mod testler {
    #[test]
    fn test_agi_tarihi_dogru_yazilir() {
        let m = super::test_henuz_yok(&super::AgKurallari::test());
        assert!(m.contains("27 December 2026"), "{m}");
        let k = super::AgKurallari { genesis_zaman: 951_782_400, ..super::AgKurallari::test() }; // 29 Şubat 2000
        assert!(super::test_henuz_yok(&k).contains("29 February 2000"));
    }

    /// Testlerin geçici klasörleri: aynı önekli ve 1 saatten eski kalıntılar silinir. Son
    /// çalışmanınki incelemek için kalır; aynı anda çalışan başka bir denemeninkine dokunulmaz.
    fn eski_klasorleri_sil(onek: &str) {
        let Ok(it) = std::fs::read_dir(std::env::temp_dir()) else { return };
        for e in it.flatten() {
            let eski = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|y| y.as_secs() > 3600);
            if eski && e.file_name().to_string_lossy().starts_with(onek) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }

    use std::time::Instant;

    use super::*;

    const DENEME: Kurulum = Kurulum { pow: Pow::Test, kasa: Zorluk::TEST, tor: false };

    fn klasor(ad: &str) -> PathBuf {
        eski_klasorleri_sil("wh3-uygulama-");
        let k = std::env::temp_dir().join(format!("wh3-uygulama-{ad}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&k);
        // Eski kurulum gibi: yerel deneme ağında açılır (yeni kurulum test ağında açılırdı).
        std::fs::create_dir_all(k.join("yerel")).unwrap();
        k
    }

    #[test]
    fn yeni_kurulum_test_aginda_eski_kurulum_yerelde_acilir() {
        let k = klasor("varsayilan");
        std::fs::remove_dir_all(k.join("yerel")).unwrap();
        let m = Motor::ac(k.clone(), DENEME);
        assert!(m.test_aginda());
        m.kapat();
        let k = klasor("eski");
        let m = Motor::ac(k.clone(), DENEME);
        assert!(!m.test_aginda() && m.ag_klasoru().ends_with("yerel"));
        m.kapat();
    }

    fn bekle(ne: &str, mut f: impl FnMut() -> bool) {
        let b = Instant::now();
        while !f() {
            assert!(b.elapsed() < Duration::from_secs(60), "zaman aşımı: {ne}");
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    #[test]
    fn cuzdan_kurulur_kazar_kaydolur_oder_kilitlenir_acilir() {
        let k = klasor("akis");
        let m = Motor::ac(k.clone(), DENEME);
        assert!(!m.kasa_var());
        let s = wh_cuzdan::Tohum::yeni().kelimeler().join(" ");
        assert!(m.kur(&s, "kısa").is_err());
        m.kur(&s, "deneme-parola").unwrap();
        assert!(m.kasa_var() && m.acik());
        assert!(!m.ozet().oto_soruldu);
        let o = m.ozet();
        assert_eq!((o.dugum.hal, o.dugum.ilk, o.dugum.hazir, o.kayitli), ("acik", true, true, false));
        m.tik(None, None);
        let adres = m.program().unwrap().durum().unwrap().cuzdan.unwrap().adres;
        assert_eq!(m.adres_denetle(&adres).unwrap().0, "kayitsiz");
        m.madencilik(true).unwrap();
        bekle("para", || m.ozet().harcanabilir > 5 * wh_zincir::COIN);
        assert!(m.tik(None, None).1.iter().any(|e| e.tur == "blok" && e.blok.as_ref().unwrap().benim));
        // Kimse "kaydol" demeden adres kendiliğinden zincire girer.
        bekle("kayıt kendiliğinden", || m.ozet().kayitli);
        assert_eq!(m.adres_denetle(&format!(" {} ", adres.to_uppercase())).unwrap().0, "kendin");
        assert_eq!(m.adres_denetle(&adres[..40]).unwrap().0, "saglama");
        assert_eq!(m.adres_denetle("selam").unwrap().0, "bicim");
        assert_eq!(m.adres_denetle("çok kısa ğğğ").unwrap().0, "bicim");
        let id = m.gonder(&adres, wh_zincir::COIN, " kira ").unwrap();
        assert_eq!(id.len(), 64);
        bekle("ödeme", || m.ozet().hareketler.iter().any(|h| h.tur == "giden" && h.durum == "odendi" && h.not_metni == "kira"));
        assert!(serde_json::to_string(&m.ozet()).unwrap().contains("\"hareketler\""));
        m.kilitle().unwrap();
        let o = m.ozet();
        assert!(!o.acik && !o.madencilik && o.hareketler.is_empty() && o.harcanabilir == 0);
        assert_eq!(m.ac_parola("yanlış parola").unwrap_err(), "Wrong password.");
        m.ac_parola("deneme-parola").unwrap();
        m.kapat();
        assert!(m.program().is_err());

        // Yeniden açılınca kaldığı yerden; ikinci pencere aynı klasörü açamaz.
        let m = Motor::ac(k.clone(), DENEME);
        m.ac_parola("deneme-parola").unwrap();
        let iki = Motor::ac(k, DENEME);
        assert!(iki.ac_parola("deneme-parola").unwrap_err().contains("already open"));
        // Çevrimdışı açılış öncekini düzgün kapatır.
        m.dugumu_ac(true);
        m.ac_parola("deneme-parola").unwrap();
        let o = m.ozet();
        assert!(o.dugum.cevrimdisi && !o.dugum.hazir);
        assert!(m.program().unwrap().kaydol().is_err(), "çevrimdışıyken kayıt yapılmaz");
        m.kapat();
    }

    #[test]
    fn bostayken_kazar_donunce_durur_elle_baslatilana_karismaz() {
        let m = Motor::ac(klasor("bosta"), DENEME);
        m.kur(&wh_cuzdan::Tohum::yeni().kelimeler().join(" "), "deneme-parola").unwrap();
        let tur = |m: &Motor, s, p| m.tik(s, p).1.into_iter().map(|o| o.tur).filter(|t| t.starts_with("kazim")).collect::<Vec<_>>();
        let bos = Some(BOS_SURE);
        assert!(tur(&m, bos, Some(true)).is_empty(), "izin verilmeden başlamaz");
        m.oto_kaz_ayarla(true).unwrap();
        assert!(tur(&m, bos, Some(false)).is_empty(), "pilde başlamaz");
        assert!(tur(&m, bos, None).is_empty());
        assert!(tur(&m, Some(BOS_SURE - 1), Some(true)).is_empty());
        assert_eq!(tur(&m, bos, Some(true)), ["kazim_bosta"]);
        assert!(m.ozet().kazim.unwrap().oto);
        assert_eq!(tur(&m, Some(0), Some(true)), ["kazim_dondun"]);
        assert!(!m.ozet().madencilik);
        m.madencilik(true).unwrap();
        assert!(tur(&m, Some(0), Some(true)).is_empty());
        assert!(m.ozet().madencilik, "elle başlatılan kazım durdurulmaz");
        m.madencilik(false).unwrap();
        tur(&m, bos, Some(true));
        m.oto_kaz_ayarla(false).unwrap();
        assert!(!m.ozet().madencilik);
        m.kapat();
    }

    #[test]
    fn katilma_kodu_ve_ag_degistirme() {
        let onion = format!("{}.onion:9333", "a".repeat(56));
        let kod = format!("orko:1800000000@{onion}");
        assert_eq!(kod_coz(&format!(" {kod}\n")), Some((1_800_000_000, onion.clone())));
        for y in ["", "1800000000", "x@y", "whitehush:1800000000@1.2.3.4:9333", "1800000000@evil.com:80", "5@a.onion:1"] {
            assert_eq!(kod_coz(y), None, "{y}");
        }
        let k = klasor("katil");
        let m = Motor::ac(k.clone(), DENEME);
        let s = wh_cuzdan::Tohum::yeni().kelimeler().join(" ");
        m.kur(&s, "deneme-parola").unwrap();
        assert!(m.aga_katil(&kod).is_err(), "cüzdan açıkken ağ değişmez");
        m.kilitle().unwrap();
        let ilk = String::from_utf8(std::fs::read(k.join("yerel/baslangic.txt")).unwrap()).unwrap();
        m.aga_katil(&kod).unwrap();
        assert!(!m.kasa_var());
        bekle("açılış", || m.program().is_ok());
        let o = m.ozet();
        assert!(!o.dugum.ilk && !o.dugum.hazir, "katılan düğüm eş olmadan hazır sayılmaz");
        assert!(m.es_ekle("evil.com:80").is_err());
        m.es_ekle(&kod).unwrap();
        // Eski ağa kendi koduyla dönülür: cüzdanı yerinde.
        m.aga_katil(&format!("{ilk}@{onion}")).unwrap();
        assert!(m.kasa_var());
        m.ac_parola("deneme-parola").unwrap();
        assert!(m.ozet().dugum.ilk);
        m.kapat();
    }
}
