//! Düğümün ağ çekirdeği. Giriş-çıkış yapmaz ("sans-IO"): olayları alır (bağlandı, mesaj
//! geldi, zaman geçti), yapılacakları (`Eylem`) sıraya koyar. Aynı çekirdek bellekte
//! benzetimde ve gerçek bağlantılarda çalışır.
//!
//! Eşitleme: önce başlıklar (bulucu listesiyle çatal noktası bulunur), sonra bloklar birden
//! çok eşten paralel indirilir ve sırayla zincire eklenir. Yeni bloklar sıkıştırılmış
//! yayılır (başlık + işlem kimlikleri); eksik işlem varsa tam blok istenir.
//!
//! Gizli yayın (Dandelion++): yeni işlem ve kayıt önce "sap" aşamasında duyurulmadan tek bir
//! eşe aktarılır; her düğüm bunu ya tek bir eşe aktarmaya devam eder ya da (dönem başına
//! %10 olasılıkla "dağıtma kipindeyse") herkese duyurur. Böylece işlemi ilk görenler kaynağın
//! IP adresini bilemez. Sap yolu 10 dakikalık dönemlerle değişir; her gelen eş için aktarılacak
//! eş dönem boyunca sabittir. Aktarılan işlem 30-60 sn içinde duyurulmuş görülmezse düğüm
//! onu kendisi duyurur (işlemi yutan eşe karşı).
//!
//! Ceza: kural çiğneyen eş puan alır; 100 puanda bağlantı kesilir ve adresi 24 saat yasaklanır.
//! Yarış yüzünden olabilecek durumlar (ör. havuzda çift harcama, eski çapa) cezalandırılmaz.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use primitive_types::U256;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use wh_depo::Depo;
use wh_temel::Kimlik;
use wh_zincir::is::{hedef_ac, hedef_sikistir, hedefi_tutar, is_miktari, rx_anahtar_yuksekligi, sonraki_hedef};
use wh_zincir::tipler::{Baslik, Blok, Islem, Kayit, BASLIK_SURUMU};
use wh_zincir::{Ag, Havuz, Hata as ZHata, Sonuc, Zincir};

use crate::defter::AdresDefteri;
use crate::mesaj::*;

pub type EsNo = u64;

pub const AZAMI_GIDEN: usize = 8;
pub const AZAMI_GELEN: usize = 64;
/// Bir eşten aynı anda en çok bu kadar blok istenir.
const ES_BASINA_ISTEK: usize = 16;
/// İndirme penceresi: kuyruğun önündeki bu kadar blok için istek atılır.
const PENCERE: usize = 64;
/// Bağlanamayan bloklar için bekleme alanı.
const AZAMI_BEKLEYEN: usize = 512;
/// Gelen başlık yığınında iş kanıtı denetlenen başlık sayısı (ilk, son ve rastgeleler).
const IS_ORNEGI: usize = 4;
/// İlan ettiği bloğu veremeyen eşten bu kadar saniye başlık istenmez.
const BASLIK_KUSU: u64 = 60;
/// Kuyruk bundan uzunsa yeni başlık istenmez.
const AZAMI_KUYRUK: usize = 4000;
const ISTEK_SURESI: u64 = 30;
const PING_ARALIK: u64 = 60;
const YASAK_SURESI: u64 = 24 * 3600;
const BILINEN_SINIRI: usize = 4096;
pub const YASAK_PUANI: u32 = 100;
/// Sap yolu bu kadar saniyede bir yeniden seçilir.
const SAP_DONEMI: u64 = 600;
/// Dönem başına "dağıtma kipi" olasılığı.
const DAGITMA_OLASILIGI: f64 = 0.1;
/// Sap yolunda en çok bu kadar aktarıcı eş.
const SAP_ESI: usize = 2;
const AZAMI_SAP: usize = 1000;

/// Gizli aktarımdaki öğe. En çok AZAMI_SAP tane durur; boyut farkı önemsiz.
#[derive(Clone)]
#[allow(clippy::large_enum_variant)]
enum SapOge {
    Islem(Islem),
    Kayit(Kayit),
}

impl SapOge {
    fn kimlik(&self) -> Kimlik {
        match self {
            SapOge::Islem(i) => i.kimlik(),
            SapOge::Kayit(r) => r.kimlik(),
        }
    }
    fn mesaj(&self) -> Mesaj {
        match self {
            SapOge::Islem(i) => Mesaj::SapIslem(Box::new(i.clone())),
            SapOge::Kayit(r) => Mesaj::SapKayit(Box::new(r.clone())),
        }
    }
}

/// Taşıyıcının yapması gereken iş.
#[derive(Debug, PartialEq, Eq)]
pub enum Eylem {
    Gonder(EsNo, Vec<u8>),
    Kes(EsNo),
    /// Bu adrese yeni giden bağlantı aç (`baglandi` ya da `baglanamadi` ile bildir).
    Baglan(String),
}

/// Sınırlı küme: en eski öğe atılır.
#[derive(Default)]
struct Sinirli {
    kume: HashSet<Kimlik>,
    sira: VecDeque<Kimlik>,
}

impl Sinirli {
    fn ekle(&mut self, k: Kimlik) {
        if self.kume.insert(k) {
            self.sira.push_back(k);
            if self.sira.len() > BILINEN_SINIRI {
                let e = self.sira.pop_front().unwrap();
                self.kume.remove(&e);
            }
        }
    }
    fn var(&self, k: &Kimlik) -> bool {
        self.kume.contains(k)
    }
}

/// Doğrulanmayı bekleyen başlık: yüksekliği ve ona kadarki toplam iş.
#[derive(Clone)]
struct KuyrukBasligi {
    baslik: Baslik,
    yukseklik: u64,
    toplam_is: U256,
}

struct Es {
    giden: bool,
    adres: Option<String>,
    merhaba: Option<Merhaba>,
    toplam_is: U256,
    ceza: u32,
    /// İstenen bloklar → istek zamanı.
    bloklar: HashMap<Kimlik, u64>,
    baslik_istegi: Option<u64>,
    /// Bu zamana kadar bu eşten başlık istenmez.
    baslik_kus: u64,
    /// Bu eşin başlıklarını gönderdiği (yani sunabileceği) bloklar.
    sunabilir: HashSet<Kimlik>,
    bildigi: Sinirli,
    istenen_islem: HashSet<Kimlik>,
    istenen_kayit: HashSet<Kimlik>,
    adres_istendi: bool,
    adres_verildi: bool,
    /// Eş kendi adresini bir kez (istenmeden) bildirebilir.
    tanitti: bool,
    ping: Option<(u64, u64)>,
    son_ping: u64,
    gecikme_sayisi: u32,
}

/// Dışarıya gösterilen eş bilgisi.
#[derive(Clone, Debug)]
pub struct EsBilgisi {
    pub no: EsNo,
    pub giden: bool,
    pub adres: Option<String>,
    pub yukseklik: Option<u64>,
    pub ceza: u32,
}

pub struct Dugum {
    pub z: Zincir,
    pub havuz: Havuz,
    pub depo: Option<Depo>,
    /// Zincir diske yazılamıyorsa nedeni.
    pub disk_hatasi: Option<String>,
    pub arsiv: bool,
    pub defter: AdresDefteri,
    esler: BTreeMap<EsNo, Es>,
    cikti: VecDeque<Eylem>,
    /// İndirilecek bloklar (başlık sırasıyla).
    kuyruk: VecDeque<Kimlik>,
    kuyruktaki: HashMap<Kimlik, KuyrukBasligi>,
    /// Bir eş gitti ya da blok veremedi: kuyrukta sunulamayan blok kalmış olabilir.
    ayiklanacak: bool,
    /// İstenen blok → hangi eşten.
    istenen: HashMap<Kimlik, EsNo>,
    /// Gelmiş ama ebeveyni henüz bağlanmamış bloklar.
    bekleyen: HashMap<Kimlik, (Blok, EsNo)>,
    reddedilen: Sinirli,
    /// Şimdilik alınmayan (çapa henüz bilinmiyor, havuz dolu...) öğeler; uç değişince unutulur.
    gecici_red: Sinirli,
    /// Bağlantı denenen adresler (sonuç bekleniyor).
    deneniyor: HashSet<String>,
    yasakli: HashMap<String, u64>,
    /// Kendi adresimiz (kendimize bağlanmamak için).
    pub benim_adres: Option<String>,
    simdi: u64,
    rng: StdRng,
    /// Uç değişti, henüz duyurulmadı.
    duyurulacak_uc: bool,
    /// Gizli aktarımdaki öğeler → (öğe, ambargo bitişi).
    sap: HashMap<Kimlik, (SapOge, u64)>,
    sap_donem_bitis: u64,
    sap_esleri: Vec<EsNo>,
    /// Kaynak eş (yerel için `None`) → aktarılacak eş (dönem boyunca sabit).
    sap_esleme: HashMap<Option<EsNo>, EsNo>,
    dagitma_kipi: bool,
    /// Ambargo süresi aralığı (sn). Testlerde kısaltılabilir.
    pub ambargo: (u64, u64),
}

/// Zincirin seçim kuralı için: bir zincirin toplam işi.
fn zincir_isi(z: &Zincir, id: &Kimlik) -> Option<U256> {
    z.toplam_is_of(id)
}

impl Dugum {
    pub fn new(z: Zincir, depo: Option<Depo>, simdi: u64) -> Self {
        let mut rng = StdRng::from_rng(&mut rand::rng());
        Self {
            z,
            havuz: Havuz::new(),
            depo,
            disk_hatasi: None,
            arsiv: false,
            defter: AdresDefteri::new(&mut rng),
            esler: BTreeMap::new(),
            cikti: VecDeque::new(),
            kuyruk: VecDeque::new(),
            kuyruktaki: HashMap::new(),
            ayiklanacak: false,
            istenen: HashMap::new(),
            bekleyen: HashMap::new(),
            reddedilen: Sinirli::default(),
            gecici_red: Sinirli::default(),
            deneniyor: HashSet::new(),
            yasakli: HashMap::new(),
            benim_adres: None,
            simdi,
            rng,
            duyurulacak_uc: false,
            sap: HashMap::new(),
            sap_donem_bitis: 0,
            sap_esleri: vec![],
            sap_esleme: HashMap::new(),
            dagitma_kipi: false,
            ambargo: (30, 60),
        }
    }

    // ------------------------------------------------------------------ dış arayüz

    /// Sıradaki eylem.
    pub fn eylem(&mut self) -> Option<Eylem> {
        self.cikti.pop_front()
    }

    pub fn esler(&self) -> Vec<EsBilgisi> {
        self.esler
            .iter()
            .map(|(no, e)| EsBilgisi {
                no: *no,
                giden: e.giden,
                adres: e.adres.clone(),
                yukseklik: e.merhaba.as_ref().map(|m| m.yukseklik),
                ceza: e.ceza,
            })
            .collect()
    }

    pub fn yasakli_mi(&self, adres: &str) -> bool {
        self.yasakli.get(adres).is_some_and(|&t| t > self.simdi)
    }

    /// Eşitleniyor mu (indirilecek blok var mı).
    pub fn esitleniyor(&self) -> bool {
        !self.kuyruk.is_empty()
    }

    /// Bizimkinden çok iş taşıyan (başlıkları denetlenmiş) bir zincir indiriliyor mu. Kazıcı
    /// bu sırada durmalı; ucuz bir yan dal kazımı durduramaz.
    pub fn geride(&self) -> bool {
        self.kuyruk.back().and_then(|id| self.kuyruktaki.get(id)).is_some_and(|b| b.toplam_is > self.z.toplam_is())
    }

    /// Selamlaşması bitmiş giden eş var mı: kendi işlemimiz gizli yoldan yollanabilir.
    pub fn sap_hazir(&self) -> bool {
        self.esler.values().any(|e| e.giden && e.merhaba.is_some())
    }

    /// Yeni bağlantı. `false` dönerse taşıyıcı bağlantıyı kapatmalı.
    pub fn baglandi(&mut self, no: EsNo, giden: bool, adres: Option<String>, simdi: u64) -> bool {
        self.simdi = simdi;
        if let Some(a) = &adres {
            self.deneniyor.remove(a);
            if self.yasakli_mi(a) {
                return false;
            }
        }
        if !giden && self.esler.values().filter(|e| !e.giden).count() >= AZAMI_GELEN {
            return false;
        }
        let es = Es {
            giden,
            adres,
            merhaba: None,
            toplam_is: U256::zero(),
            ceza: 0,
            bloklar: HashMap::new(),
            baslik_istegi: None,
            baslik_kus: 0,
            sunabilir: HashSet::new(),
            bildigi: Sinirli::default(),
            istenen_islem: HashSet::new(),
            istenen_kayit: HashSet::new(),
            adres_istendi: false,
            adres_verildi: false,
            tanitti: false,
            ping: None,
            son_ping: simdi,
            gecikme_sayisi: 0,
        };
        self.esler.insert(no, es);
        let m = Mesaj::Merhaba(Merhaba {
            surum: PROTOKOL_SURUMU,
            ag: self.z.k.ag_kimligi,
            yukseklik: self.z.yukseklik(),
            toplam_is: self.z.toplam_is(),
            uc: self.z.uc(),
            arsiv: self.arsiv,
        });
        self.gonder(no, &m);
        true
    }

    pub fn baglanamadi(&mut self, adres: &str) {
        self.deneniyor.remove(adres);
        self.defter.basarisiz(adres);
    }

    pub fn koptu(&mut self, no: EsNo) {
        if let Some(es) = self.esler.remove(&no) {
            for id in es.bloklar.keys() {
                self.istenen.remove(id);
            }
            self.ayiklanacak |= !es.sunabilir.is_empty();
        }
    }

    /// Eşten gelen bayt mesajı.
    pub fn mesaj(&mut self, no: EsNo, bayt: &[u8], simdi: u64) {
        self.simdi = simdi;
        if !self.esler.contains_key(&no) {
            return;
        }
        match Mesaj::coz(bayt) {
            Ok(m) => self.isle(no, m),
            Err(_) => self.ceza(no, YASAK_PUANI),
        }
        self.planla();
        self.uc_duyur();
    }

    /// Kendi kazdığımız blok.
    pub fn yerel_blok(&mut self, b: Blok, simdi: u64) -> Result<Sonuc, ZHata> {
        self.simdi = simdi;
        let r = self.blok_ekle(b, None);
        self.uc_duyur();
        r
    }

    /// Kendi cüzdanımızın işlemi: denetlenir, sonra gizli yayınla (sap) tek eşe aktarılır.
    /// Kendi işlemimiz dağıtma kipinde de hiçbir zaman doğrudan duyurulmaz.
    pub fn yerel_islem(&mut self, i: Islem) -> Result<Kimlik, ZHata> {
        // Cüzdanın yenilediği ya da iptal ettiği işlem, kendi düğümümüzde eskisinin yerine geçer.
        // Aynı işlemin yeniden yayını da buradan geçer: yine gizli yoldan (sap) başlar.
        let eski = self.havuz.cakisani_cikar(&i);
        if let Err(e) = self.havuz.islem_uygun(&mut self.z, &i) {
            for x in eski {
                let _ = self.havuz.islem_ekle(&mut self.z, x);
            }
            return Err(e);
        }
        // Yenilenen ödeme eskisinin ambargosunu devralır: sayaç her yenilemede sıfırlansaydı,
        // aktarıcı eş işlemi yutarken ödeme hiç duyurulmazdı.
        let mut bitis = u64::MAX;
        self.sap.retain(|_, (o, t)| {
            let ayni = matches!(o, SapOge::Islem(e) if e.nf.iter().any(|n| i.nf.contains(n)));
            if ayni {
                bitis = bitis.min(*t);
            }
            !ayni
        });
        let id = i.kimlik();
        self.sap_aktar(None, SapOge::Islem(i));
        if let Some((_, t)) = self.sap.get_mut(&id) {
            *t = bitis.min(*t);
        }
        Ok(id)
    }

    pub fn yerel_kayit(&mut self, r: Kayit) -> Result<Kimlik, ZHata> {
        self.havuz.kayit_uygun(&self.z, &r)?;
        let id = r.kimlik();
        self.sap_aktar(None, SapOge::Kayit(r));
        Ok(id)
    }

    /// Gizli aktarımda bekleyen öğe sayısı.
    pub fn sap_sayisi(&self) -> usize {
        self.sap.len()
    }

    /// Zaman geçti: zaman aşımları, ping, eşitleme denetimi, yeni bağlantılar.
    pub fn tik(&mut self, simdi: u64) {
        self.simdi = simdi;
        self.yasakli.retain(|_, t| *t > simdi);
        // Gecikmiş blok istekleri başka eşe verilir.
        let mut gec = vec![];
        let mut kes = vec![];
        for (no, e) in self.esler.iter_mut() {
            let eski: Vec<Kimlik> =
                e.bloklar.iter().filter(|(_, &t)| t + ISTEK_SURESI <= simdi).map(|(k, _)| *k).collect();
            if !eski.is_empty() {
                e.gecikme_sayisi += 1;
                if e.gecikme_sayisi >= 3 {
                    kes.push(*no);
                }
            }
            for k in eski {
                e.bloklar.remove(&k);
                e.sunabilir.remove(&k);
                gec.push(k);
            }
            if e.baslik_istegi.is_some_and(|t| t + ISTEK_SURESI <= simdi) {
                kes.push(*no);
            }
            if e.merhaba.is_none() && e.son_ping + ISTEK_SURESI <= simdi {
                kes.push(*no);
            }
            if let Some((_, t)) = e.ping {
                if t + PING_ARALIK <= simdi {
                    kes.push(*no);
                }
            }
        }
        for k in gec {
            self.ayiklanacak = true;
            self.istenen.remove(&k);
        }
        for no in kes {
            self.kes(no);
        }
        // Ping.
        let ping_atilacak: Vec<EsNo> = self
            .esler
            .iter()
            .filter(|(_, e)| e.merhaba.is_some() && e.ping.is_none() && e.son_ping + PING_ARALIK <= simdi)
            .map(|(n, _)| *n)
            .collect();
        for no in ping_atilacak {
            let n: u64 = self.rng.random();
            let e = self.esler.get_mut(&no).unwrap();
            e.ping = Some((n, simdi));
            e.son_ping = simdi;
            self.gonder(no, &Mesaj::Ping(n));
        }
        self.sap_tik();
        // Dalın kökü budanmış olabilir: arada bir yine de denetle.
        self.ayiklanacak |= !self.kuyruk.is_empty() && simdi.is_multiple_of(10);
        self.kuyruk_ayikla();
        self.depo_esitle();
        self.esitleme_denetle();
        self.planla();
        self.baglanti_ac();
        self.uc_duyur();
    }

    // ------------------------------------------------------------------ gizli yayın

    /// Dönem dolduysa sap eşlerini ve kipi yeniden seçer.
    fn sap_donemi(&mut self) {
        let gecerli = |s: &Self, no: &EsNo| s.esler.get(no).is_some_and(|e| e.giden && e.merhaba.is_some());
        let kopan = self.sap_esleri.iter().any(|n| !gecerli(self, n));
        if self.simdi < self.sap_donem_bitis && !kopan && !self.sap_esleri.is_empty() {
            return;
        }
        if self.simdi >= self.sap_donem_bitis {
            self.sap_donem_bitis = self.simdi + SAP_DONEMI;
            self.dagitma_kipi = self.rng.random_bool(DAGITMA_OLASILIGI);
        }
        let mut aday: Vec<EsNo> = self.esler.keys().filter(|n| gecerli(self, n)).copied().collect();
        let mut secilen = vec![];
        while secilen.len() < SAP_ESI && !aday.is_empty() {
            secilen.push(aday.swap_remove(self.rng.random_range(0..aday.len())));
        }
        self.sap_esleri = secilen;
        self.sap_esleme.clear();
    }

    /// Öğeyi sap yolunda bir sonraki eşe aktarır; aktarılacak eş yoksa herkese duyurur.
    fn sap_aktar(&mut self, kaynak: Option<EsNo>, oge: SapOge) {
        let id = oge.kimlik();
        if self.sap.contains_key(&id) || self.sap.len() >= AZAMI_SAP {
            return;
        }
        self.sap_donemi();
        let hedef = match self.sap_esleme.get(&kaynak) {
            Some(h) if self.sap_esleri.contains(h) => Some(*h),
            _ if self.sap_esleri.is_empty() => None,
            _ => {
                let h = self.sap_esleri[self.rng.random_range(0..self.sap_esleri.len())];
                self.sap_esleme.insert(kaynak, h);
                Some(h)
            }
        };
        let Some(hedef) = hedef.filter(|h| Some(*h) != kaynak) else {
            self.dagit(kaynak, oge);
            return;
        };
        let (a, b) = self.ambargo;
        let bitis = self.simdi + self.rng.random_range(a..=b.max(a));
        self.gonder(hedef, &oge.mesaj());
        self.sap.insert(id, (oge, bitis));
    }

    /// Öğeyi havuza alıp bütün eşlere duyurur ("çiçeklenme").
    fn dagit(&mut self, kaynak: Option<EsNo>, oge: SapOge) {
        self.sap.remove(&oge.kimlik());
        match oge {
            SapOge::Islem(i) => {
                if let Ok(id) = self.havuz.islem_ekle(&mut self.z, i) {
                    self.duyur(kaynak, vec![id], vec![]);
                }
            }
            SapOge::Kayit(r) => {
                if let Ok(id) = self.havuz.kayit_ekle(&self.z, r) {
                    self.duyur(kaynak, vec![], vec![id]);
                }
            }
        }
    }

    /// Ambargosu dolan ve hâlâ duyurulmamış öğeleri kendimiz duyururuz.
    fn sap_tik(&mut self) {
        let havuz = &self.havuz;
        self.sap.retain(|id, _| havuz.islem(id).is_none() && havuz.kayit(id).is_none());
        let biten: Vec<Kimlik> = self.sap.iter().filter(|(_, (_, t))| *t <= self.simdi).map(|(k, _)| *k).collect();
        for k in biten {
            if let Some((oge, _)) = self.sap.remove(&k) {
                self.dagit(None, oge);
            }
        }
    }

    /// Eşten gelen sap öğesi: denetlenir; dağıtma kipindeysek duyurulur, değilse aktarılır.
    fn sap_al(&mut self, no: EsNo, oge: SapOge) {
        let id = oge.kimlik();
        if self.sap.contains_key(&id)
            || self.havuz.islem(&id).is_some()
            || self.havuz.kayit(&id).is_some()
            || self.reddedildi(&id)
        {
            return;
        }
        let r = match &oge {
            SapOge::Islem(i) => self.havuz.islem_uygun(&mut self.z, i),
            SapOge::Kayit(k) => self.havuz.kayit_uygun(&self.z, k),
        };
        match r {
            Ok(()) => {}
            Err(ZHata::Kanit(_)) | Err(ZHata::PaketBozuk) => {
                self.reddedilen.ekle(id);
                self.ceza(no, YASAK_PUANI);
                return;
            }
            Err(ZHata::DamgaYetersiz) => {
                self.reddedilen.ekle(id);
                self.ceza(no, 20);
                return;
            }
            Err(_) => {
                self.gecici_red.ekle(id);
                return;
            }
        }
        self.sap_donemi();
        if self.dagitma_kipi {
            self.dagit(Some(no), oge);
        } else {
            self.sap_aktar(Some(no), oge);
        }
    }

    // ------------------------------------------------------------------ yardımcılar

    fn gonder(&mut self, no: EsNo, m: &Mesaj) {
        self.cikti.push_back(Eylem::Gonder(no, m.kodla()));
    }

    fn kes(&mut self, no: EsNo) {
        if self.esler.contains_key(&no) {
            self.koptu(no);
            self.cikti.push_back(Eylem::Kes(no));
        }
    }

    /// Eşe ceza puanı verir; 100'e ulaşırsa bağlantıyı keser ve adresini yasaklar.
    fn ceza(&mut self, no: EsNo, puan: u32) {
        let Some(e) = self.esler.get_mut(&no) else { return };
        e.ceza += puan;
        if e.ceza >= YASAK_PUANI {
            if let Some(a) = e.adres.clone() {
                self.yasakli.insert(a, self.simdi + YASAK_SURESI);
            }
            self.kes(no);
        }
    }

    /// Bulucu: ana zincirden üstel aralıklarla kimlikler (önce kuyruğun sonu).
    fn bulucu(&self) -> Vec<Kimlik> {
        let mut v = vec![];
        if let Some(son) = self.kuyruk.back() {
            v.push(*son);
        }
        let mut h = self.z.yukseklik();
        let mut adim = 1u64;
        loop {
            v.push(self.z.ana_kimlik(h).unwrap());
            if h == 0 || v.len() >= AZAMI_BULUCU - 1 {
                break;
            }
            if v.len() >= 10 {
                adim *= 2;
            }
            h = h.saturating_sub(adim);
        }
        if h != 0 {
            v.push(self.z.ana_kimlik(0).unwrap());
        }
        v
    }

    fn basliklar_iste(&mut self, no: EsNo) {
        let Some(e) = self.esler.get_mut(&no) else { return };
        if e.baslik_istegi.is_some() || self.kuyruk.len() > AZAMI_KUYRUK {
            return;
        }
        e.baslik_istegi = Some(self.simdi);
        let b = self.bulucu();
        self.gonder(no, &Mesaj::BasliklarIste(b));
    }

    /// Bizden çok işi olan eş varsa ondan başlık iste.
    fn esitleme_denetle(&mut self) {
        if !self.kuyruk.is_empty() || self.esler.values().any(|e| e.baslik_istegi.is_some()) {
            return;
        }
        let bizim = self.z.toplam_is();
        let aday: Vec<EsNo> =
            self.esler.iter().filter(|(_, e)| e.merhaba.is_some() && e.toplam_is > bizim && e.baslik_kus <= self.simdi).map(|(n, _)| *n).collect();
        if let Some(&no) = aday.get(self.rng.random_range(0..aday.len().max(1))) {
            self.basliklar_iste(no);
        }
    }

    fn reddedildi(&self, id: &Kimlik) -> bool {
        self.reddedilen.var(id) || self.gecici_red.var(id)
    }

    /// Hiçbir eşin sunamadığı blokları (ve ardıllarını) kuyruktan atar. Yoksa sahte başlık
    /// verip giden bir eş indirme penceresini sonsuza kadar tıkardı.
    fn kuyruk_ayikla(&mut self) {
        if !std::mem::take(&mut self.ayiklanacak) {
            return;
        }
        let mut canli: HashSet<Kimlik> = HashSet::new();
        for id in &self.kuyruk {
            let Some(b) = self.kuyruktaki.get(id) else { continue };
            let bagli = self.z.biliniyor(&b.baslik.onceki) || canli.contains(&b.baslik.onceki);
            let var = self.istenen.contains_key(id)
                || self.bekleyen.contains_key(id)
                || self.esler.values().any(|e| e.sunabilir.contains(id));
            if bagli && var {
                canli.insert(*id);
            }
        }
        self.kuyruk.retain(|id| canli.contains(id));
        self.kuyruktaki.retain(|id, _| canli.contains(id));
        self.bekleyen.retain(|id, _| canli.contains(id));
        for e in self.esler.values_mut() {
            e.sunabilir.retain(|id| canli.contains(id));
        }
    }

    /// Kuyruğun önündeki blokları uygun eşlere dağıtır.
    fn planla(&mut self) {
        let z = &self.z;
        self.kuyruk.retain(|id| !z.biliniyor(id));
        self.kuyruktaki.retain(|id, _| !z.biliniyor(id));
        let mut istekler: BTreeMap<EsNo, Vec<Kimlik>> = BTreeMap::new();
        for id in self.kuyruk.iter().take(PENCERE) {
            if self.istenen.contains_key(id) || self.bekleyen.contains_key(id) {
                continue;
            }
            let secilen = self
                .esler
                .iter()
                .filter(|(n, e)| {
                    e.sunabilir.contains(id)
                        && e.bloklar.len() + istekler.get(n).map_or(0, Vec::len) < ES_BASINA_ISTEK
                })
                .min_by_key(|(n, e)| e.bloklar.len() + istekler.get(n).map_or(0, Vec::len))
                .map(|(n, _)| *n);
            if let Some(n) = secilen {
                istekler.entry(n).or_default().push(*id);
            }
        }
        for (no, ids) in istekler {
            let e = self.esler.get_mut(&no).unwrap();
            for id in &ids {
                e.bloklar.insert(*id, self.simdi);
                self.istenen.insert(*id, no);
            }
            self.gonder(no, &Mesaj::BloklarIste(ids));
        }
    }

    fn baglanti_ac(&mut self) {
        let giden = self.esler.values().filter(|e| e.giden).count() + self.deneniyor.len();
        if giden >= AZAMI_GIDEN {
            return;
        }
        let bagli: HashSet<String> = self.esler.values().filter_map(|e| e.adres.clone()).collect();
        for _ in giden..AZAMI_GIDEN {
            let deneniyor = &self.deneniyor;
            let yasakli = &self.yasakli;
            let simdi = self.simdi;
            let ben = self.benim_adres.clone();
            let a = self.defter.sec(&mut self.rng, |a| {
                !bagli.contains(a)
                    && !deneniyor.contains(a)
                    && !yasakli.get(a).is_some_and(|&t| t > simdi)
                    && ben.as_deref() != Some(a)
            });
            let Some(a) = a else { break };
            self.deneniyor.insert(a.clone());
            self.cikti.push_back(Eylem::Baglan(a));
        }
    }

    /// İşlem/kayıt kimliklerini (kaynak dışındaki, bilmeyen) eşlere duyurur.
    fn duyur(&mut self, kaynak: Option<EsNo>, islemler: Vec<Kimlik>, kayitlar: Vec<Kimlik>) {
        let hedefler: Vec<EsNo> =
            self.esler.iter().filter(|(n, e)| Some(**n) != kaynak && e.merhaba.is_some()).map(|(n, _)| *n).collect();
        for no in hedefler {
            let e = self.esler.get_mut(&no).unwrap();
            let i: Vec<Kimlik> = islemler.iter().filter(|k| !e.bildigi.var(k)).copied().collect();
            let r: Vec<Kimlik> = kayitlar.iter().filter(|k| !e.bildigi.var(k)).copied().collect();
            if i.is_empty() && r.is_empty() {
                continue;
            }
            for k in i.iter().chain(&r) {
                e.bildigi.ekle(*k);
            }
            self.gonder(no, &Mesaj::Duyur { islemler: i, kayitlar: r });
        }
    }

    /// Uç değiştiyse ve eşitleme bittiyse yeni ucu sıkıştırılmış blok olarak duyurur.
    fn uc_duyur(&mut self) {
        if !self.duyurulacak_uc || self.geride() {
            return;
        }
        self.duyurulacak_uc = false;
        let uc = self.z.uc();
        let Some(b) = self.z.blok(&uc) else { return };
        let m = Mesaj::YeniBlok(Box::new(YeniBlok::blok(b)));
        let bayt = m.kodla();
        let bizim = self.z.toplam_is();
        for (no, e) in self.esler.iter_mut() {
            if e.merhaba.is_none() || e.bildigi.var(&uc) {
                continue;
            }
            e.bildigi.ekle(uc);
            e.toplam_is = e.toplam_is.max(bizim);
            self.cikti.push_back(Eylem::Gonder(*no, bayt.clone()));
        }
    }

    /// Güçlü yan dalın bloğunu eşlere geçirir. Saldırgan dalını ağın yalnız bir kısmına
    /// gösterip ötekilerin alarmını susturamasın.
    fn yan_duyur(&mut self, id: Kimlik, y: YeniBlok) {
        if !self.z.dal_onemli(&id) {
            return;
        }
        let bayt = Mesaj::YeniBlok(Box::new(y)).kodla();
        for (no, e) in self.esler.iter_mut() {
            if e.merhaba.is_some() && !e.bildigi.var(&id) {
                e.bildigi.ekle(id);
                self.cikti.push_back(Eylem::Gonder(*no, bayt.clone()));
            }
        }
    }

    /// Bloğu zincire ekler; ardından bekleyen çocuklarını da.
    fn blok_ekle(&mut self, b: Blok, kaynak: Option<EsNo>) -> Result<Sonuc, ZHata> {
        let id = b.kimlik();
        if !self.z.biliniyor(&b.baslik.onceki) {
            if let Some(no) = kaynak {
                if self.bekleyen.len() < AZAMI_BEKLEYEN {
                    self.bekleyen.insert(id, (b, no));
                }
                self.basliklar_iste(no);
            }
            return Err(ZHata::EbeveynYok);
        }
        // Uca bağlanmayan blok yan dal olabilir; duyurusu ekleme gövdeyi almadan hazırlanır.
        let yan = (b.baslik.onceki != self.z.uc()).then(|| YeniBlok::blok(&b));
        let r = self.z.ekle(b, self.simdi);
        match &r {
            Ok(s) => {
                self.sonuc_uygula(s);
                if let (Some(y), Sonuc::YanDal | Sonuc::DerinCatal) = (yan, s) {
                    self.yan_duyur(id, y);
                }
            }
            Err(ZHata::ZamanIleride) => {}
            Err(_) => {
                // Geçersiz blok: gönderen yasaklanır; kuyruktaki ardılları boşa gider.
                if let Some(no) = kaynak {
                    self.ceza(no, YASAK_PUANI);
                }
                if self.kuyruktaki.contains_key(&id) {
                    self.kuyruk.clear();
                    self.kuyruktaki.clear();
                    self.ayiklanacak = true;
                }
            }
        }
        // Ebeveyni artık bilinen bekleyenler.
        loop {
            let hazir: Vec<Kimlik> =
                self.bekleyen.iter().filter(|(_, (b, _))| self.z.biliniyor(&b.baslik.onceki)).map(|(k, _)| *k).collect();
            if hazir.is_empty() {
                break;
            }
            for k in hazir {
                let (b, no) = self.bekleyen.remove(&k).unwrap();
                let _ = self.blok_ekle(b, Some(no));
            }
        }
        r
    }

    /// Diski zincire yetiştirir. Hata düğümü durdurmaz ama `disk_hatasi`nda görünür ve her
    /// saniye yeniden denenir.
    fn depo_esitle(&mut self) {
        if let Some(d) = self.depo.as_mut() {
            self.disk_hatasi = d.esitle(&self.z).err().map(|e| format!("{e:?}"));
        }
    }

    fn sonuc_uygula(&mut self, s: &Sonuc) {
        if let Sonuc::UcDegisti { cikan, .. } = s {
            self.depo_esitle();
            self.havuz.uc_degisti(&mut self.z, cikan);
            self.duyurulacak_uc = true;
            self.gecici_red = Sinirli::default();
        }
    }

    /// Ana zincirdeki bir bloğu bellekten ya da diskten okur.
    fn blok_bul(&self, id: &Kimlik) -> Option<Blok> {
        if let Some(b) = self.z.blok(id) {
            return Some(b.clone());
        }
        let h = self.z.yukseklik_of(id)?;
        if self.z.ana_kimlik(h) != Some(*id) {
            return None;
        }
        self.depo.as_ref()?.oku(h).ok()??.tam()
    }

    // ------------------------------------------------------------------ mesajlar

    fn isle(&mut self, no: EsNo, m: Mesaj) {
        let ilk = self.esler[&no].merhaba.is_none();
        match (ilk, m) {
            (true, Mesaj::Merhaba(h)) => self.merhaba(no, h),
            (true, _) | (false, Mesaj::Merhaba(_)) => self.ceza(no, YASAK_PUANI),
            (false, Mesaj::BasliklarIste(b)) => self.basliklar_ver(no, &b),
            (false, Mesaj::Basliklar(v)) => self.basliklar_al(no, v),
            (false, Mesaj::BloklarIste(v)) => {
                for id in v {
                    let m = match self.blok_bul(&id) {
                        Some(b) => Mesaj::Blok(Box::new(b)),
                        None => Mesaj::BlokYok(id),
                    };
                    self.gonder(no, &m);
                }
            }
            (false, Mesaj::Blok(b)) => self.blok_al(no, *b),
            (false, Mesaj::BlokYok(id)) => {
                let e = self.esler.get_mut(&no).unwrap();
                if e.bloklar.remove(&id).is_some() {
                    e.sunabilir.remove(&id);
                    e.baslik_kus = self.simdi + BASLIK_KUSU;
                    self.ayiklanacak = true;
                    self.istenen.remove(&id);
                }
            }
            (false, Mesaj::YeniBlok(y)) => self.yeni_blok(no, *y),
            (false, Mesaj::Duyur { islemler, kayitlar }) => self.duyuru_al(no, islemler, kayitlar),
            (false, Mesaj::Iste { islemler, kayitlar }) => {
                for id in islemler {
                    if let Some(i) = self.havuz.islem(&id) {
                        let m = Mesaj::Islem(Box::new(i.clone()));
                        self.gonder(no, &m);
                    }
                }
                for id in kayitlar {
                    if let Some(r) = self.havuz.kayit(&id) {
                        let m = Mesaj::Kayit(Box::new(r.clone()));
                        self.gonder(no, &m);
                    }
                }
            }
            (false, Mesaj::Islem(i)) => self.islem_al(no, *i),
            (false, Mesaj::SapIslem(i)) => self.sap_al(no, SapOge::Islem(*i)),
            (false, Mesaj::SapKayit(r)) => self.sap_al(no, SapOge::Kayit(*r)),
            (false, Mesaj::Kayit(r)) => self.kayit_al(no, *r),
            (false, Mesaj::AdresIste) => {
                let e = self.esler.get_mut(&no).unwrap();
                if e.adres_verildi {
                    self.ceza(no, 10);
                    return;
                }
                e.adres_verildi = true;
                let v = self.defter.ornek(&mut self.rng, AZAMI_ADRES);
                self.gonder(no, &Mesaj::Adresler(v));
            }
            (false, Mesaj::Adresler(v)) => {
                let e = self.esler.get_mut(&no).unwrap();
                if v.len() <= 1 && !e.tanitti {
                    e.tanitti = true;
                } else if e.adres_istendi {
                    e.adres_istendi = false;
                } else {
                    self.ceza(no, 10);
                    return;
                }
                let kaynak = e.adres.clone().unwrap_or_else(|| format!("gelen#{no}"));
                let yerel = self.z.k.ag == Ag::Yerel;
                for a in v.into_iter().filter(|a| yerel || adres_genel(a)) {
                    self.defter.ekle(&a, &kaynak);
                }
            }
            (false, Mesaj::Ping(n)) => self.gonder(no, &Mesaj::Pong(n)),
            (false, Mesaj::Pong(n)) => {
                let e = self.esler.get_mut(&no).unwrap();
                if e.ping.is_some_and(|(p, _)| p == n) {
                    e.ping = None;
                }
            }
        }
    }

    fn merhaba(&mut self, no: EsNo, h: Merhaba) {
        if h.ag != self.z.k.ag_kimligi || h.surum != PROTOKOL_SURUMU {
            self.kes(no);
            return;
        }
        let e = self.esler.get_mut(&no).unwrap();
        e.toplam_is = h.toplam_is;
        e.bildigi.ekle(h.uc);
        let giden = e.giden;
        let adres = e.adres.clone();
        e.merhaba = Some(h);
        if giden {
            if let Some(a) = adres {
                self.defter.basarili(&a);
            }
            e.adres_istendi = true;
            self.gonder(no, &Mesaj::AdresIste);
        }
        if let Some(ben) = self.benim_adres.clone() {
            self.gonder(no, &Mesaj::Adresler(vec![ben]));
        }
        if self.esler[&no].toplam_is > self.z.toplam_is() {
            self.basliklar_iste(no);
        }
    }

    fn basliklar_ver(&mut self, no: EsNo, bulucu: &[Kimlik]) {
        let mut bas = 0;
        for id in bulucu {
            if let Some(h) = self.z.yukseklik_of(id) {
                if self.z.ana_kimlik(h) == Some(*id) {
                    bas = h;
                    break;
                }
            }
        }
        let son = self.z.yukseklik().min(bas + AZAMI_BASLIK as u64);
        let v = (bas + 1..=son)
            .map(|h| self.z.baslik(&self.z.ana_kimlik(h).unwrap()).unwrap().clone())
            .collect();
        self.gonder(no, &Mesaj::Basliklar(v));
    }

    fn basliklar_al(&mut self, no: EsNo, v: Vec<Baslik>) {
        let e = self.esler.get_mut(&no).unwrap();
        if e.baslik_istegi.take().is_none() {
            self.ceza(no, 10);
            return;
        }
        if v.is_empty() {
            // Daha çok iş iddia etti ama başlık vermedi.
            e.toplam_is = e.toplam_is.min(self.z.toplam_is());
            return;
        }
        // Zincir bağı: ilki bilinen bir bloğa, her biri bir öncekine bağlanmalı.
        if !self.z.biliniyor(&v[0].onceki) && !self.kuyruktaki.contains_key(&v[0].onceki) {
            self.ceza(no, 20);
            return;
        }
        let ids: Vec<Kimlik> = v.iter().map(Baslik::kimlik).collect();
        if v.windows(2).zip(&ids).any(|(w, onceki)| w[1].onceki != *onceki) {
            self.ceza(no, YASAK_PUANI);
            return;
        }
        let Some(yeni) = self.basliklar_denetle(&v, &ids) else {
            self.ceza(no, YASAK_PUANI);
            return;
        };
        let e = self.esler.get_mut(&no).unwrap();
        e.sunabilir.extend(ids.iter().filter(|id| !self.z.biliniyor(id)));
        if yeni.is_empty() {
            if ids.iter().all(|id| self.z.biliniyor(id)) {
                // İddia ettiği fazla işi gösteremedi: yeni blok duyurana kadar sorulmaz.
                e.toplam_is = e.toplam_is.min(self.z.toplam_is());
            }
            return;
        }
        for (id, b) in yeni {
            self.kuyruk.push_back(id);
            self.kuyruktaki.insert(id, b);
        }
        if ids.len() == AZAMI_BASLIK {
            self.basliklar_iste(no);
        }
    }

    /// Birbirine bağlı başlıkları blokları istemeden önce denetler: sürüm, hedef (ASERT) ve
    /// yeni başlıklardan `IS_ORNEGI` tanesinin iş kanıtı. İlk ve son her zaman denetlenir.
    /// Bilinmeyen başlıkları verir; `None`: sahte.
    fn basliklar_denetle(&self, v: &[Baslik], ids: &[Kimlik]) -> Option<Vec<(Kimlik, KuyrukBasligi)>> {
        let bilgi = |id: &Kimlik| match self.kuyruktaki.get(id) {
            Some(b) => Some((b.yukseklik, b.toplam_is, b.baslik.clone())),
            None => Some((self.z.yukseklik_of(id)?, self.z.toplam_is_of(id)?, self.z.baslik(id)?.clone())),
        };
        let (mut h, mut is, ebeveyn) = bilgi(&v[0].onceki)?;
        let (mut zaman, mut hedef) = (ebeveyn.zaman, ebeveyn.hedef);
        let mut dede = if h > 0 { Some(bilgi(&ebeveyn.onceki)?.2.zaman) } else { None };
        let mut yeni: Vec<(Kimlik, KuyrukBasligi)> = vec![];
        for (b, id) in v.iter().zip(ids) {
            if b.surum != BASLIK_SURUMU || b.hedef != hedef_sikistir(&sonraki_hedef(&self.z.k, h, zaman, hedef, dede)) {
                return None;
            }
            h += 1;
            is = is.checked_add(is_miktari(&hedef_ac(b.hedef)))?;
            dede = Some(zaman);
            zaman = b.zaman;
            hedef = b.hedef;
            if !self.z.biliniyor(id) && !self.kuyruktaki.contains_key(id) {
                yeni.push((*id, KuyrukBasligi { baslik: b.clone(), yukseklik: h, toplam_is: is }));
            }
        }
        if yeni.is_empty() {
            return Some(yeni);
        }
        let mut ornek = vec![0, yeni.len() - 1];
        let mut rng = rand::rng();
        ornek.extend((2..IS_ORNEGI).map(|_| rng.random_range(0..yeni.len())));
        ornek.sort_unstable();
        ornek.dedup();
        let sira: HashMap<Kimlik, usize> = yeni.iter().enumerate().map(|(i, (id, _))| (*id, i)).collect();
        for i in ornek {
            let b = &yeni[i].1;
            let hedef_h = rx_anahtar_yuksekligi(&self.z.k, b.yukseklik);
            // Anahtar atası: yeni başlıklarda, kuyrukta ya da zincirde.
            let mut cur = b.baslik.onceki;
            let anahtar = loop {
                let kb = sira.get(&cur).map(|&j| &yeni[j].1).or_else(|| self.kuyruktaki.get(&cur));
                match kb {
                    Some(k) if k.yukseklik == hedef_h => break cur,
                    Some(k) => cur = k.baslik.onceki,
                    // Dalın kökü bu arada budanmış: sahte sayılmaz, alınmaz da.
                    None if !self.z.biliniyor(&cur) => return Some(vec![]),
                    None => break self.z.ata(&cur, hedef_h),
                }
            };
            if !hedefi_tutar(&self.z.pow().ozet(&anahtar, &b.baslik.kodla()), &hedef_ac(b.baslik.hedef)) {
                return None;
            }
        }
        Some(yeni)
    }

    fn blok_al(&mut self, no: EsNo, b: Blok) {
        let id = b.kimlik();
        let e = self.esler.get_mut(&no).unwrap();
        if e.bloklar.remove(&id).is_none() {
            self.ceza(no, 10);
            return;
        }
        e.gecikme_sayisi = 0;
        e.bildigi.ekle(id);
        self.istenen.remove(&id);
        // Doğru başlığın altına uydurma gövde: saklanmaz, blok başka eşten istenir.
        if b.icerik_kok() != b.baslik.icerik_kok {
            self.ayiklanacak = true;
            self.ceza(no, YASAK_PUANI);
            return;
        }
        if let Ok(Sonuc::UcDegisti { .. }) = self.blok_ekle(b, Some(no)) {
            if let Some(w) = zincir_isi(&self.z, &id) {
                let e = self.esler.get_mut(&no).unwrap();
                e.toplam_is = e.toplam_is.max(w);
            }
        }
    }

    fn yeni_blok(&mut self, no: EsNo, y: YeniBlok) {
        let id = y.baslik.kimlik();
        let e = self.esler.get_mut(&no).unwrap();
        e.bildigi.ekle(id);
        if self.z.biliniyor(&id) || self.istenen.contains_key(&id) || self.kuyruktaki.contains_key(&id) {
            return;
        }
        if !self.z.biliniyor(&y.baslik.onceki) {
            self.basliklar_iste(no);
            return;
        }
        let islemler: Option<Vec<Islem>> = y.islemler.iter().map(|k| self.havuz.islem(k).cloned()).collect();
        let tam = islemler.map(|islemler| Blok { baslik: y.baslik, odul_ic: y.odul_ic, kayitlar: y.kayitlar, islemler });
        match tam {
            Some(b) if b.icerik_kok() == b.baslik.icerik_kok => {
                if let Ok(Sonuc::UcDegisti { .. }) = self.blok_ekle(b, Some(no)) {
                    if let Some(w) = zincir_isi(&self.z, &id) {
                        let e = self.esler.get_mut(&no).unwrap();
                        e.toplam_is = e.toplam_is.max(w);
                    }
                }
            }
            _ => {
                // Eksik işlem var: tam bloğu iste.
                let e = self.esler.get_mut(&no).unwrap();
                e.bloklar.insert(id, self.simdi);
                self.istenen.insert(id, no);
                self.gonder(no, &Mesaj::BloklarIste(vec![id]));
            }
        }
    }

    fn duyuru_al(&mut self, no: EsNo, islemler: Vec<Kimlik>, kayitlar: Vec<Kimlik>) {
        if self.esitleniyor() {
            return;
        }
        let e = self.esler.get_mut(&no).unwrap();
        // Uydurma kimlik duyurup duran eş belleği şişiremesin.
        if e.istenen_islem.len() + e.istenen_kayit.len() > BILINEN_SINIRI {
            e.istenen_islem.clear();
            e.istenen_kayit.clear();
        }
        let mut iste_i = vec![];
        let mut iste_r = vec![];
        for k in islemler {
            e.bildigi.ekle(k);
            if self.havuz.islem(&k).is_none() && !(self.reddedilen.var(&k) || self.gecici_red.var(&k)) && e.istenen_islem.insert(k) {
                iste_i.push(k);
            }
        }
        for k in kayitlar {
            e.bildigi.ekle(k);
            if self.havuz.kayit(&k).is_none() && !(self.reddedilen.var(&k) || self.gecici_red.var(&k)) && e.istenen_kayit.insert(k) {
                iste_r.push(k);
            }
        }
        if !iste_i.is_empty() || !iste_r.is_empty() {
            self.gonder(no, &Mesaj::Iste { islemler: iste_i, kayitlar: iste_r });
        }
    }

    /// İşlem: istenmiş olabilir ya da bir cüzdan tek seferlik bağlantıyla yolluyor olabilir.
    fn islem_al(&mut self, no: EsNo, i: Islem) {
        let id = i.kimlik();
        let e = self.esler.get_mut(&no).unwrap();
        e.istenen_islem.remove(&id);
        e.bildigi.ekle(id);
        if self.havuz.islem(&id).is_some() || self.reddedildi(&id) {
            return;
        }
        match self.havuz.islem_ekle(&mut self.z, i) {
            Ok(id) => self.duyur(Some(no), vec![id], vec![]),
            Err(ZHata::Kanit(_)) => {
                self.reddedilen.ekle(id);
                self.ceza(no, YASAK_PUANI);
            }
            Err(_) => self.gecici_red.ekle(id),
        }
    }

    fn kayit_al(&mut self, no: EsNo, r: Kayit) {
        let id = r.kimlik();
        let e = self.esler.get_mut(&no).unwrap();
        e.istenen_kayit.remove(&id);
        e.bildigi.ekle(id);
        if self.havuz.kayit(&id).is_some() || self.reddedildi(&id) {
            return;
        }
        match self.havuz.kayit_ekle(&self.z, r) {
            Ok(id) => self.duyur(Some(no), vec![], vec![id]),
            Err(ZHata::PaketBozuk) => {
                self.reddedilen.ekle(id);
                self.ceza(no, YASAK_PUANI);
            }
            Err(ZHata::DamgaYetersiz) => {
                self.reddedilen.ekle(id);
                self.ceza(no, 20);
            }
            Err(_) => self.gecici_red.ekle(id),
        }
    }
}
