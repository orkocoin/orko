//! Orko · düğüm programı: zincir, disk, ağ, Tor, kazıcı ve cüzdan tek süreçte.
//!
//! Uygulama bu kütüphaneyi doğrudan içine alır; dışarıya açık bir yönetim kapısı yoktur
//! (yerel bir kapı, tarayıcıdaki kötü bir sayfanın ya da başka bir programın cüzdana
//! ulaşabileceği bir yüzey olurdu). `orko` programı aynı arayüzün komut satırıdır.

pub mod dosya;
mod gezgin;
pub mod kazici;
mod program;
mod yer;

pub use gezgin::{AgBilgisi, BlokAyrinti, BlokOzeti, Hareket, IslemAyrinti, IslemTam};
pub use program::{tor_bul, yerel_kurallar, GORELI_KIP_BASLANGICI, TEST_TOHUMLARI, Ayar, Durum, KazimDurumu, Pow, Program, TakasBilgisi, Tasima};
pub use yer::{CuzdanDurumu, GonderimBilgisi, Plan};

#[derive(Debug)]
pub enum Hata {
    Io(std::io::Error),
    Depo(wh_depo::Hata),
    Cuzdan(wh_cuzdan::Hata),
    /// Klasör başka bir ağın verisini tutuyor. Açılsaydı zincir silinirdi.
    BaskaAg,
    CuzdanVar,
    CuzdanYok,
    CuzdanKapali,
    CuzdanAcik,
    /// Gönderim defteri okunamıyor. Bekleyen ödemelerin kilidi bilinmeden cüzdan açılmaz.
    DefterYok,
    /// Düğüm ağa bağlı değil ya da eşitleniyor.
    Esitlenmedi,
    /// Ödeme diske yazılamadı; yayınlanmadı ve geri alındı.
    Yazilamadi(std::io::Error),
    /// Adres zaten kayıtlı ya da kaydı sürüyor.
    KayitVar,
    /// Hazırlanan bir ödeme var; önce o gitmeli.
    PlanVar,
    /// Çekirdek durdu.
    Durdu,
}

impl From<std::io::Error> for Hata {
    fn from(e: std::io::Error) -> Self {
        Hata::Io(e)
    }
}
impl From<wh_depo::Hata> for Hata {
    fn from(e: wh_depo::Hata) -> Self {
        Hata::Depo(e)
    }
}
impl From<wh_cuzdan::Hata> for Hata {
    fn from(e: wh_cuzdan::Hata) -> Self {
        Hata::Cuzdan(e)
    }
}

impl core::fmt::Display for Hata {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        use wh_cuzdan::Hata as C;
        let s = match self {
            Hata::Io(e) => return write!(f, "Dosya ya da bağlantı hatası: {e}"),
            Hata::Depo(wh_depo::Hata::Kilitli) => "Bu klasör başka bir Orko programında açık.",
            Hata::Depo(e) => return write!(f, "Zincir kaydı hatası: {e:?}"),
            Hata::BaskaAg => "Bu klasör başka bir ağa ait. Başka bir klasör seçin.",
            Hata::CuzdanVar => "Bu klasörde zaten bir cüzdan var.",
            Hata::CuzdanYok => "Bu klasörde cüzdan yok.",
            Hata::CuzdanKapali => "Önce cüzdanı açın.",
            Hata::CuzdanAcik => "Cüzdan zaten açık.",
            Hata::DefterYok => {
                "Bekleyen ödemelerin kaydı okunamıyor. Aynı parayı iki kez göndermemek için cüzdan açılmadı."
            }
            Hata::Esitlenmedi => "Düğüm henüz ağla eşitlenmedi. Birazdan yeniden deneyin.",
            Hata::Yazilamadi(e) => {
                return write!(f, "Ödeme kaydı diske yazılamadı ({e}). Hiçbir şey gönderilmedi, para yerinde.")
            }
            Hata::KayitVar => "Adres zaten kayıtlı ya da kaydı sürüyor.",
            Hata::PlanVar => "Başka bir ödeme hazırlanıyor. O gittikten sonra deneyin.",
            Hata::Durdu => "Düğüm durdu.",
            Hata::Cuzdan(c) => match c {
                C::AdresGecersiz => "Adres hatalı. Bir harfi eksik ya da yanlış olabilir.",
                C::AdresKayitsiz => "Bu adres ağda kayıtlı değil. Alıcı önce adresini kaydetmeli.",
                C::KelimeSayisi => "24 kelime girilmeli.",
                C::KelimeGecersiz => "Kelimelerden biri yanlış ya da sırası hatalı.",
                C::ParolaYanlis => "Parola yanlış.",
                C::TutarSifir => "Tutar geçersiz.",
                C::NotUzun => "Not çok uzun (en çok 128 bayt).",
                C::Yetersiz { .. } => "Harcanabilir bakiye yetmiyor.",
                C::BirlestirmeGerekli => "Para çok sayıda küçük parçada. Önce 'birlestir' komutunu kullanın.",
                C::EsitlenmemisCuzdan => "Cüzdan henüz zincire yetişmedi. Birazdan yeniden deneyin.",
                C::ZatenZincirde => "Ödeme zincire girmiş; iptal edilemez.",
                C::GonderimYok => "Böyle bir gönderim yok.",
                C::AgBolunmus => "Ağ bölünmüş görünüyor. Güvenliğiniz için yeni ödeme durduruldu.",
                C::ZarfBudanmis => {
                    "Eski ödeme kayıtları bu düğümde silinmiş. Cüzdanın bir arşiv düğümünde taranması gerekir."
                }
                e => return write!(f, "Cüzdan hatası: {e:?}"),
            },
        };
        f.write_str(s)
    }
}
impl std::error::Error for Hata {}
