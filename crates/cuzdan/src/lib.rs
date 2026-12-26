//! Orko · cüzdan: 24 kelime, anahtarlar, kısa adres, zarf, kasa, tarama, işlem kurma.
//!
//! Protokol belgesi: `Orko-Protokol.md` §4, §5.

pub mod adres;
pub mod anahtar;
pub mod cuzdan;
pub mod gonderim;
pub mod kasa;
pub mod takas;
pub mod zarf;

pub use anahtar::{Anahtarlar, Tohum};
pub use cuzdan::{Bakiye, Cuzdan, DefterAni, Gelen, Guven, KayitIsi, Not};
pub use gonderim::{Durum as GonderimDurumu, Gonderim};
pub use takas::Kilit;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hata {
    KelimeSayisi,
    KelimeGecersiz,
    AdresGecersiz,
    /// Adresin anahtar paketi zincirde kayıtlı değil (henüz kaydolmamış).
    AdresKayitsiz,
    PaketBozuk,
    Sifreleme,
    KasaBozuk,
    ParolaYanlis,
    TutarSifir,
    NotUzun,
    Yetersiz { gereken: u64, var: u64 },
    /// Yeterli para var ama ikiden fazla notta; önce `birlestir`.
    BirlestirmeGerekli,
    /// Cüzdan düğümle eşit değil; önce `esitle`.
    EsitlenmemisCuzdan,
    SirasizBlok,
    /// Zincir cüzdanın sakladığından derin geri döndü; baştan tarama gerekir.
    DerinGeriDonus,
    Kanit(wh_kanit::Hata),
    /// Bloğun zarfları budanmış (1 yıldan eski): arşiv düğümünden okunmalı.
    ZarfBudanmis,
    /// Eşitleme için gereken blok yok.
    BlokYok,
    /// Böyle bir gönderim yok.
    GonderimYok,
    /// Böyle bir takas kilidi yok.
    KilitYok,
    /// Sır bu kilidi açmıyor (sha256 tutmuyor).
    SirYanlis,
    /// İade yüksekliği geçmişte ya da çok uzak.
    IadeGecersiz,
    /// Gönderim zincire girmiş; iptal edilemez.
    ZatenZincirde,
    /// Harcanacak not zincirde yok (onu getiren ödeme geri alındı).
    KaynakYok,
    /// Gönderim defteri bozuk, değiştirilmiş ya da başka tohuma ait.
    DefterBozuk,
    /// Ağ bölünmüş görünüyor (geri alma sınırından derin, daha güçlü rakip zincir). Yeni ödeme
    /// durdurulur.
    AgBolunmus,
    /// Defter yalnız taranmamış (yeni açılmış) cüzdana yüklenir.
    DefterGec,
}

impl core::fmt::Display for Hata {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Hata {}
