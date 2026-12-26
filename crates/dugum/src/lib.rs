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
            Hata::Io(e) => return write!(f, "File or connection error: {e}"),
            Hata::Depo(wh_depo::Hata::Kilitli) => "This folder is already open in another Orko program.",
            Hata::Depo(e) => return write!(f, "Chain storage error: {e:?}"),
            Hata::BaskaAg => "This folder belongs to a different network. Choose another folder.",
            Hata::CuzdanVar => "There is already a wallet in this folder.",
            Hata::CuzdanYok => "There is no wallet in this folder.",
            Hata::CuzdanKapali => "Open the wallet first.",
            Hata::CuzdanAcik => "The wallet is already open.",
            Hata::DefterYok => {
                "The record of pending payments can't be read, so the wallet was not opened: a payment could go out twice."
            }
            Hata::Esitlenmedi => "The node has not caught up with the network yet. Try again in a moment.",
            Hata::Yazilamadi(e) => {
                return write!(f, "The payment could not be saved to disk ({e}). Nothing was sent; your coins are still here.")
            }
            Hata::KayitVar => "The address is already registered, or its registration is under way.",
            Hata::PlanVar => "Another payment is being prepared. Try again after it goes out.",
            Hata::Durdu => "The node has stopped.",
            Hata::Cuzdan(c) => match c {
                C::AdresGecersiz => "Invalid address. A character may be missing or wrong.",
                C::AdresKayitsiz => "This address is not registered on the network yet. The recipient must register it first.",
                C::KelimeSayisi => "Enter all 24 words.",
                C::KelimeGecersiz => "One of the words is wrong or out of order.",
                C::ParolaYanlis => "Wrong password.",
                C::TutarSifir => "Invalid amount.",
                C::NotUzun => "The note is too long (at most 128 bytes).",
                C::Yetersiz { .. } => "Not enough spendable balance.",
                C::BirlestirmeGerekli => "Your coins are in too many small pieces. Run 'merge' first.",
                C::EsitlenmemisCuzdan => "The wallet has not caught up with the chain yet. Try again in a moment.",
                C::ZatenZincirde => "The payment is already in a block; it can't be cancelled.",
                C::GonderimYok => "There is no such payment.",
                C::AgBolunmus => "The network looks split. New payments are paused for your safety.",
                C::ZarfBudanmis => {
                    "Old payment data was deleted on this node. The wallet must be scanned on an archive node."
                }
                C::KilitYok => "No swap lock in this wallet matches that secret.",
                C::SirYanlis => "That secret does not open this lock.",
                C::IadeGecersiz => "The lock's refund time must be in the future and at most two weeks away.",
                e => return write!(f, "Wallet error: {e:?}"),
            },
        };
        f.write_str(s)
    }
}
impl std::error::Error for Hata {}
