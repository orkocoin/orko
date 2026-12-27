//! Programın bütünü. Çekirdek (zincir + ağ + cüzdan) tek iş parçacığında çalışır; buradaki
//! bekçi onu düzenli dürter: cüzdanı yetiştirir, kazıcıya iş verir, defterleri diske yazar.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use wh_ag::defter::AdresDefteri;
use wh_ag::tcp::{calistir, simdi, Calistirici, Kapali, Tasiyici, Tcp};
use wh_ag::tor::{Acilis, Tor};
use wh_ag::Dugum;
use wh_cuzdan::{kasa, Cuzdan, Gelen, Tohum};
use wh_depo::{Depo, Hata as DHata, Saklama};
use wh_randomx::HafifRandomX;
use wh_temel::Kimlik;
use wh_zincir::is::{IsKaniti, TestIsi};
use wh_zincir::kazici::taslak;
use wh_zincir::tipler::Blok;
use wh_zincir::{genesis, Ag, CatalAlarmi, Kurallar, Sonuc, Zincir};

use crate::gezgin::{self, AgBilgisi, BlokAyrinti, BlokOzeti, Hareket, IslemTam};
use crate::kazici::{Kazici, Kip};
use crate::yer::{CuzdanDurumu, GonderimBilgisi, Yer};
use crate::{dosya, Hata};

const TUR: Duration = Duration::from_millis(100);
/// Taslak bu kadar saniyede bir tazelenir (yeni işlemler girsin, zaman ilerlesin).
const TASLAK_SURESI: u64 = 10;
const ADRES_KAYIT_SURESI: u64 = 300;
const TOR_DENETIM: Duration = Duration::from_secs(5);
/// Yavaşlık uyarısı: son bu kadar blok...
const YAVAS_BLOK: u64 = 20;
/// ...beklenenin bu katından uzun sürdüyse. Doğal dalgalanmada çok seyrektir.
const YAVAS_KAT: u64 = 3;

pub enum Tasima {
    /// Varsayılan. `program`: tor.exe yolu.
    Tor { program: PathBuf, acilis: Arc<Acilis> },
    /// Hiç bağlantı kurmaz: bakiye görülür, `yalniz` değilse ödeme yapılamaz.
    Kapali,
    /// Yalnız kullanıcı açıkça isterse: IP adresi eşlere görünür.
    Duz { dinle: String },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pow {
    RandomX,
    /// Yalnız testler.
    Test,
}

pub struct Ayar {
    pub kurallar: Kurallar,
    pub klasor: PathBuf,
    pub tasima: Tasima,
    /// Başlangıçta bilinen eşler.
    pub esler: Vec<String>,
    pub arsiv: bool,
    /// Ağın ilk düğümü: eş olmadan da kazar ve öder.
    pub yalniz: bool,
    pub pow: Pow,
    /// Kazım 2 GB'lık tam kiple mi.
    pub tam_kazim: bool,
    /// İlk eşten sonra "eşitlendi" demeden önce beklenen saniye.
    pub oturma: u64,
    pub kasa_zorluk: kasa::Zorluk,
}

#[derive(Clone, Debug)]
pub struct KazimDurumu {
    pub isci: usize,
    pub hiz: f64,
    pub kip: Kip,
    pub bulunan: u64,
    /// Kazım açık ama şu an beklemede (eş yok ya da eşitleniyor).
    pub bekliyor: bool,
    pub hata: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Durum {
    pub yukseklik: u64,
    pub uc: Kimlik,
    pub son_blok_yasi: u64,
    pub giden: usize,
    pub gelen: usize,
    pub adres: Option<String>,
    /// Ağla eşit: ödeme ve kazım yapılabilir.
    pub hazir: bool,
    pub ucret: u64,
    pub catal: Option<CatalAlarmi>,
    /// Bloklar beklenenden çok yavaş geliyor: bağlantı kopuk olabilir ya da düğüm sahte
    /// eşlerle kuşatılmış olabilir. Gelen ödemelere güvenilmemeli.
    pub yavas: bool,
    pub disk_hatasi: Option<String>,
    pub tor_hatasi: Option<String>,
    pub cuzdan: Option<CuzdanDurumu>,
    pub kazim: Option<KazimDurumu>,
}

/// Bekçi ile arayüzün paylaştığı durum.
struct Ortak {
    c: Calistirici,
    /// Yalnız çekirdek iş parçacığında kilitlenir.
    yer: Arc<Mutex<Option<Yer>>>,
    kazici: Mutex<Option<Kazici>>,
    bulunan: Arc<AtomicU64>,
    dur: AtomicBool,
    /// İlk eşin geldiği an (0: eş yok).
    ilk_es: Arc<AtomicU64>,
    tor_hatasi: Mutex<Option<String>>,
    kayit_suruyor: AtomicBool,
    parcaciklar: Mutex<Vec<JoinHandle<()>>>,
    klasor: PathBuf,
    kurallar: Kurallar,
    yalniz: bool,
    oturma: u64,
    kip: Kip,
    pow: Arc<dyn IsKaniti>,
    /// `pow` RandomX ise aynı nesne: kazıcı önbelleği ondan alır.
    rx: Option<Arc<HafifRandomX>>,
    kasa_zorluk: kasa::Zorluk,
    /// Dışarıya (Bitcoin sunucularına) bağlanma yolu.
    tor: Option<Arc<Tor>>,
    duz: bool,
}

pub struct TakasBilgisi {
    pub tohum: [u8; 32],
    pub ag: [u8; 4],
    pub adres: String,
    pub yukseklik: u64,
    pub blok_suresi: u64,
}

pub struct Program {
    o: Arc<Ortak>,
}

/// Düğüm ağla eşit mi: daha çok işli zincir inmiyor ve en az bir eş bir süredir bağlı.
fn hazir_mi(d: &Dugum, ilk_es: &AtomicU64, yalniz: bool, oturma: u64) -> bool {
    if !d.esler().iter().any(|e| e.yukseklik.is_some()) {
        ilk_es.store(0, SeqCst);
        return yalniz && !d.geride();
    }
    let s = simdi();
    let ilk = ilk_es.compare_exchange(0, s, SeqCst, SeqCst).err().unwrap_or(s);
    !d.geride() && s >= ilk + oturma
}

fn yavas_mi(z: &Zincir) -> bool {
    let Some(id) = z.yukseklik().checked_sub(YAVAS_BLOK).and_then(|x| z.ana_kimlik(x)) else { return false };
    let gecen = simdi().saturating_sub(z.baslik(&id).expect("ana zincir").zaman);
    gecen > YAVAS_KAT * YAVAS_BLOK * z.k.blok_suresi
}

/// Programın yanındaki, yoksa geliştirme klasöründeki Tor.
pub fn tor_bul() -> PathBuf {
    let p = wh_ag::tor::varsayilan_program();
    let gelistirme = Path::new("araclar/tor/tor").join(if cfg!(windows) { "tor.exe" } else { "tor" });
    if !p.exists() && gelistirme.exists() { gelistirme } else { p }
}

/// Orko ortak test ağının sabit buluşma düğümleri (`.onion:9333`). Yeni kurulan program ilk
/// bunlara bağlanır, sonra eşlerden başka adresler öğrenir. Sunucular yalnız tanıştırır ve zinciri
/// saklar; her blok yine her düğümde denetlenir.
pub const TEST_TOHUMLARI: &[&str] = &[
    // Oracle (27 Aralık 2026).
    "3d3yjfttluhrotgi7ykf2g2kfsnnkivpiennwdqoig7vv74dvk5s7byd.onion:9333",
];

/// Başlangıcı bu andan (23 Aralık 2026) sonra olan yerel deneme ağları göreli zorluk kipinde çalışır.
pub const GORELI_KIP_BASLANGICI: u64 = 1_798_055_600;

/// Yerel deneme ağı. Başlangıç zamanı klasörde saklanır (ilk açılışta şimdi): zorluk takvimi
/// ona bağlıdır. Başlangıç zorluğu, birkaç çekirdeğin hafif kipte ~30 sn'de blok bulmasına göre.
pub fn yerel_kurallar(klasor: &Path, istenen: Option<u64>) -> Result<Kurallar, Hata> {
    std::fs::create_dir_all(klasor)?;
    let yol = klasor.join("baslangic.txt");
    let genesis_zaman = match dosya::oku(&yol)? {
        Some(b) => String::from_utf8_lossy(&b).trim().parse().map_err(|_| std::io::Error::other("baslangic.txt bozuk"))?,
        None => {
            let z = istenen.unwrap_or_else(simdi);
            dosya::yaz(&yol, z.to_string().as_bytes())?;
            z
        }
    };
    if istenen.is_some_and(|b| b != genesis_zaman) {
        return Err(Hata::BaskaAg);
    }
    let mut k = Kurallar::yerel();
    k.genesis_zaman = genesis_zaman;
    if genesis_zaman < GORELI_KIP_BASLANGICI {
        // Bu tarihten önce açılmış deneme ağları eski kuralla sürer (aynı başlangıç bloğu,
        // mutlak ASERT): kuralı değiştirmek onları "başka ağ" yapardı.
        k.ilk_hedef >>= 6;
        k.hedef_siniri >>= 4;
        k.yari_omur = 600;
        return Ok(k);
    }
    // Deneme ağı tek çekirdekli zayıf bir bilgisayarda da çalışmalı (hafif kipte çekirdek başına
    // ~15 deneme/sn): zorluk 2048'den başlar, 32'ye kadar inebilir. Göreli kip, yarı ömür 200 sn:
    // dört çekirdekli bir bilgisayar (100-185 deneme/sn) birkaç dakikada 30 saniyelik bloğa oturur,
    // zayıf bilgisayarda zorluk her yavaş blokta ~1,4 kat iner. Bekleme en çok 3 dakika sayılır:
    // kapalı kalan ağ açılınca kaçırdığı blokları yetiştirmek için hızlı blok basmaz.
    // Ana ve test ağı bundan etkilenmez.
    k.ilk_hedef >>= 8;
    k.hedef_siniri >>= 4;
    k.yari_omur = 200;
    k.bekleme_siniri = 180;
    Ok(k)
}

impl Program {
    pub fn ac(a: Ayar) -> Result<Self, Hata> {
        std::fs::create_dir_all(a.klasor.join("cuzdan"))?;
        // Başka ağın klasörü açılırsa depo bütün blokları "bozuk" sanıp silerdi.
        let ag_yolu = a.klasor.join("ag.txt");
        let ag: String = genesis(&a.kurallar).kimlik().iter().map(|x| format!("{x:02x}")).collect();
        match dosya::oku(&ag_yolu)? {
            Some(v) if v != ag.as_bytes() => return Err(Hata::BaskaAg),
            Some(_) => {}
            None => dosya::yaz(&ag_yolu, ag.as_bytes())?,
        }
        let rx = matches!(a.pow, Pow::RandomX).then(|| Arc::new(HafifRandomX::new()));
        let pow: Arc<dyn IsKaniti> = match &rx {
            Some(r) => r.clone(),
            None => Arc::new(TestIsi),
        };
        let mut z = Zincir::yeni(a.kurallar.clone(), pow.clone());
        z.bellek_siniri(a.kurallar.geri_alma + 10);
        let saklama = if a.arsiv { Saklama::ARSIV } else { Saklama::NORMAL };
        let mut depo = Depo::ac(&a.klasor.join("zincir"), &a.kurallar, saklama)?;
        match depo.zincire_yukle(&mut z) {
            Ok(_) | Err(DHata::Yukleme(..)) => {}
            // Okunamayan kayıt: oradan kesilir, gerisi ağdan gelir.
            Err(DHata::Bozuk(_)) => depo.geri_al(depo.yukseklik() - z.yukseklik())?,
            Err(e) => return Err(e.into()),
        }
        let mut d = Dugum::new(z, Some(depo), simdi());
        d.arsiv = a.arsiv;
        if a.kurallar.ag == Ag::Yerel {
            // Yerel ağda ücret dönemi ve çapa süresi çok kısa: ambargo da kısa olmalı.
            d.ambargo = (2, 4);
        }
        if let Some(x) = dosya::oku(&a.klasor.join("esler.wh"))?.and_then(|b| AdresDefteri::yukle(&b)) {
            d.defter = x;
        }
        let tohumlar: &[&str] = if a.kurallar.ag == Ag::Test { TEST_TOHUMLARI } else { &[] };
        for e in a.esler.iter().map(String::as_str).chain(tohumlar.iter().copied()) {
            d.defter.ekle(e, "tohum");
        }
        let (tasiyici, tor): (Arc<dyn Tasiyici>, Option<Arc<Tor>>) = match &a.tasima {
            Tasima::Tor { program, acilis } => {
                let t = Tor::baslat_izle(program, &a.klasor.join("tor"), true, acilis.clone())?;
                (t.clone(), Some(t))
            }
            Tasima::Kapali => (Arc::new(Kapali::default()), None),
            Tasima::Duz { dinle } => (Tcp::dinle(dinle)?, None),
        };
        let kip = match (a.pow, a.tam_kazim) {
            (Pow::Test, _) => Kip::Test,
            (_, true) => Kip::Tam,
            (_, false) => Kip::Hafif,
        };
        let o = Arc::new(Ortak {
            c: calistir(d, tasiyici),
            yer: Arc::new(Mutex::new(None)),
            kazici: Mutex::new(None),
            bulunan: Arc::new(AtomicU64::new(0)),
            dur: AtomicBool::new(false),
            ilk_es: Arc::new(AtomicU64::new(0)),
            tor_hatasi: Mutex::new(None),
            kayit_suruyor: AtomicBool::new(false),
            parcaciklar: Mutex::new(vec![]),
            klasor: a.klasor,
            kurallar: a.kurallar,
            yalniz: a.yalniz,
            oturma: a.oturma,
            kip,
            pow,
            rx,
            kasa_zorluk: a.kasa_zorluk,
            tor: tor.clone(),
            duz: matches!(a.tasima, Tasima::Duz { .. }),
        });
        let mut p = vec![];
        {
            let o = o.clone();
            p.push(thread::spawn(move || o.bekci()));
        }
        if let Some(t) = tor {
            let o = o.clone();
            p.push(thread::spawn(move || {
                while o.uyu(TOR_DENETIM) {
                    let r = t.denetle().err().map(|e| e.to_string());
                    if let Ok(mut h) = o.tor_hatasi.lock() {
                        *h = r;
                    }
                }
            }));
        }
        if let Ok(mut x) = o.parcaciklar.lock() {
            x.extend(p);
        }
        Ok(Self { o })
    }

    // ------------------------------------------------------------------ cüzdan

    fn cuzdan_klasoru(&self) -> PathBuf {
        self.o.klasor.join("cuzdan")
    }

    pub fn cuzdan_var(&self) -> bool {
        self.cuzdan_klasoru().join("kasa.wh").exists()
    }

    /// Yeni cüzdan kurar ve açar. Dönen 24 kelime yalnız bir kez gösterilir.
    pub fn cuzdan_kur(&self, parola: &str) -> Result<Vec<String>, Hata> {
        let t = Tohum::yeni();
        self.kasa_yaz(&t, parola)?;
        Ok(t.kelimeler())
    }

    /// 24 kelimeden cüzdanı geri kurar ve açar.
    pub fn cuzdan_geri_kur(&self, kelimeler: &str, parola: &str) -> Result<(), Hata> {
        self.kasa_yaz(&Tohum::kelimelerden(kelimeler)?, parola)
    }

    fn kasa_yaz(&self, t: &Tohum, parola: &str) -> Result<(), Hata> {
        if self.cuzdan_var() {
            return Err(Hata::CuzdanVar);
        }
        let k = self.cuzdan_klasoru();
        // Defter kasadan önce: kasa varsa defter de vardır.
        let c = Cuzdan::new(t, self.o.kurallar.clone());
        dosya::yaz(&Yer::defter_yolu(&k), &c.defter_kaydet()?)?;
        dosya::yaz(&k.join("kasa.wh"), &kasa::kilitle(t, parola, self.o.kasa_zorluk)?)?;
        self.yerlestir(c)
    }

    /// Parolayı denetler ve 24 kelimeyi verir (yedeği görmek için).
    pub fn kelimeler(&self, parola: &str) -> Result<Vec<String>, Hata> {
        let b = dosya::oku(&self.cuzdan_klasoru().join("kasa.wh"))?.ok_or(Hata::CuzdanYok)?;
        Ok(kasa::ac(&b, parola)?.kelimeler())
    }

    /// Parola unutulduğunda: kelimelerden yeniden kurar, var olan kasanın yerine geçer. Eski
    /// dosyalar silinmez, `cuzdan/eski-…` klasörüne kopyalanır. Kelimeler aynı cüzdanınsa
    /// bekleyen ödemelerin defteri korunur.
    pub fn cuzdan_yenile(&self, kelimeler: &str, parola: &str) -> Result<(), Hata> {
        let t = Tohum::kelimelerden(kelimeler)?;
        if !self.cuzdan_var() {
            return self.kasa_yaz(&t, parola);
        }
        self.cuzdan_kapat()?;
        let k = self.cuzdan_klasoru();
        let yeni_kasa = kasa::kilitle(&t, parola, self.o.kasa_zorluk)?;
        let yedek = (0..).map(|i| k.join(format!("eski-{}-{i}", simdi()))).find(|y| !y.exists()).expect("boş ad");
        std::fs::create_dir(&yedek)?;
        for ad in ["kasa.wh", "defter.wh"] {
            if let Some(b) = dosya::oku(&k.join(ad))? {
                dosya::yaz(&yedek.join(ad), &b)?;
            }
        }
        let mut c = Cuzdan::new(&t, self.o.kurallar.clone());
        let ayni = dosya::oku(&Yer::defter_yolu(&k))?.is_some_and(|b| c.defter_yukle(&b).is_ok());
        if !ayni {
            dosya::yaz(&Yer::defter_yolu(&k), &c.defter_kaydet()?)?;
        }
        dosya::yaz(&k.join("kasa.wh"), &yeni_kasa)?;
        if let Some(b) = dosya::oku(&Yer::tarama_yolu(&k))? {
            let _ = c.tarama_yukle(&b);
        }
        self.yerlestir(c)
    }

    pub fn cuzdan_ac(&self, parola: &str) -> Result<(), Hata> {
        let k = self.cuzdan_klasoru();
        let t = kasa::ac(&dosya::oku(&k.join("kasa.wh"))?.ok_or(Hata::CuzdanYok)?, parola)?;
        let mut c = Cuzdan::new(&t, self.o.kurallar.clone());
        let defter = dosya::oku(&Yer::defter_yolu(&k))?.ok_or(Hata::DefterYok)?;
        c.defter_yukle(&defter).map_err(|_| Hata::DefterYok)?;
        // Tarama kaydı yalnız hızdır; bozuksa zincir baştan taranır.
        if let Some(b) = dosya::oku(&Yer::tarama_yolu(&k))? {
            let _ = c.tarama_yukle(&b);
        }
        self.yerlestir(c)
    }

    fn yerlestir(&self, c: Cuzdan) -> Result<(), Hata> {
        let (yer, k) = (self.o.yer.clone(), self.cuzdan_klasoru());
        self.o.komut(move |_| {
            let mut g = yer.lock().map_err(|_| Hata::Durdu)?;
            if g.is_some() {
                return Err(Hata::CuzdanAcik);
            }
            *g = Some(Yer::new(c, k));
            Ok(())
        })?
    }

    /// Cüzdanı bellekten siler. Kazım da durur (ödül adresi cüzdandandır).
    pub fn cuzdan_kapat(&self) -> Result<(), Hata> {
        self.kazim(None)?;
        let yer = self.o.yer.clone();
        self.o.komut(move |_| {
            if let Some(mut y) = yer.lock().map_err(|_| Hata::Durdu)?.take() {
                y.taramayi_yaz()?;
            }
            Ok(())
        })?
    }

    /// Ödeme yapar; gönderim numarasını verir. Dönmeden önce deftere ve diske yazılmıştır.
    pub fn gonder(&self, adres: &str, tutar: u64, not: &str) -> Result<u64, Hata> {
        let (adres, not) = (adres.to_string(), not.to_string());
        self.o.odeme(move |y, d, yalniz| y.gonder(d, yalniz, &adres, tutar, &not))
    }

    /// Öder ya da, para çok parçadaysa, birleştirip kendiliğinden yollamak üzere hazırlar.
    /// `Some(no)`: gitti. `None`: hazırlanıyor (`durum().cuzdan.plan`).
    pub fn gonder_planli(&self, adres: &str, tutar: u64, not: &str) -> Result<Option<u64>, Hata> {
        let (adres, not) = (adres.to_string(), not.to_string());
        self.o.odeme(move |y, d, yalniz| y.gonder_planli(d, yalniz, &adres, tutar, &not))
    }

    /// Hazırlanan ödemeden vazgeçer. Başlamış birleştirmeler zararsızdır, sürer.
    pub fn plan_iptal(&self) -> Result<(), Hata> {
        self.o.cuzdanla(|y, _| {
            y.plan = None;
            Ok(())
        })
    }

    /// Hazırlanan ödeme yapılamadıysa nedeni (bir kez verilir).
    pub fn plan_hatasi_al(&self) -> Option<Hata> {
        self.o.cuzdanla(|y, _| Ok(y.plan_hatasi.take())).ok().flatten()
    }

    /// Hareketler, yeniden eskiye; her türden en çok `azami`.
    pub fn hareketler(&self, azami: usize) -> Result<Vec<Hareket>, Hata> {
        self.o.cuzdanla(move |y, d| Ok(gezgin::hareketler(y, d, azami)))
    }

    // ------------------------------------------------------------------ gezgin

    /// Çekirdekte, varsa açık cüzdanla birlikte okur.
    fn bak<R: Send + 'static>(&self, f: impl FnOnce(&Dugum, Option<&mut Yer>) -> R + Send + 'static) -> Result<R, Hata> {
        let yer = self.o.yer.clone();
        self.o.komut(move |d| Ok(f(d, yer.lock().map_err(|_| Hata::Durdu)?.as_mut())))?
    }

    /// Adres geçerli ve zincirde kayıtlı mı (değilse ona ödeme yapılamaz).
    pub fn adres_kayitli(&self, adres: &str) -> Result<bool, Hata> {
        let p = wh_cuzdan::adres::coz(adres)?;
        self.bak(move |d, _| d.z.durum().kayitli(&p).is_some())
    }

    pub fn ag_bilgisi(&self) -> Result<AgBilgisi, Hata> {
        self.bak(|d, _| gezgin::ag_bilgisi(d))
    }

    /// `son`dan (yoksa uçtan) geriye en çok `adet` (≤100) blok.
    pub fn bloklar(&self, son: Option<u64>, adet: usize) -> Result<Vec<BlokOzeti>, Hata> {
        self.bak(move |d, y| gezgin::bloklar(d, y.as_deref(), son, adet.min(100)))
    }

    pub fn blok_ayrinti(&self, h: u64) -> Result<Option<BlokAyrinti>, Hata> {
        self.bak(move |d, y| gezgin::blok_ayrinti(d, y.as_deref(), h))
    }

    /// `h`: işlemin bulunduğu blok; bilinmiyorsa bekleyenlere bakılır.
    pub fn islem_ayrinti(&self, id: &str, h: Option<u64>) -> Result<Option<IslemTam>, Hata> {
        let id = id.to_string();
        self.bak(move |d, y| gezgin::islem_ayrinti(d, y, &id, h))
    }

    /// Blok numarası, blok ya da işlem kimliğinin başı (en az 6 harf). İşlemler son 5.000
    /// blokta aranır; arama parçalıdır, düğüm arada başka işine bakar.
    pub fn ara(&self, metin: &str) -> Result<Option<(u64, Option<String>)>, Hata> {
        let m = metin.trim().trim_start_matches('#').to_lowercase();
        if let Ok(h) = m.parse::<u64>() {
            if self.bak(move |d, _| d.z.ana_kimlik(h).is_some())? {
                return Ok(Some((h, None)));
            }
        }
        if m.len() < 6 || m.len() > 64 || !m.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(None);
        }
        let k = m.clone();
        if let Some(h) = self.bak(move |d, _| gezgin::blok_ara(d, &k))? {
            return Ok(Some((h, None)));
        }
        let uc = self.bak(|d, _| d.z.yukseklik())?;
        let mut ust = uc;
        while ust > 0 && uc - ust < 5_000 {
            let k = m.clone();
            if let Some((h, id)) = self.bak(move |d, _| gezgin::islem_ara(d, &k, ust, 25))? {
                return Ok(Some((h, Some(id))));
            }
            ust = ust.saturating_sub(25);
        }
        Ok(None)
    }

    // ------------------------------------------------------------------ takas

    /// Takas kilidi kurar (ödeme gibi; gönderim numarasını verir).
    pub fn kilitle(&self, adres: &str, tutar: u64, kilit: [u8; 32], iade: u64) -> Result<u64, Hata> {
        let adres = adres.to_string();
        self.o.odeme(move |y, d, yalniz| y.kilitle(d, yalniz, &adres, tutar, kilit, iade))
    }

    pub fn kilit_sirri(&self, sir: [u8; 32]) -> Result<(), Hata> {
        self.o.cuzdanla(move |y, _| y.kilit_sirri(sir))
    }

    pub fn kilitler(&self) -> Result<Vec<wh_cuzdan::Kilit>, Hata> {
        self.o.cuzdanla(|y, _| Ok(y.c.kilitler().to_vec()))
    }

    /// Takas için cüzdandan gerekenler: tohum, ağ kimliği, adres, yükseklik, blok süresi.
    pub fn takas_bilgisi(&self) -> Result<TakasBilgisi, Hata> {
        let bs = self.o.kurallar.blok_suresi;
        self.o.cuzdanla(move |y, _| {
            Ok(TakasBilgisi {
                tohum: y.c.takas_tohumu(),
                ag: y.c.ag_kimligi(),
                adres: y.c.adres(),
                yukseklik: y.c.yukseklik(),
                blok_suresi: bs,
            })
        })
    }

    pub fn onerilen_onay(&self, tutar: u64) -> Result<u64, Hata> {
        self.o.cuzdanla(move |y, _| Ok(y.c.onerilen_onay(tutar)))
    }

    /// Takas listesini cüzdanın anahtarıyla şifreleyip yazar / okur.
    pub fn takas_yaz(&self, b: Vec<u8>) -> Result<(), Hata> {
        let yol = self.cuzdan_klasoru().join("takas.wh");
        self.o.cuzdanla(move |y, _| {
            let s = y.c.kayit_sifrele("wh3/takas-liste", &b)?;
            dosya::yaz(&yol, &s).map_err(Hata::Yazilamadi)
        })
    }

    pub fn takas_oku(&self) -> Result<Option<Vec<u8>>, Hata> {
        let yol = self.cuzdan_klasoru().join("takas.wh");
        self.o.cuzdanla(move |y, _| match dosya::oku(&yol)? {
            Some(b) => Ok(Some(y.c.kayit_coz("wh3/takas-liste", &b)?)),
            None => Ok(None),
        })
    }

    /// Dışarıya bağlanır: Tor varsa her seferinde yeni devreyle (IP görünmez).
    pub fn disari_baglan(&self, adres: &str) -> std::io::Result<wh_ag::tcp::Baglanti> {
        if let Some(t) = &self.o.tor {
            return t.yeni_devreyle_baglan(adres);
        }
        if self.o.duz {
            let s = std::net::TcpStream::connect(adres)?;
            s.set_read_timeout(Some(Duration::from_secs(60)))?;
            return wh_ag::tcp::tcp_baglanti(s);
        }
        Err(std::io::Error::other("offline"))
    }

    pub fn birlestir(&self) -> Result<u64, Hata> {
        self.o.odeme(|y, d, yalniz| y.birlestir(d, yalniz))
    }

    /// Bekleyen ödemeyi iptal etmeyi dener. Sonuç `gonderimler`den izlenir.
    pub fn iptal(&self, no: u64) -> Result<(), Hata> {
        self.o.odeme(move |y, d, yalniz| y.iptal(d, yalniz, no))
    }

    pub fn gonderimler(&self) -> Result<Vec<GonderimBilgisi>, Hata> {
        self.o.cuzdanla(|y, d| Ok(y.gonderimler(d)))
    }

    pub fn gelenler(&self) -> Result<Vec<Gelen>, Hata> {
        self.o.cuzdanla(|y, d| Ok(y.gelenler(d)))
    }

    /// Adresi zincire kaydeder. Küçük iş arka planda kazılır; sonuç `durum`dan izlenir.
    /// Kayıt bloğa giremeden eskirse kendiliğinden yenilenir.
    pub fn kaydol(&self) -> Result<(), Hata> {
        // Kayıt kendiliğinden de başlar (cüzdan zincirle eşitlenince). Zaten sürüyor ya da
        // adres zaten kayıtlıysa istenen olmuştur: hata değil.
        match self.o.kaydol() {
            Err(Hata::KayitVar) => Ok(()),
            r => r,
        }
    }

    // ------------------------------------------------------------------ kazım

    /// `Some(n)`: n iş parçacığıyla kazar. `None`: durdurur.
    pub fn kazim(&self, isci: Option<usize>) -> Result<(), Hata> {
        if isci.is_some() {
            self.o.cuzdanla(|_, _| Ok(()))?;
        }
        let eski = self.o.kazici.lock().map_err(|_| Hata::Durdu)?.take();
        if let Some(k) = eski {
            k.dur();
        }
        if let Some(n) = isci {
            let (o, bulunan) = (Arc::downgrade(&self.o), self.o.bulunan.clone());
            let bulundu = move |blok: Blok| {
                let Some(o) = o.upgrade() else { return };
                let r = o.c.komut_dene(move |d| d.yerel_blok(blok, simdi()));
                if matches!(r, Some(Ok(Sonuc::UcDegisti { .. }))) {
                    bulunan.fetch_add(1, SeqCst);
                }
            };
            let k = Kazici::baslat(n, self.o.kip, self.o.rx.clone(), Arc::new(bulundu));
            *self.o.kazici.lock().map_err(|_| Hata::Durdu)? = Some(k);
        }
        Ok(())
    }

    // ------------------------------------------------------------------ durum

    pub fn durum(&self) -> Result<Durum, Hata> {
        let kazim = self.o.kazici.lock().map_err(|_| Hata::Durdu)?.as_ref().map(|k| KazimDurumu {
            isci: k.isci(),
            hiz: k.hiz(),
            kip: k.kip(),
            bulunan: self.o.bulunan.load(SeqCst),
            bekliyor: k.bos_mu(),
            hata: k.hata(),
        });
        let tor_hatasi = self.o.tor_hatasi.lock().map_err(|_| Hata::Durdu)?.clone();
        let adres = self.o.c.adres();
        let yer = self.o.yer.clone();
        let (ilk, yalniz, oturma) = (self.o.ilk_es.clone(), self.o.yalniz, self.o.oturma);
        let kayit = self.o.kayit_suruyor.load(SeqCst);
        self.o.komut(move |d| {
            let e = d.esler();
            let bagli = |g: bool| e.iter().filter(|x| x.giden == g && x.yukseklik.is_some()).count();
            Ok(Durum {
                yukseklik: d.z.yukseklik(),
                uc: d.z.uc(),
                son_blok_yasi: simdi().saturating_sub(d.z.uc_baslik().zaman),
                giden: bagli(true),
                gelen: bagli(false),
                adres,
                hazir: hazir_mi(d, &ilk, yalniz, oturma),
                ucret: d.z.durum().eko.ucret,
                catal: d.z.catal_alarmi(),
                yavas: yavas_mi(&d.z),
                disk_hatasi: d.disk_hatasi.clone(),
                tor_hatasi,
                cuzdan: yer.lock().map_err(|_| Hata::Durdu)?.as_ref().map(|y| {
                    let mut c = y.durum(d);
                    c.kayit_suruyor = !c.kayitli && (c.kayit_suruyor || kayit);
                    c
                }),
                kazim,
            })
        })?
    }

    pub fn es_ekle(&self, adres: &str) -> Result<(), Hata> {
        let a = adres.to_string();
        self.o.komut(move |d| {
            d.defter.ekle(&a, "el");
        })
    }

    /// Her şeyi düzgün kapatır: kazıcı durur, cüzdan ve adres defteri diske yazılır.
    pub fn kapat(&self) -> Result<(), Hata> {
        self.kapat_ic()
    }

    fn kapat_ic(&self) -> Result<(), Hata> {
        if self.o.dur.swap(true, SeqCst) {
            return Ok(());
        }
        let r = self.cuzdan_kapat();
        let p = std::mem::take(&mut *self.o.parcaciklar.lock().map_err(|_| Hata::Durdu)?);
        // Önce çekirdek: Tor da durur, onu bekleyen iş parçacıkları çözülür.
        let d = self.o.c.durdur();
        for t in p {
            let _ = t.join();
        }
        dosya::yaz(&self.o.klasor.join("esler.wh"), &d.ok_or(Hata::Durdu)?.defter.kaydet())?;
        r
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.kapat_ic();
    }
}

enum Taslak {
    Ayni,
    Yok,
    Yeni(Box<Blok>, Kimlik),
}

impl Ortak {
    fn komut<R: Send + 'static>(&self, f: impl FnOnce(&mut Dugum) -> R + Send + 'static) -> Result<R, Hata> {
        self.c.komut_dene(f).ok_or(Hata::Durdu)
    }

    /// Açık cüzdanla çekirdekte iş yapar.
    fn cuzdanla<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Yer, &mut Dugum) -> Result<R, Hata> + Send + 'static,
    ) -> Result<R, Hata> {
        let yer = self.yer.clone();
        self.komut(move |d| {
            let mut g = yer.lock().map_err(|_| Hata::Durdu)?;
            f(g.as_mut().ok_or(Hata::CuzdanKapali)?, d)
        })?
    }

    /// Ödeme için: düğüm ağla eşit değilse hata; cüzdanı uca yetiştirip çalıştırır.
    fn odeme<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Yer, &mut Dugum, bool) -> Result<R, Hata> + Send + 'static,
    ) -> Result<R, Hata> {
        let (ilk, yalniz, oturma) = (self.ilk_es.clone(), self.yalniz, self.oturma);
        self.cuzdanla(move |y, d| {
            if !hazir_mi(d, &ilk, yalniz, oturma) {
                return Err(Hata::Esitlenmedi);
            }
            y.tur(d, true, yalniz);
            f(y, d, yalniz)
        })
    }

    fn kaydol(self: &Arc<Self>) -> Result<(), Hata> {
        if self.kayit_suruyor.swap(true, SeqCst) {
            return Err(Hata::KayitVar);
        }
        let is = self.odeme(|y, d, _| {
            if y.kayit_suruyor() {
                return Err(Hata::KayitVar);
            }
            let is = y.c.kayit_isi(&d.z).ok_or(Hata::KayitVar)?;
            y.kayit_istendi();
            Ok(is)
        });
        let is = match is {
            Ok(i) => i,
            Err(e) => {
                self.kayit_suruyor.store(false, SeqCst);
                return Err(e);
            }
        };
        let o = self.clone();
        let t = thread::spawn(move || {
            let n = thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1)) as u64;
            let bulunan = AtomicU64::new(u64::MAX);
            thread::scope(|s| {
                for i in 0..n {
                    let (is, bulunan, o) = (&is, &bulunan, &o);
                    s.spawn(move || {
                        let mut nonce = i;
                        while bulunan.load(SeqCst) == u64::MAX && !o.dur.load(SeqCst) {
                            if is.dene(&*o.pow, nonce) {
                                bulunan.store(nonce, SeqCst);
                            }
                            nonce += n;
                        }
                    });
                }
            });
            let nonce = bulunan.load(SeqCst);
            if nonce != u64::MAX {
                let r = is.bitir(nonce);
                let yer = o.yer.clone();
                o.c.komut_dene(move |d| {
                    if let Ok(mut g) = yer.lock() {
                        // Cüzdan bu arada kapanıp başkası açılmış olabilir.
                        if let Some(y) = g.as_mut().filter(|y| y.c.a.parmak == r.paket.parmak_izi()) {
                            y.kayit_ver(d, r);
                        }
                    }
                });
            }
            o.kayit_suruyor.store(false, SeqCst);
        });
        let mut p = self.parcaciklar.lock().map_err(|_| Hata::Durdu)?;
        p.retain(|x| !x.is_finished());
        p.push(t);
        Ok(())
    }

    /// `false`: program kapanıyor.
    fn uyu(&self, t: Duration) -> bool {
        let mut kalan = t;
        while !kalan.is_zero() && !self.dur.load(SeqCst) {
            let p = kalan.min(TUR);
            thread::sleep(p);
            kalan -= p;
        }
        !self.dur.load(SeqCst)
    }

    fn bekci(self: Arc<Self>) {
        let mut son_is: Option<(Kimlik, u64)> = None;
        let mut son_adres = simdi();
        while self.uyu(TUR) {
            // Kazıcı yeni açıldıysa ya da blok bulduysa işi yoktur: hemen taslak verilir.
            let (kaz, bos) = match self.kazici.lock() {
                Ok(k) => (k.is_some(), k.as_ref().is_some_and(|k| k.bos_mu())),
                Err(_) => return,
            };
            let eski = son_is.filter(|_| !bos);
            let s = simdi();
            let adres_yaz = s >= son_adres + ADRES_KAYIT_SURESI;
            let (yer, ilk, yalniz, oturma) = (self.yer.clone(), self.ilk_es.clone(), self.yalniz, self.oturma);
            let r = self.c.komut_dene(move |d| {
                let hazir = hazir_mi(d, &ilk, yalniz, oturma);
                let mut g = yer.lock().ok()?;
                let mut is = Taslak::Ayni;
                let mut kaydol = false;
                if let Some(y) = g.as_mut() {
                    y.tur(d, hazir, yalniz);
                    kaydol = hazir && std::mem::take(&mut y.kayit_yenile);
                    let uc = d.z.uc();
                    if kaz && !hazir {
                        is = Taslak::Yok;
                    } else if kaz && eski.is_none_or(|(u, t)| u != uc || s >= t + TASLAK_SURESI) {
                        let ic = y.c.odul_ic(&uc);
                        is = match taslak(&mut d.z, &d.havuz, ic, s) {
                            Ok(b) => Taslak::Yeni(Box::new(b), d.z.rx_anahtar(&uc)),
                            Err(_) => Taslak::Yok,
                        };
                    }
                }
                Some((is, kaydol, adres_yaz.then(|| d.defter.kaydet())))
            });
            let Some(Some((is, kaydol, adresler))) = r else { return };
            if kaydol && !self.dur.load(SeqCst) {
                let _ = self.kaydol();
            }
            if let Some(b) = adresler {
                son_adres = s;
                let _ = dosya::yaz(&self.klasor.join("esler.wh"), &b);
            }
            let Ok(k) = self.kazici.lock() else { return };
            let Some(k) = k.as_ref() else { continue };
            match is {
                Taslak::Ayni => {}
                Taslak::Yok => {
                    son_is = None;
                    if !k.bos_mu() {
                        k.is_ver(None);
                    }
                }
                Taslak::Yeni(b, anahtar) => {
                    son_is = Some((b.baslik.onceki, s));
                    k.is_ver(Some((*b, anahtar)));
                }
            }
        }
    }
}
